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
        "file         {}\noutcome      exited with code 0\ninstructions 8\n\noutput\n  stdout  hello\n",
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
    // It writes 256 bytes of its stack, where AT_RANDOM and the names are:
    // mov eax, 1; mov edi, 1; mov rsi, rsp; mov edx, 256; syscall; exit.
    let code = b"\xb8\x01\0\0\0\xbf\x01\0\0\0\x48\x89\xe6\xba\0\x01\0\0\x0f\x05";
    let path = write("run-twice", &program_with(&[code, EXIT].concat(), 0x200));
    let run = || command("run", &path, &["--format", "json", "--", "a", "b"]);
    let (first, second) = (run(), run());
    assert_eq!(first.stdout, second.stdout);
    let text = stdout(first, 0);
    assert!(text.contains("tailjump AT_RAND"), "{text}");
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
    let path = write("run-cpuid", &program_with(b"\x0f\xa2", 0x200));
    let text = stdout(command("run", &path, &[]), 6);
    assert!(
        text.contains("the instruction cpuid (0f a2) at 0x400100"),
        "{text}"
    );

    // mov eax, 5000; syscall, and then the same with a name.
    let code = [&b"\xb8\x88\x13\0\0\x0f\x05\xb8\x09\0\0\0\x0f\x05"[..], EXIT].concat();
    let path = write("run-calls", &program_with(&code, 0x200));
    let text = stdout(command("run", &path, &[]), 0);
    assert!(text.contains("does not have: 2\n"), "{text}");
    assert!(text.contains("  0x40010c  mmap (9) 0x0 "), "{text}");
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
