/*
 * @file execution.rs
 * @brief Tests of running a program.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Tests of running a program.

use std::time::Duration;

use serde_json::{Value, json};
use tailjump::{Hex, NoRun, Outcome, Run, RunLimit, RunOptions, StackError, run};
use tailjump_elf::{Header, Segment};

use crate::build::{BASE, DATA, RWX, file, load};

/// @brief Address of the first instruction.
const CODE: u64 = BASE + DATA;

/// @brief A program of one segment with memory after its code.
///
/// @param code The code.
///
/// @param memory Size of the segment in memory.
///
/// @return The file.
fn program(code: &[u8], memory: u64) -> Vec<u8> {
    let header = Header {
        e_entry: CODE,
        ..Header::default()
    };
    let segment = Segment {
        p_memsz: memory,
        ..load(DATA, code.len() as u64, RWX)
    };
    file(header, &[segment], code)
}

/// @brief Runs a program that has to start.
///
/// @param code The code.
///
/// @param options What it can take.
///
/// @return The result.
fn result(code: &[u8], options: &RunOptions) -> Run {
    run(&program(code, 0x1000), options).expect("it starts")
}

/// @brief The report of a run.
///
/// @param run The run.
///
/// @return The JSON value.
fn report(run: &Run) -> Value {
    serde_json::to_value(run).expect("plain data")
}

#[test]
fn a_program_that_crashes_is_a_result() {
    for (code, signal, exception, executed) in [
        // xor ecx, ecx; div ecx
        (&b"\x31\xc9\xf7\xf1"[..], "SIGFPE", "divide_error", 1),
        // push es, which 64-bit code does not have
        (b"\x06", "SIGILL", "invalid_opcode", 0),
        (b"\xf4", "SIGSEGV", "general_protection", 0),
        (b"\x0f\x0b", "SIGILL", "invalid_opcode", 0),
        // xor eax, eax; mov [rax], eax
        (b"\x31\xc0\x89\x00", "SIGSEGV", "page_fault", 1),
        // mov rsp, 1 << 63; push rax
        (
            b"\x48\xbc\0\0\0\0\0\0\0\x80\x50",
            "SIGBUS",
            "stack_fault",
            1,
        ),
        // mov rax, 1 << 63; mov [rax], eax
        (
            b"\x48\xb8\0\0\0\0\0\0\0\x80\x89\x00",
            "SIGSEGV",
            "general_protection",
            1,
        ),
        // vzeroupper, rdrand eax and xgetbv, which the processor does not have
        (b"\xc5\xf8\x77", "SIGILL", "invalid_opcode", 0),
        (b"\x0f\xc7\xf0", "SIGILL", "invalid_opcode", 0),
        (b"\x0f\x01\xd0", "SIGILL", "invalid_opcode", 0),
    ] {
        let run = result(code, &RunOptions::default());
        let report = report(&run);
        assert_eq!(report["outcome"]["kind"], "killed");
        assert_eq!(report["outcome"]["signal"], signal);
        assert_eq!(report["outcome"]["exception"], exception);
        assert_eq!(run.instructions, Some(executed));
        let size = if executed == 0 {
            0
        } else {
            code.len() as u64 - 2
        };
        let size = if signal == "SIGBUS" { 10 } else { size };
        assert_eq!(report["outcome"]["address"], format!("{:#x}", CODE + size));
        assert_ne!(report["outcome"]["message"], "");
    }
}

#[test]
fn a_stack_that_grows_without_end_meets_a_page_that_is_not_there() {
    // push rax; jmp to it
    let run = result(b"\x50\xeb\xfd", &RunOptions::default());
    let report = report(&run);
    assert_eq!(report["outcome"]["signal"], "SIGSEGV");
    assert_eq!(report["outcome"]["exception"], "page_fault");
    // A stack of 8 MiB, less what it starts with.
    let pushes = run.instructions.expect("it is not the time") / 2;
    assert!((0xf_fe00..0x10_0000).contains(&pushes), "{pushes}");
}

#[test]
fn time_only_goes_by_with_the_program() {
    // rdtsc; mov ebx, eax; rdtsc; sub eax, ebx; mov edi, eax; mov eax, 60; syscall
    let code = b"\x0f\x31\x89\xc3\x0f\x31\x29\xd8\x89\xc7\xb8\x3c\0\0\0\x0f\x05";
    let run = result(code, &RunOptions::default());
    assert_eq!(run.outcome, Outcome::Exited { code: 2 });

    // The same with nanosleep({1000000, 0}, 0) in the middle. The exit code is
    // the difference in units of 2^43 nanoseconds.
    // rdtsc; shl rdx, 32; lea rbx, [rax + rdx]
    let first = b"\x0f\x31\x48\xc1\xe2\x20\x48\x8d\x1c\x10";
    // push 0; push 1000000; mov rdi, rsp; xor esi, esi; mov eax, 35; syscall
    let sleep = b"\x6a\0\x68\x40\x42\x0f\0\x48\x89\xe7\x31\xf6\xb8\x23\0\0\0\x0f\x05";
    // rdtsc; shl rdx, 32; add rax, rdx; sub rax, rbx; shr rax, 43;
    // mov edi, eax; mov eax, 60; syscall
    let second = b"\x0f\x31\x48\xc1\xe2\x20\x48\x01\xd0\x48\x29\xd8\x48\xc1\xe8\x2b\
        \x89\xc7\xb8\x3c\0\0\0\x0f\x05";
    let code = [&first[..], sleep, second].concat();
    let started = std::time::Instant::now();
    let run = result(&code, &RunOptions::default());
    // 10^15 / 2^43
    assert_eq!(run.outcome, Outcome::Exited { code: 113 });
    assert!(started.elapsed() < Duration::from_secs(60));
}

#[test]
fn an_instruction_that_is_not_supported_is_described() {
    // nop; emms
    let run = result(b"\x90\x0f\x77", &RunOptions::default());
    let expected = json!({
        "schema": "tailjump.run/1",
        "format": "elf64",
        "os": "linux",
        "arch": "x86-64",
        "outcome": {
            "kind": "unsupported_instruction",
            "address": "0x401001",
            "bytes": "0f77",
            "mnemonic": "emms",
        },
        "instructions": 1,
        "output": [],
        "unknown_system_calls": { "total": 0, "first": [] },
        "missing_files": { "total": 0, "first": [] },
        "system_calls": { "total": 0, "calls": [] },
        "trace": null,
        "coverage": null,
    });
    assert_eq!(report(&run), expected);
}

#[test]
fn an_unknown_system_call_returns_or_ends_the_run() {
    // mov eax, 57; syscall; mov edi, eax; mov eax, 60; syscall
    let code = b"\xb8\x39\0\0\0\x0f\x05\x89\xc7\xb8\x3c\0\0\0\x0f\x05";
    let run = result(code, &RunOptions::default());
    // -38 in 8 bits.
    assert_eq!(run.outcome, Outcome::Exited { code: 218 });
    assert_eq!(run.unknown_system_calls.total, 1);
    let call = run.unknown_system_calls.first[0].clone();
    assert_eq!((call.number, call.name), (57, Some("fork")));
    assert_eq!(call.address, Hex(CODE + 5));

    let strict = RunOptions {
        strict_syscalls: true,
        ..RunOptions::default()
    };
    let run = result(code, &strict);
    assert_eq!(run.outcome, Outcome::UnsupportedSystemCall(call));
    assert_eq!(run.instructions, Some(2));
    let report = report(&run);
    assert_eq!(report["outcome"]["kind"], "unsupported_system_call");
    assert_eq!(report["outcome"]["name"], "fork");
}

#[test]
fn the_output_is_kept_byte_by_byte() {
    // write(1, message, 4); write(2, message, 4); exit(0)
    let code = b"\xb8\x01\0\0\0\xbf\x01\0\0\0\xbe\x36\x10\x40\0\xba\x04\0\0\0\x0f\x05\
        \xb8\x01\0\0\0\xbf\x02\0\0\0\xbe\x36\x10\x40\0\xba\x04\0\0\0\x0f\x05\
        \xb8\x3c\0\0\0\x31\xff\x0f\x05\x90\x1b\xff\\\n";
    let run = result(code, &RunOptions::default());
    assert_eq!(run.outcome, Outcome::Exited { code: 0 });
    assert_eq!(run.output[0].data.as_bytes(), b"\x1b\xff\\\n");
    let expected = json!([
        { "stream": "stdout", "data": r"\x1b\xff\x5c\x0a" },
        { "stream": "stderr", "data": r"\x1b\xff\x5c\x0a" },
    ]);
    assert_eq!(report(&run)["output"], expected);

    let short = RunOptions {
        max_output: 6,
        ..RunOptions::default()
    };
    let run = result(code, &short);
    let limit = RunLimit::Output;
    assert_eq!(run.outcome, Outcome::Limit { limit });
    assert_eq!(run.output[1].data.as_bytes(), b"\x1b\xff");
}

#[test]
fn a_loop_ends_at_the_limit_of_instructions_or_of_time() {
    let few = RunOptions {
        max_instructions: 1_000_000,
        ..RunOptions::default()
    };
    // jmp $
    let run = result(b"\xeb\xfe", &few);
    let limit = RunLimit::Instructions;
    assert_eq!(run.outcome, Outcome::Limit { limit });
    assert_eq!(run.instructions, Some(1_000_000));

    let short = RunOptions {
        max_instructions: u64::MAX,
        timeout: Duration::from_millis(1),
        ..RunOptions::default()
    };
    // The second one makes system calls: mov eax, 5000; syscall; jmp back.
    for code in [&b"\xeb\xfe"[..], b"\xb8\x88\x13\0\0\x0f\x05\xeb\xf7"] {
        let run = result(code, &short);
        let limit = RunLimit::Time;
        assert_eq!(run.outcome, Outcome::Limit { limit });
        assert_eq!(run.instructions, None);
        assert_eq!(report(&run)["instructions"], Value::Null);
    }
}

#[test]
fn a_program_that_fills_memory_ends_at_its_limit() {
    // It writes a byte in each page: lea rdi, [rip + 0x1000]; again: mov [rdi],
    // al; add rdi, 4096; jmp again.
    let code = b"\x48\x8d\x3d\0\x10\0\0\x88\x07\x48\x81\xc7\0\x10\0\0\xeb\xf5";
    let options = RunOptions {
        max_memory: 1 << 20,
        ..RunOptions::default()
    };
    let run = run(&program(code, 1 << 40), &options).expect("it starts");
    let limit = RunLimit::Memory;
    assert_eq!(run.outcome, Outcome::Limit { limit });
    // Three instructions for each of the 256 pages that fit, more or less.
    let instructions = run.instructions.expect("it is not the time");
    assert!((700..800).contains(&instructions), "{instructions}");
}

#[test]
fn what_cannot_start_is_an_error() {
    let options = RunOptions::default();
    let error = run(b"#!/bin/sh\n", &options).expect_err("not ELF");
    assert_eq!(error.kind(), "refused");
    let value = serde_json::to_value(&error).expect("plain data");
    assert_eq!(
        (&value["schema"], &value["errno"]),
        (&json!("tailjump.error/1"), &json!("ENOEXEC"))
    );

    let path = Segment {
        p_type: 3,
        ..load(DATA, 8, 4)
    };
    let header = Header {
        e_entry: CODE,
        ..Header::default()
    };
    let dynamic = file(header, &[path, load(DATA, 8, RWX)], b"/ld\x1b.so\0");
    let error = run(&dynamic, &options).expect_err("it needs an interpreter");
    assert_eq!(error.kind(), "interpreter");
    let value = serde_json::to_value(&error).expect("plain data");
    assert_eq!(value["kind"], "interpreter");
    let message = value["message"].as_str().expect("a sentence");
    assert!(message.ends_with(r"/ld\x1b.so"), "{message}");

    // The last page of the addresses is of the stack.
    let segment = Segment {
        p_vaddr: 0x7fff_ffff_e000,
        ..load(DATA, 8, RWX)
    };
    let taken = file(header, &[segment], b"12345678");
    let error = run(&taken, &options).expect_err("the place is taken");
    assert_eq!(error.kind(), "killed_while_loading");

    let many = RunOptions {
        arguments: vec![vec![b'a'; 200_000]],
        ..RunOptions::default()
    };
    let error = run(&program(b"\xf4", 0x1000), &many).expect_err("too long");
    assert_eq!(error, NoRun::Stack(StackError::TooLong));
    assert_eq!(error.kind(), "arguments");
    assert_ne!(error.to_string(), "");
}

/// @brief `exit(0)`: mov eax, 60; xor edi, edi; syscall.
const EXIT: &[u8] = b"\xb8\x3c\0\0\0\x31\xff\x0f\x05";

/// @brief Makes a program that writes its stack, from RSP to the end.
///
/// @return The code.
fn stack_printer() -> Vec<u8> {
    // mov rdx, 0x7ffffffff000; sub rdx, rsp; mov rsi, rsp; mov edi, 1;
    // mov eax, 1; syscall
    let code = b"\x48\xba\0\xf0\xff\xff\xff\x7f\0\0\x48\x29\xe2\x48\x89\xe6\
        \xbf\x01\0\0\0\xb8\x01\0\0\0\x0f\x05";
    [&code[..], EXIT].concat()
}

/// @brief Checks that a program finds some strings at the end of its stack.
///
/// @param options What it receives.
///
/// @param strings The name, the arguments, the environment and the path.
fn finds(options: &RunOptions, strings: &[&str]) {
    let run = result(&stack_printer(), options);
    assert_eq!(run.outcome, Outcome::Exited { code: 0 });
    let written = run.output[0].data.as_bytes();
    let mut end = strings.join("\0").into_bytes();
    end.extend([0; 9]);
    assert!(written.ends_with(&end), "{:?}", run.output[0].data);
    let count = 1 + options.arguments.len() as u64;
    assert_eq!(written[..8], count.to_le_bytes());
}

#[test]
fn a_program_sees_nothing_of_this_machine_unless_it_is_given() {
    let environment = [
        "SHELL=/bin/sh",
        "PWD=/home/user",
        "LOGNAME=user",
        "HOME=/home/user",
        "LANG=C.UTF-8",
        "USER=user",
        "PATH=/usr/local/bin:/usr/bin:/bin",
    ];
    let own = "/home/user/program";
    finds(
        &RunOptions::default(),
        &[&[own], &environment[..], &[own]].concat(),
    );
    let options = RunOptions {
        program_path: b"/tmp/x".to_vec(),
        program_name: Some(b"[kworker]".to_vec()),
        arguments: vec![b"one".to_vec(), b"".to_vec()],
        environment: vec![b"A=b".to_vec()],
        ..RunOptions::default()
    };
    finds(&options, &["[kworker]", "one", "", "A=b", "/tmp/x"]);
}

/// @brief Makes a program that opens a path, reads up to 16 bytes of it to its
/// stack and writes them.
///
/// @param path The path.
///
/// @return The code.
fn reader(path: &[u8]) -> Vec<u8> {
    let code = [
        // lea rdi, [rip + 57], after the code; xor esi, esi; mov eax, 2; syscall
        &b"\x48\x8d\x3d\x39\0\0\0\x31\xf6\xb8\x02\0\0\0\x0f\x05"[..],
        // mov edi, eax; mov rsi, rsp; mov edx, 16; xor eax, eax; syscall
        b"\x89\xc7\x48\x89\xe6\xba\x10\0\0\0\x31\xc0\x0f\x05",
        // xor edx, edx; test eax, eax; cmovns edx, eax; mov edi, 1; mov eax, 1;
        // syscall
        b"\x31\xd2\x85\xc0\x0f\x49\xd0\xbf\x01\0\0\0\xb8\x01\0\0\0\x0f\x05",
        EXIT,
    ]
    .concat();
    let gap = 64 - code.len();
    [&code[..], &vec![0x90; gap], path, b"\0"].concat()
}

#[test]
fn a_program_opens_only_what_it_was_given() {
    let options = RunOptions {
        files: vec![(b"/etc/passwd".to_vec(), b"nobody here\n".to_vec())],
        ..RunOptions::default()
    };
    let run = result(&reader(b"/etc/passwd"), &options);
    assert_eq!(run.output[0].data.as_bytes(), b"nobody here\n");
    assert_eq!(run.missing_files.total, 0);

    let run = result(&reader(b"/proc/self/exe"), &RunOptions::default());
    assert_eq!(&run.output[0].data.as_bytes()[..4], b"\x7fELF");

    // The host has the file, and the program does not get it.
    let path = b"../../../../../../../../etc/passwd\x1b";
    for path in [&path[..], &path[..path.len() - 1]] {
        let run = result(&reader(path), &RunOptions::default());
        assert_eq!(run.outcome, Outcome::Exited { code: 0 });
        assert_eq!(run.output, []);
        assert_eq!(run.missing_files.first[0].as_bytes(), path);
        assert_eq!(report(&run)["missing_files"]["total"], 1);
    }

    let wrong = RunOptions {
        files: vec![(b"".to_vec(), Vec::new())],
        ..RunOptions::default()
    };
    let error = tailjump::run(&program(EXIT, 0x1000), &wrong).expect_err("no path");
    assert_eq!(error.kind(), "arguments");
    assert_ne!(error.to_string(), "");
    let large = RunOptions {
        files: vec![(b"/a".to_vec(), vec![1; 1 << 20])],
        max_memory: 1 << 20,
        ..RunOptions::default()
    };
    // The files do not count for the limit of the program.
    let run = result(EXIT, &large);
    assert_eq!(run.outcome, Outcome::Exited { code: 0 });
}

#[test]
fn a_breakpoint_kills_the_program_after_it() {
    let run = result(b"\x90\xcc\x90", &RunOptions::default());
    let outcome = &report(&run)["outcome"];
    assert_eq!(outcome["signal"], "SIGTRAP");
    assert_eq!(outcome["exception"], "breakpoint");
    assert_eq!(outcome["address"], format!("{:#x}", CODE + 2));
}

#[test]
fn a_program_that_maps_without_end_reaches_a_limit() {
    // mov r10d, 0x4022; mov r8, -1; mov edx, 3; mov esi, 4096; again: xor edi,
    // edi; mov eax, 9; syscall; xor edx, 2; jmp again. Two mappings in a row
    // have other permissions, so they are not one.
    let code = b"\x41\xba\x22\x40\0\0\x49\xc7\xc0\xff\xff\xff\xff\xba\x03\0\0\0\
        \xbe\0\x10\0\0\x31\xff\xb8\x09\0\0\0\x0f\x05\x83\xf2\x02\xeb\xf2";
    let run = result(code, &RunOptions::default());
    let limit = RunLimit::Mappings;
    assert_eq!(run.outcome, Outcome::Limit { limit });
    assert_eq!(report(&run)["outcome"]["limit"], "mappings");
}
