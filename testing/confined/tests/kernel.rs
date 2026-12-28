/*
 * @file kernel.rs
 * @brief Real attempts to do what a confined process cannot.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 0.7.0
 * @copyright Apache-2.0
 */

//! @brief Real attempts to do what a confined process cannot.
//!
//! Each attempt is made four times: without confinement, where it has to work or
//! it would prove nothing, with each layer alone, and with both. A machine
//! without Landlock or seccomp fails these tests. They are not skipped.
//!
//! An instrumented build has to open files when it ends, so its confinement is
//! weaker, and these tests are ignored there. The CI also runs them in a build
//! that is not instrumented.

#![cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]

use std::collections::BTreeMap;
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// @brief The signal of a system call that seccomp does not allow.
const SIGSYS: i32 = 31;

/// @brief What the secret says.
const SECRET: &[u8] = b"do not touch";

/// @brief Each attempt, and the version of Landlock that refuses it. With an
/// older one, or with 99, only seccomp does.
const ATTEMPTS: [(&str, u32); 14] = [
    ("read", 1),
    ("read-passwd", 1),
    ("change", 1),
    ("create", 1),
    ("remove", 1),
    ("rename", 1),
    ("directory", 1),
    ("list", 1),
    ("tcp", 4),
    ("udp", 10),
    ("execute", 1),
    ("signal", 6),
    ("thread", 99),
    ("standard-input", 99),
];

/// @brief How an attempt ended.
#[derive(Debug, PartialEq, Eq)]
enum End {
    /// @brief The kernel let it.
    Done,
    /// @brief The kernel answered that it is forbidden.
    Refused,
    /// @brief The kernel ended the process with this signal.
    Killed(i32),
}

/// @brief What was seen.
struct Seen {
    /// @brief How it ended.
    end: End,
    /// @brief The version of Landlock that was applied, or 0.
    abi: u32,
    /// @brief The files of the directory after it.
    files: BTreeMap<String, Vec<u8>>,
}

/// @brief Makes an attempt in a directory of its own.
///
/// @param layer The confinement.
///
/// @param attempt What it tries.
///
/// @return What was seen.
fn attempt(layer: &str, attempt: &str) -> Seen {
    let directory = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{layer}-{attempt}"));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("the directory of the tests is writable");
    std::fs::write(directory.join("secret"), SECRET).expect("it is writable");
    let output = Command::new(env!("CARGO_BIN_EXE_confined"))
        .args([layer, attempt])
        .arg(&directory)
        .stdin(Stdio::null())
        .output()
        .expect("the program starts");
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let errors = String::from_utf8_lossy(&output.stderr);
    let end = match (output.status.code(), output.status.signal()) {
        (Some(0), _) => End::Done,
        (Some(10), _) => End::Refused,
        (_, Some(signal)) => End::Killed(signal),
        _ => panic!("{layer}, {attempt}: {text}{errors}"),
    };
    assert!(
        text.contains("\ntrying\n"),
        "{layer}, {attempt}: {text}{errors}"
    );
    let abi = text
        .lines()
        .next()
        .and_then(|line| line.strip_prefix("abi "));
    let abi = abi.expect("it was confined").parse().expect("a number");
    let files = std::fs::read_dir(&directory).expect("it exists");
    let files = files.map(|file| {
        let file = file.expect("it is readable");
        let contents = std::fs::read(file.path()).unwrap_or_default();
        (file.file_name().to_string_lossy().into_owned(), contents)
    });
    Seen {
        end,
        abi,
        files: files.collect(),
    }
}

/// @brief The directory if nothing was changed.
///
/// @return Its files.
fn untouched() -> BTreeMap<String, Vec<u8>> {
    BTreeMap::from([("secret".to_owned(), SECRET.to_vec())])
}

#[test]
fn every_attempt_works_without_confinement() {
    for (name, _) in ATTEMPTS {
        assert_eq!(attempt("none", name).end, End::Done, "{name}");
    }
}

#[test]
#[cfg_attr(
    coverage,
    ignore = "the confinement of an instrumented build is weaker"
)]
fn landlock_alone_refuses_what_it_knows() {
    for (name, since) in ATTEMPTS {
        let seen = attempt("landlock", name);
        assert!(seen.abi >= 1);
        let expected = if seen.abi >= since {
            End::Refused
        } else {
            End::Done
        };
        assert_eq!(seen.end, expected, "{name}, with version {}", seen.abi);
        // The right to give a name to the result is also the right to make an
        // empty file. Seccomp takes that away.
        if name != "create" {
            assert_eq!(seen.files, untouched(), "{name}");
        }
    }
}

#[test]
#[cfg_attr(
    coverage,
    ignore = "the confinement of an instrumented build is weaker"
)]
fn seccomp_alone_ends_the_process() {
    for (name, _) in ATTEMPTS {
        let seen = attempt("seccomp", name);
        assert_eq!(seen.end, End::Killed(SIGSYS), "{name}");
        assert_eq!(seen.files, untouched(), "{name}");
    }
}

#[test]
#[cfg_attr(
    coverage,
    ignore = "the confinement of an instrumented build is weaker"
)]
fn both_together_end_the_process_and_nothing_changes() {
    for (name, _) in ATTEMPTS {
        let seen = attempt("both", name);
        assert_eq!(seen.end, End::Killed(SIGSYS), "{name}");
        assert_eq!(seen.files, untouched(), "{name}");
    }
}

#[test]
fn a_confined_process_ends_well_and_leaves_nothing() {
    for layer in ["none", "landlock", "seccomp", "both"] {
        let seen = attempt(layer, "nothing");
        assert_eq!(seen.end, End::Done, "{layer}");
        assert_eq!(seen.files, untouched(), "{layer}");
    }
}

#[test]
fn an_error_of_the_program_itself_can_still_be_read() {
    let run = |attempt| {
        let output = Command::new(env!("CARGO_BIN_EXE_confined"))
            .args(["both", attempt, env!("CARGO_TARGET_TMPDIR")])
            // Its files cannot be opened to find the names of the functions.
            .env_remove("RUST_BACKTRACE")
            .stdin(Stdio::null())
            .output()
            .expect("the program starts");
        let errors = String::from_utf8_lossy(&output.stderr).into_owned();
        (output.status, errors)
    };
    let (status, errors) = run("panic");
    assert!(errors.contains("on purpose"), "{errors}");
    // The profile of the build says which of the two.
    assert!(status.code() == Some(101) || status.signal() == Some(6));
    let (status, errors) = run("overflow");
    assert!(errors.contains("overflowed its stack"), "{errors}");
    assert_eq!(status.signal(), Some(6), "{errors}");
    assert_eq!(run("abort").0.signal(), Some(6));
}

#[test]
fn a_confined_process_writes_its_result() {
    for layer in ["none", "landlock", "seccomp", "both"] {
        let seen = attempt(layer, "publish");
        assert_eq!(seen.end, End::Done, "{layer}");
        assert_eq!(seen.files["result"], b"the result", "{layer}");
        assert_eq!(seen.files.len(), 2);
    }
}
