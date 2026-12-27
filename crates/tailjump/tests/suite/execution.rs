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
        // xor eax, eax; mov [rax], eax
        (b"\x31\xc0\x89\x00", "SIGSEGV", "page_fault", 1),
        // mov rsp, 1 << 63; push rax
        (
            b"\x48\xbc\0\0\0\0\0\0\0\x80\x50",
            "SIGBUS",
            "stack_fault",
            1,
        ),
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
fn an_instruction_that_is_not_supported_is_described() {
    // nop; cpuid
    let run = result(b"\x90\x0f\xa2", &RunOptions::default());
    let expected = json!({
        "schema": "tailjump.run/1",
        "outcome": {
            "kind": "unsupported_instruction",
            "address": "0x401001",
            "bytes": "0fa2",
            "mnemonic": "cpuid",
        },
        "instructions": 1,
        "output": [],
        "unknown_system_calls": { "total": 0, "first": [] },
    });
    assert_eq!(report(&run), expected);
}

#[test]
fn an_unknown_system_call_returns_or_ends_the_run() {
    // mov eax, 319; syscall; mov edi, eax; mov eax, 60; syscall
    let code = b"\xb8\x3f\x01\0\0\x0f\x05\x89\xc7\xb8\x3c\0\0\0\x0f\x05";
    let run = result(code, &RunOptions::default());
    // -38 in 8 bits.
    assert_eq!(run.outcome, Outcome::Exited { code: 218 });
    assert_eq!(run.unknown_system_calls.total, 1);
    let call = run.unknown_system_calls.first[0].clone();
    assert_eq!((call.number, call.name), (319, Some("memfd_create")));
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
    assert_eq!(report["outcome"]["name"], "memfd_create");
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
