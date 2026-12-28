/*
 * @file run.rs
 * @brief Tests of the run command, one for each promise of the threat model.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Tests of the run command, one for each promise of the threat model.

use std::time::{Duration, Instant};

use crate::support::{command, complaint, json, program, program_with, stdout, tailjump, write};

/// @brief `exit(0)`: mov eax, 60; xor edi, edi; syscall.
const EXIT: &[u8] = b"\xb8\x3c\0\0\0\x31\xff\x0f\x05";

/// @brief Code that writes some bytes once to the standard output.
///
/// @param then What follows the call.
///
/// @param text The bytes, which are at 0x400180.
///
/// @return The code and the bytes.
fn printing(then: &[u8], text: &[u8]) -> Vec<u8> {
    let size = u8::try_from(text.len()).expect("short");
    let call = b"\xb8\x01\0\0\0\xbf\x01\0\0\0\xbe\x80\x01\x40\0\xba";
    let mut code = [&call[..], &[size, 0, 0, 0, 0x0f, 0x05], then].concat();
    code.resize(0x80, 0);
    code.extend(text);
    code
}

#[test]
fn a_program_prints_and_ends() {
    let path = write("run-hello", &program(None));
    let output = command("run", &path, &[]);
    assert_eq!(output.stderr, b"");
    let text = stdout(output, 0);
    let expected = format!(
        "file         {}\nconfinement  Landlock and seccomp\noutcome      exited with code 0\ninstructions 8\n\noutput\n  stdout  hello\n\nsystem calls: 2\n  0x400114  write(fd=1, buf=\"hello\\x0a\", count=6) = 6\n  0x40011d  exit(status=0)\n",
        path.display()
    );
    assert_eq!(text, expected);

    let report = json(&stdout(command("run", &path, &["--format", "json"]), 0));
    assert_eq!(report["schema"], "tailjump.run/1");
    assert_eq!(report["outcome"]["kind"], "exited");
    assert_eq!(report["output"][0]["data"], r"hello\x0a");
}

#[test]
fn the_code_of_the_program_is_only_in_the_report() {
    // mov eax, 60; mov edi, 7; syscall
    let path = write(
        "run-code",
        &program_with(b"\xb8\x3c\0\0\0\xbf\x07\0\0\0\x0f\x05", 0x200),
    );
    let text = stdout(command("run", &path, &[]), 0);
    assert!(text.contains("exited with code 7\n"), "{text}");
    assert!(text.contains("\noutput       none\n"), "{text}");
}

#[test]
fn two_runs_give_the_same_bytes() {
    // It writes what could change: 512 bytes of its stack, where AT_RANDOM and
    // the names are, after the clocks and random bytes. rdtsc; push rax;
    // sub rsp, 64; getrandom(rsp, 16, 0); clock_gettime(0, rsp + 16);
    // write(1, rsp, 512)
    let code = b"\x0f\x31\x50\x48\x83\xec\x40\
        \xb8\x3e\x01\0\0\x48\x89\xe7\xbe\x10\0\0\0\x31\xd2\x0f\x05\
        \xb8\xe4\0\0\0\x31\xff\x48\x8d\x74\x24\x10\x0f\x05\
        \xb8\x01\0\0\0\xbf\x01\0\0\0\x48\x89\xe6\xba\0\x02\0\0\x0f\x05";
    let path = write("run-twice", &program_with(&[code, EXIT].concat(), 0x200));
    let run = |seed| {
        let options = ["--format", "json", "--seed", seed, "--", "a", "b"];
        stdout(command("run", &path, &options), 0)
    };
    let first = run("0");
    assert_eq!(first, run("0"));
    let report = json(&first);
    assert_eq!(report["unknown_system_calls"]["total"], 0);
    assert_eq!(report["output"].as_array().map(Vec::len), Some(1));
    assert_ne!(first, run("1"));
}

#[test]
fn an_endless_loop_ends_at_the_limit_of_instructions() {
    let path = write("run-loop", &program_with(b"\xeb\xfe", 0x200));
    let output = command("run", &path, &["--max-instructions", "1000000"]);
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        errors.contains("the limit set by --max-instructions"),
        "{errors}"
    );
    let text = stdout(output, 5);
    assert!(text.contains("\ninstructions 1000000\n"), "{text}");
}

#[test]
fn an_endless_loop_ends_at_the_limit_of_time() {
    let path = write("run-time", &program_with(b"\xeb\xfe", 0x200));
    let most = u64::MAX.to_string();
    let limits = ["--timeout", "1", "--max-instructions", &most];
    let start = Instant::now();
    let text = stdout(command("run", &path, &limits), 5);
    let elapsed = start.elapsed();
    assert!(elapsed >= Duration::from_secs(1), "{elapsed:?}");
    // Generous, for a machine that is busy.
    assert!(elapsed < Duration::from_secs(30), "{elapsed:?}");
    assert!(text.contains("the limit set by --timeout"), "{text}");
    assert!(!text.contains("\ninstructions"), "{text}");
}

#[test]
fn a_huge_repeated_copy_ends_at_a_limit() {
    // mov esi, 0x401000; mov edi, 0x402000; mov rcx, 1 << 62; rep movsb
    let code = b"\xbe\0\x10\x40\0\xbf\0\x20\x40\0\x48\xb9\0\0\0\0\0\0\0\x40\xf3\xa4";
    let path = write("run-copy", &program_with(code, 1 << 45));
    let start = Instant::now();
    let limits = ["--max-instructions", "2000000"];
    let text = stdout(command("run", &path, &limits), 5);
    assert!(
        text.contains("the limit set by --max-instructions"),
        "{text}"
    );
    assert!(start.elapsed() < Duration::from_secs(30));
}

#[test]
fn a_program_that_writes_without_end_reaches_the_limit_of_output() {
    // jmp back to the first instruction.
    let path = write(
        "run-output",
        &program_with(&printing(b"\xeb\xe8", b"0123456789\n"), 0x200),
    );
    let text = stdout(command("run", &path, &["--max-output", "1000"]), 5);
    assert!(text.contains("the limit set by --max-output"), "{text}");
    let lines = text.lines().filter(|line| line.starts_with("  stdout  "));
    // 90 whole lines, and 10 bytes of the next one.
    assert_eq!(lines.count(), 91);
}

#[test]
fn what_the_program_writes_cannot_control_the_terminal() {
    let hostile = b"\x1b[31mred\x1b[0m\r\x07\xff\xe2\x80\xae\\x1b\noutcome      harmless\n";
    let path = write(
        "run-hostile",
        &program_with(&printing(EXIT, hostile), 0x200),
    );
    for format in ["text", "json"] {
        let output = command("run", &path, &["--format", format]);
        assert!(
            output
                .stdout
                .iter()
                .all(|byte| *byte == b'\n' || (0x20..0x7f).contains(byte)),
            "{:?}",
            String::from_utf8_lossy(&output.stdout)
        );
        let text = stdout(output, 0);
        assert!(text.contains(r"x1b[31mred"), "{text}");
        let outcomes = text.lines().filter(|line| line.starts_with("outcome"));
        assert_eq!(outcomes.count(), usize::from(format == "text"));
    }
    let report = json(&stdout(command("run", &path, &["--format", "json"]), 0));
    let expected =
        r"\x1b[31mred\x1b[0m\x0d\x07\xff\xe2\x80\xae\x5cx1b\x0aoutcome      harmless\x0a";
    assert_eq!(report["output"][0]["data"], expected);
}

/// @brief The names of the program and of its arguments are bytes for it, and
/// nothing opens them.
#[cfg(unix)]
#[test]
fn hostile_names_and_arguments_are_only_text() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    // It writes argv[1]: mov rsi, [rsp + 16]; mov edx, 14; and the same call.
    let code = b"\x48\x8b\x74\x24\x10\xba\x0e\0\0\0\xb8\x01\0\0\0\xbf\x01\0\0\0\x0f\x05";
    let name = OsStr::from_bytes(b"run-\x1b[2J\n..\xff");
    let path = write(name, &program_with(&[code, EXIT].concat(), 0x200));
    let argument = OsStr::from_bytes(
        b"../../\x1b[2J\xff\nx\0"
            .strip_suffix(b"\0")
            .expect("a NUL"),
    );
    let output = tailjump()
        .args([
            OsStr::new("run"),
            path.as_os_str(),
            OsStr::new("--"),
            argument,
        ])
        .output()
        .expect("it starts");
    let text = stdout(output, 0);
    assert!(!text.contains('\x1b'), "{text:?}");
    assert!(text.starts_with("file         "), "{text}");
    assert!(
        text.lines()
            .next()
            .is_some_and(|line| line.ends_with(r"run-\x1b[2J\x0a..\xff"))
    );
    assert!(
        text.contains("  stdout  ../../\\x1b[2J\\xff\n  stdout  x"),
        "{text}"
    );
}

#[test]
fn what_the_emulator_lacks_has_its_own_code() {
    let path = write("run-emms", &program_with(b"\x0f\x77", 0x200));
    let text = stdout(command("run", &path, &[]), 6);
    assert!(
        text.contains("the instruction emms (0f 77) at 0x400100"),
        "{text}"
    );

    // mov eax, 5000; syscall, and then the same with a name.
    let code = [&b"\xb8\x88\x13\0\0\x0f\x05\xb8\x39\0\0\0\x0f\x05"[..], EXIT].concat();
    let path = write("run-calls", &program_with(&code, 0x200));
    let text = stdout(command("run", &path, &[]), 0);
    assert!(text.contains("does not have: 2\n"), "{text}");
    assert!(text.contains("  0x40010c  fork (57) 0x0 "), "{text}");
    let text = stdout(command("run", &path, &["--strict-syscalls"]), 6);
    assert!(
        text.contains("the system call without a name (5000) at 0x400105"),
        "{text}"
    );

    let path = write("run-dynamic", &program(Some(b"/lib/ld\x1b.so\0")));
    let line = complaint(&command("run", &path, &[]), 6);
    assert!(line.contains(r"its interpreter /lib/ld\x1b.so"), "{line}");
    let report = json(&stdout(command("run", &path, &["--format", "json"]), 6));
    assert_eq!(report["schema"], "tailjump.error/1");
    assert_eq!(report["kind"], "interpreter");
}

#[test]
fn many_unknown_calls_are_counted_and_not_all_shown() {
    // mov ebx, 300; again: mov eax, 5000; syscall; dec ebx; jnz again; exit.
    let code = b"\xbb\x2c\x01\0\0\xb8\x88\x13\0\0\x0f\x05\xff\xcb\x75\xf5";
    let path = write("run-many", &program_with(&[code, EXIT].concat(), 0x200));
    let text = stdout(command("run", &path, &[]), 0);
    assert!(text.ends_with("  and 44 more\n"), "{text}");
    assert_eq!(text.matches("without a name (5000)").count(), 256);
}

#[test]
fn a_crash_has_its_own_code() {
    // hlt
    let path = write("run-crash", &program_with(b"\xf4", 0x200));
    let output = command("run", &path, &[]);
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(errors.contains("killed by SIGSEGV at 0x400100"), "{errors}");
    let text = stdout(output, 7);
    assert!(text.contains("outcome      killed by SIGSEGV"), "{text}");
}

#[test]
fn a_program_that_does_not_start_has_the_codes_of_the_other_commands() {
    let path = write("run-refused", b"#!/bin/sh\n");
    let line = complaint(&command("run", &path, &[]), 3);
    assert!(line.contains("ENOEXEC"), "{line}");
    // A segment that does not fit in the addresses.
    let path = write("run-killed", &program_with(EXIT, 1 << 62));
    let line = complaint(&command("run", &path, &[]), 3);
    assert!(line.contains("would be killed"), "{line}");
    let path = write("run-large", &program_with(EXIT, 0x200));
    complaint(&command("run", &path, &["--max-size", "10"]), 4);
    let long = "a".repeat(131_072 - 1);
    let long = [&*long; 17];
    let output = command("run", &path, &[&["--"][..], &long[..15]].concat());
    stdout(output, 0);
}

#[test]
fn the_support_command_lists_what_there_is() {
    let output = tailjump().arg("support").output().expect("it starts");
    let text = stdout(output, 0);
    assert!(text.starts_with("# What the emulator executes\n"), "{text}");
    let arguments = ["support", "--format", "json"];
    let output = tailjump().args(arguments).output().expect("it starts");
    assert_eq!(json(&stdout(output, 0))["schema"], "tailjump.support/1");
}

/// @brief Code that writes some bytes of the stack to the standard output and
/// ends: mov eax, 1; mov edi, 1; lea rsi, [rsp + 16]; mov rsi, [rsi - 8 * SKIP];
/// mov edx, SIZE; syscall; exit.
///
/// @param skip 1 for the name of the program, 0 for the first argument.
///
/// @param size How many bytes to write.
///
/// @return The code.
fn argument_printer(skip: u8, size: u8) -> Vec<u8> {
    let offset = 0_u8.wrapping_sub(8 * skip);
    let call = b"\xb8\x01\0\0\0\xbf\x01\0\0\0\x48\x8d\x74\x24\x10\x48\x8b\x76";
    [&call[..], &[offset, 0xba, size, 0, 0, 0, 0x0f, 0x05], EXIT].concat()
}

#[test]
fn the_program_does_not_see_the_path_of_its_file() {
    let path = write("run-path", &program_with(&argument_printer(1, 19), 0x200));
    let text = stdout(command("run", &path, &[]), 0);
    assert!(text.contains("  stdout  /home/user/program\\x00"), "{text}");
    let options = [
        "--program-path",
        "/tmp/../x",
        "--argv0",
        "[another name here]",
    ];
    let text = stdout(command("run", &path, &options), 0);
    assert!(text.contains("  stdout  [another name here]\n"), "{text}");
    let options = ["--program-path", "/tmp/another/place/"];
    let text = stdout(command("run", &path, &options), 0);
    assert!(text.contains("  stdout  /tmp/another/place/\n"), "{text}");
}

#[test]
fn the_environment_is_what_the_options_say() {
    // It goes after the name, whose size is 4 with its NUL.
    let path = write("run-env", &program_with(&argument_printer(1, 31), 0x200));
    let run = |options: &[&str]| {
        let options = [&["--argv0", "abc"], options].concat();
        stdout(command("run", &path, &options), 0)
    };
    let text = run(&[]);
    assert!(
        text.contains(r"abc\x00SHELL=/bin/sh\x00PWD=/home/u"),
        "{text}"
    );
    let text = run(&["--env", "SHELL=x", "--env", "SHE=y"]);
    assert!(
        text.contains(r"abc\x00SHELL=x\x00PWD=/home/user\x00"),
        "{text}"
    );
    let text = run(&[
        "--clear-env",
        "--env",
        "A=1",
        "--env",
        "B=2=3",
        "--env",
        "A=",
    ]);
    assert!(
        text.contains(r"abc\x00A=\x00B=2=3\x00/home/user/prog"),
        "{text}"
    );
    for wrong in ["A", "=b", ""] {
        let output = command("run", &path, &["--env", wrong]);
        assert_eq!(output.status.code(), Some(2), "{wrong}");
    }
}

/// @brief The program asks for a file of this machine by its real path and by
/// one that climbs. It gets neither, and the file is as it was.
#[test]
fn a_file_of_this_machine_does_not_exist_for_the_program() {
    let canary = write("run-canary", b"the canary\n");
    let path = canary.to_str().expect("the directory is UTF-8");
    let climbing = format!("../../../../../../../..{path}");
    // lea rdi, [rip + 57]; mov esi, FLAGS; mov eax, 2; syscall; mov edi, eax;
    // neg edi; mov eax, 60; syscall
    for (index, name) in [path, &climbing].into_iter().enumerate() {
        // O_RDONLY, and O_RDWR with O_CREAT and O_TRUNC.
        for flags in [[0, 0], [0x42, 2]] {
            let mut code = b"\x48\x8d\x3d\x39\0\0\0\xbe".to_vec();
            code.extend([flags[0], flags[1], 0, 0]);
            code.extend(b"\xb8\x02\0\0\0\x0f\x05\x89\xc7\xf7\xdf\xb8\x3c\0\0\0\x0f\x05");
            code.resize(64, 0);
            code.extend(name.as_bytes());
            code.push(0);
            if code.len() > 0x100 {
                // The path of the directory is too long for the file.
                return;
            }
            let file = format!("run-open-{index}-{}", flags[0]);
            let file = write(&file, &program_with(&code, 0x200));
            let text = stdout(command("run", &file, &[]), 0);
            // ENOENT
            assert!(text.contains("exited with code 2\n"), "{text}");
            let expected = format!("files that do not exist for the program: 1\n  {name}\n");
            assert!(text.contains(&expected), "{text}");
            let content = std::fs::read(&canary).expect("it is still there");
            assert_eq!(content, b"the canary\n");
        }
    }
}

/// @brief Makes a program that writes the first 16 bytes of a file, or ends with
/// the number of the error if it does not exist.
///
/// @param path The path of the file.
///
/// @return The program.
fn reader(path: &str) -> Vec<u8> {
    // mov edi, 0x400180; xor esi, esi; mov eax, 2; syscall; mov edi, eax;
    // neg edi; test eax, eax; js end; mov edi, eax; mov esi, 0x4001e0;
    // mov edx, 16; xor eax, eax; syscall; mov edx, eax; mov edi, 1; mov eax, 1;
    // syscall; xor edi, edi; end: mov eax, 60; syscall
    let mut code = b"\xbf\x80\x01\x40\0\x31\xf6\xb8\x02\0\0\0\x0f\x05\x89\xc7\xf7\xdf\
        \x85\xc0\x78\x20\x89\xc7\xbe\xe0\x01\x40\0\xba\x10\0\0\0\x31\xc0\x0f\x05\
        \x89\xc2\xbf\x01\0\0\0\xb8\x01\0\0\0\x0f\x05\x31\xff\xb8\x3c\0\0\0\x0f\x05"
        .to_vec();
    code.resize(0x80, 0);
    code.extend(path.as_bytes());
    code.push(0);
    program_with(&code, 0x200)
}

#[test]
fn a_file_that_is_given_has_only_the_name_for_the_program() {
    let host = write("run-given", b"what it has\n");
    let other = write("run-given-other", b"something else\n");
    let path = write("run-given-reader", &reader("/data/in"));
    let given = |host: &std::path::Path| format!("/data/in={}", host.display());
    let arguments = ["--file", &given(&host), "--format", "json"];
    let report = stdout(command("run", &path, &arguments), 0);
    let shown = json(&report);
    assert_eq!(shown["output"][0]["data"], "what it has\\x0a");
    assert_eq!(shown["missing_files"]["total"], 0);
    // The program and its report do not know where it is in this machine.
    assert!(!report.contains("run-given"), "{report}");

    // Of two with one name, the last one counts.
    let arguments = ["--file", &given(&host), "--file", &given(&other)];
    let shown = stdout(command("run", &path, &arguments), 0);
    assert!(shown.contains("something else"), "{shown}");

    // Only the name that was given exists, and not the one of this machine.
    let name = host.to_str().expect("UTF-8");
    if name.len() < 0x60 {
        let path = write("run-given-host", &reader(name));
        let shown = stdout(command("run", &path, &["--file", &given(&host)]), 0);
        assert!(shown.contains("exited with code 2\n"), "{shown}");
    }
}

#[test]
fn a_file_that_cannot_be_given_stops_the_command() {
    let path = write("run-not-given", &program(None));
    let host = write("run-not-given-host", &[7; 3000]);
    let host = host.to_str().expect("UTF-8");
    for wrong in ["", "/a", "/a=", "=/b", "a=/b", "../a=/b"] {
        for name in ["run", "unpack"] {
            let output = command(name, &path, &["--file", wrong]);
            assert_eq!(output.status.code(), Some(2), "{wrong}");
        }
    }
    let gone = format!("/a={host}\x1b.gone");
    let line = complaint(&command("run", &path, &["--file", &gone]), 1);
    assert!(line.contains("cannot read"), "{line}");
    // The limit is for all of them together, and a file without end reaches it.
    let one = format!("/a={host}");
    let two = format!("/b={host}");
    let size = |bytes| ["--max-size", bytes, "--file", &one, "--file", &two];
    stdout(command("run", &path, &size("6000")), 0);
    let line = complaint(&command("run", &path, &size("5999")), 4);
    assert!(line.contains("--max-size"), "{line}");
    #[cfg(unix)]
    complaint(
        &command(
            "run",
            &path,
            &["--file", "/z=/dev/zero", "--max-size", "9999"],
        ),
        4,
    );
}

#[test]
fn a_terabyte_of_memory_is_refused() {
    // xor edi, edi; mov rsi, 1 << 40; mov edx, 3; mov r10d, 0x22; mov r8, -1;
    // xor r9d, r9d; mov eax, 9; syscall; mov edi, eax; neg edi; mov eax, 60;
    // syscall
    let code = b"\x31\xff\x48\xbe\0\0\0\0\0\x01\0\0\xba\x03\0\0\0\x41\xba\x22\0\0\0\
        \x49\xc7\xc0\xff\xff\xff\xff\x45\x31\xc9\xb8\x09\0\0\0\x0f\x05\
        \x89\xc7\xf7\xdf\xb8\x3c\0\0\0\x0f\x05";
    let path = write("run-terabyte", &program_with(code, 0x200));
    let text = stdout(command("run", &path, &[]), 0);
    // ENOMEM
    assert!(text.contains("exited with code 12\n"), "{text}");
}

#[test]
fn memory_in_too_many_pieces_ends_the_run() {
    // mov r10d, 0x4022; mov r8, -1; mov edx, 3; mov esi, 4096; again: xor edi,
    // edi; mov eax, 9; syscall; xor edx, 2; jmp again
    let code = b"\x41\xba\x22\x40\0\0\x49\xc7\xc0\xff\xff\xff\xff\xba\x03\0\0\0\
        \xbe\0\x10\0\0\x31\xff\xb8\x09\0\0\0\x0f\x05\x83\xf2\x02\xeb\xf2";
    let path = write("run-pieces", &program_with(code, 0x200));
    let text = stdout(command("run", &path, &[]), 5);
    assert!(
        text.contains("divided its memory in too many pieces"),
        "{text}"
    );
}

#[test]
fn many_missing_files_are_counted_and_not_all_shown() {
    // mov ebx, 300; again: lea rdi, [rip + 57]; xor esi, esi; mov eax, 2;
    // syscall; dec ebx; jnz again; exit
    let mut code = b"\xbb\x2c\x01\0\0\x48\x8d\x3d\x34\0\0\0\x31\xf6\xb8\x02\0\0\0\
        \x0f\x05\xff\xcb\x75\xec"
        .to_vec();
    code.extend(EXIT);
    code.resize(64, 0);
    code.extend(b"/a\x1b[2J\0");
    let path = write("run-missing", &program_with(&code, 0x200));
    let text = stdout(command("run", &path, &[]), 0);
    assert!(text.contains("for the program: 300\n"), "{text}");
    assert_eq!(text.matches(r"  /a\x1b[2J").count(), 256);
    assert!(text.ends_with("  and 44 more\n"), "{text}");
}
