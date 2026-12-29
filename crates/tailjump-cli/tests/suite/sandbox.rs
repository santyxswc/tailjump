/*
 * @file sandbox.rs
 * @brief Tests of the confinement of the program, and of a machine without it.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 0.7.0
 * @copyright Apache-2.0
 */

//! @brief Tests of the confinement of the program, and of a machine without it.
//!
//! What a confined process cannot do is in `testing/confined`, with real
//! attempts. A machine without Landlock is imitated from outside: a filter of
//! seccomp answers what a kernel without it answers, and the program inherits
//! it. The program has no option or variable for that.

use std::path::{Path, PathBuf};
use std::process::{Child, Output, Stdio};
use std::time::{Duration, Instant};

use seccompiler::{
    BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter,
    SeccompRule, TargetArch,
};
use serde_json::{Value, json};

use crate::observing::{free, text};
use crate::support::{command, complaint, json, program, program_with, stdout, tailjump, write};
use crate::unpack::packed;

/// @brief The commands that read a hostile file.
const COMMANDS: [&str; 4] = ["info", "disasm", "run", "unpack"];

/// @brief `jmp $`.
const ENDLESS: &[u8] = b"\xeb\xfe";

/// @brief Runs the program in a kernel where a system call gives an error.
///
/// @param number The call.
///
/// @param error The error.
///
/// @param condition An argument, its mask and its value under it, if not every
/// call of that number fails.
///
/// @param arguments The arguments of the program.
///
/// @return What it wrote and how it ended.
fn without(number: i64, error: i32, condition: Option<(u8, i32)>, arguments: &[&str]) -> Output {
    let rules = condition.map(|(argument, bits)| {
        let bits = u64::from(bits.cast_unsigned());
        let compare = SeccompCmpOp::MaskedEq(bits);
        let condition = SeccompCondition::new(argument, SeccompCmpArgLen::Dword, compare, bits);
        SeccompRule::new(vec![condition.expect("it is valid")]).expect("it is valid")
    });
    let filter = SeccompFilter::new(
        [(number, rules.into_iter().collect())].into(),
        SeccompAction::Allow,
        SeccompAction::Errno(error.cast_unsigned()),
        TargetArch::try_from(std::env::consts::ARCH).expect("it is one of the two"),
    );
    let filter: BpfProgram = filter
        .expect("it is valid")
        .try_into()
        .expect("it is valid");
    let mut program = tailjump();
    program.args(arguments);
    // The filter is of this thread and of the processes that it starts.
    let thread = std::thread::spawn(move || {
        seccompiler::apply_filter(&filter).expect("this machine has seccomp");
        program.output().expect("the program starts")
    });
    thread.join().expect("it started")
}

/// @brief The three ways to have no confinement: a kernel without Landlock, one
/// that has it disabled, and one that takes no filters.
const LACKS: [(i64, i32, &str); 3] = [
    (libc::SYS_landlock_create_ruleset, libc::ENOSYS, "Landlock"),
    (
        libc::SYS_landlock_create_ruleset,
        libc::EOPNOTSUPP,
        "Landlock",
    ),
    (libc::SYS_seccomp, libc::EINVAL, "seccomp"),
];

/// @brief Waits until a line of `/proc` has a value.
///
/// @param child The process.
///
/// @param done Whether the text of its status is what is awaited.
///
/// @return The text.
fn wait_status(child: &Child, done: impl Fn(&str) -> bool) -> String {
    let start = Instant::now();
    loop {
        let status = std::fs::read_to_string(format!("/proc/{}/status", child.id()));
        let status = status.expect("it is running");
        if done(&status) {
            return status;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "{status}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// @brief Gives a number of the status of a process.
///
/// @param status The text.
///
/// @param name The name of the line.
///
/// @return The number.
fn field(status: &str, name: &str) -> u64 {
    let mut lines = status.lines();
    let line = lines.find_map(|line| line.strip_prefix(name)?.strip_prefix(':'));
    let value = line.expect("the kernel says it").trim();
    value.parse().expect("a number")
}

/// @brief Starts an analysis that does not end by itself.
///
/// @param name Name of its file.
///
/// @param arguments More arguments.
///
/// @return The process.
fn endless(name: &str, arguments: &[&str]) -> Child {
    let path = write(name, &program_with(ENDLESS, 0x1000));
    tailjump()
        .arg("run")
        .arg(path)
        .args(["--max-instructions", "18446744073709551615"])
        .args(arguments)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the program starts")
}

#[test]
fn a_program_runs_inside_a_confined_process() {
    let trace = free("confined.trace");
    let mut child = endless("confined.elf", &["--trace", text(&trace)]);
    let own = std::fs::read_to_string("/proc/self/status").expect("this is Linux");
    let own = field(&own, "Seccomp_filters");
    let status = wait_status(&child, |status| field(status, "Seccomp_filters") > own);
    assert_eq!(field(&status, "Seccomp"), 2);
    assert_eq!(field(&status, "NoNewPrivs"), 1);
    assert_eq!(field(&status, "Threads"), 1);
    // What it still has open: the three streams, the trace and its directory.
    // The file of the sample is not one of them.
    let files = std::fs::read_dir(format!("/proc/{}/fd", child.id())).expect("it is running");
    let files = files.filter_map(|file| std::fs::read_link(file.ok()?.path()).ok());
    let files: Vec<PathBuf> = files.collect();
    assert!(
        !files.iter().any(|file| file.ends_with("confined.elf")),
        "{files:?}"
    );
    // A process that is ended in the middle leaves nothing.
    child.kill().expect("it is running");
    child.wait().expect("it ended");
    assert!(!trace.exists());
}

#[test]
fn without_confinement_nothing_is_analyzed() {
    let file = write("unconfined.elf", &packed());
    for (number, error, name) in LACKS {
        for command in COMMANDS {
            let output = without(number, error, None, &[command, text(&file)]);
            let line = complaint(&output, 9);
            assert!(
                line.contains(name) && line.contains("--no-sandbox"),
                "{line}"
            );
        }
    }
}

#[test]
fn without_confinement_no_file_is_left() {
    let file = write("unconfined-files.elf", &packed());
    let paths = ["o", "r", "t", "c"].map(|end| free(&format!("unconfined.{end}")));
    let [out, report, trace, coverage] = &paths;
    let arguments = [
        "unpack",
        text(&file),
        "-o",
        text(out),
        "--report",
        text(report),
        "--trace",
        text(trace),
        "--cov",
        text(coverage),
    ];
    for (number, error, _) in LACKS {
        complaint(&without(number, error, None, &arguments), 9);
        assert!(!paths.iter().any(|path| path.exists()));
    }
}

#[test]
fn the_analyst_can_go_on_without_confinement() {
    let file = write("no-sandbox.elf", &packed());
    let none = json!({"landlock": false, "seccomp": false, "no_new_privs": false});
    for (index, (number, error, _)) in LACKS.into_iter().enumerate() {
        for command in COMMANDS {
            let arguments = [command, text(&file), "--no-sandbox"];
            let output = without(number, error, None, &arguments);
            assert_eq!(output.status.code(), Some(0), "{command}");
        }
        let out = free(&format!("no-sandbox.{index}"));
        let arguments = [
            "unpack",
            text(&file),
            "--no-sandbox",
            "--format",
            "json",
            "-o",
            text(&out),
        ];
        let report = json(&stdout(without(number, error, None, &arguments), 0));
        assert_eq!(report["confinement"], none);
        assert!(out.exists());
    }
}

#[test]
fn the_reports_say_which_confinement_there_was() {
    let all = json!({"landlock": true, "seccomp": true, "no_new_privs": true});
    let file = write("says.elf", &packed());
    let copy = free("says.json");
    for command in ["run", "unpack"] {
        let run = |arguments: &[&str]| {
            let output = tailjump().arg(command).arg(&file).args(arguments).output();
            stdout(output.expect("the program starts"), 0)
        };
        assert_eq!(json(&run(&["--format", "json"]))["confinement"], all);
        assert!(run(&[]).contains("\nconfinement  Landlock and seccomp\n"));
        assert!(run(&["--no-sandbox"]).contains("\nconfinement  NONE"));
    }
    let output = command("unpack", &file, &["--report", text(&copy)]);
    stdout(output, 0);
    let report = std::fs::read_to_string(&copy).expect("it was written");
    assert_eq!(json(&report)["confinement"], all);
}

/// @brief Runs `tailjump doctor --json` with a kernel that lacks something.
///
/// @param lack The system call and its error.
///
/// @return The answer.
fn doctor(lack: Option<(i64, i32)>) -> Value {
    let arguments = ["doctor", "--json"];
    let output = match lack {
        Some((number, error)) => without(number, error, None, &arguments),
        None => tailjump().args(arguments).output().expect("it starts"),
    };
    json(&stdout(output, 0))
}

/// @brief Gives what `tailjump doctor` says about each command.
///
/// @param diagnosis The answer.
///
/// @return The words, in the order of the commands.
fn commands(diagnosis: &Value) -> Vec<&str> {
    let commands = diagnosis["commands"].as_array().expect("a list");
    let words = commands
        .iter()
        .map(|command| command["confinement"].as_str());
    words.map(|word| word.expect("text")).collect()
}

#[test]
fn doctor_says_that_this_machine_confines() {
    let found = doctor(None);
    assert_eq!(found["landlock"]["active"], true, "{found}");
    assert!(found["landlock"]["abi"].as_u64() >= Some(1));
    assert_eq!(found["seccomp"], json!({"active": true, "reason": null}));
    assert_eq!(found["no_new_privs"], found["seccomp"]);
    let release = std::fs::read_to_string("/proc/sys/kernel/osrelease").expect("this is Linux");
    assert_eq!(found["kernel"], release.trim());
    let expected = [["confined"; 4].as_slice(), &["not_needed"; 2]].concat();
    assert_eq!(commands(&found), expected);
    let output = tailjump().arg("doctor").output().expect("it starts");
    let shown = stdout(output, 0);
    assert!(
        shown.contains("\nseccomp       active\n") && !shown.contains("NOT"),
        "{shown}"
    );
}

#[test]
fn doctor_says_what_is_missing_and_does_not_fail() {
    for (number, error, name) in LACKS {
        let found = doctor(Some((number, error)));
        let (missing, other) = match name {
            "seccomp" => (&found["seccomp"], &found["landlock"]),
            _ => (&found["landlock"], &found["seccomp"]),
        };
        assert_eq!(
            (&missing["active"], &other["active"]),
            (&json!(false), &json!(true))
        );
        let reason = missing["reason"].as_str().expect("there is one");
        assert!(reason.starts_with(name), "{reason}");
        assert_eq!(commands(&found)[..4], ["refused"; 4]);
    }
}

#[test]
fn a_file_system_without_unnamed_files_is_explained_before_the_analysis() {
    let file = write("no-tmpfile.elf", &packed());
    let out = free("no-tmpfile.out");
    let arguments = ["unpack", text(&file), "-o", text(&out)];
    let condition = Some((2, libc::O_TMPFILE));
    let error = libc::EOPNOTSUPP;
    let run = |arguments: &[&str]| without(libc::SYS_openat, error, condition, arguments);
    let line = complaint(&run(&arguments), 1);
    assert!(
        line.contains("file system") && line.contains("--no-sandbox"),
        "{line}"
    );
    assert!(!out.exists());
    let all = [&arguments[..], &["--no-sandbox"]].concat();
    stdout(run(&all), 0);
    assert!(out.exists());
}

#[test]
fn a_name_that_was_taken_during_the_analysis_is_not_replaced() {
    let trace = free("taken.trace");
    let mut child = endless("taken.elf", &["--timeout", "2", "--trace", text(&trace)]);
    let own = std::fs::read_to_string("/proc/self/status").expect("this is Linux");
    let own = field(&own, "Seccomp_filters");
    wait_status(&child, |status| field(status, "Seccomp_filters") > own);
    assert!(
        !Path::new(&trace).exists(),
        "it has no name until it is complete"
    );
    std::fs::write(&trace, b"mine").expect("it is writable");
    assert_eq!(child.wait().expect("it ends").code(), Some(1));
    assert_eq!(std::fs::read(&trace).expect("it exists"), b"mine");
}

#[test]
fn a_command_that_reads_no_file_needs_no_confinement() {
    for (number, error, _) in LACKS {
        let output = without(number, error, None, &["support", "--format", "json"]);
        assert_eq!(output.status.code(), Some(0));
    }
    // Neither does a message about the arguments.
    let file = write("usage.elf", &program(None));
    let output = tailjump()
        .args(["support", "--no-sandbox"])
        .arg(file)
        .output();
    complaint(&output.expect("it starts"), 2);
}

#[test]
fn doctor_says_in_text_what_each_command_does_without_confinement() {
    for (number, error, name) in LACKS {
        let shown = stdout(without(number, error, None, &["doctor"]), 0);
        let part = if name == "seccomp" {
            "\nseccomp       NOT ACTIVE. seccomp"
        } else {
            "\nlandlock      NOT ACTIVE. Landlock"
        };
        assert!(shown.contains(part), "{shown}");
        let refused = shown.matches("  refuses to look at a file, unless --no-sandbox is given\n");
        assert_eq!(refused.count(), 4, "{shown}");
    }
}

#[test]
fn a_process_that_can_gain_privileges_is_not_confined() {
    let file = write("privileges.elf", &packed());
    let condition = Some((0, libc::PR_SET_NO_NEW_PRIVS));
    let run = |arguments: &[&str]| without(libc::SYS_prctl, libc::EPERM, condition, arguments);
    for command in COMMANDS {
        let line = complaint(&run(&[command, text(&file)]), 9);
        assert!(line.contains("--no-sandbox"), "{line}");
    }
    let found = json(&stdout(run(&["doctor", "--json"]), 0));
    assert_eq!(found["no_new_privs"]["active"], false, "{found}");
    assert!(found["no_new_privs"]["reason"].is_string(), "{found}");
    assert_eq!(commands(&found)[..4], ["refused"; 4]);
}
