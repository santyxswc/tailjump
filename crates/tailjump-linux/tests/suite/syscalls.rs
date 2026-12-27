/*
 * @file syscalls.rs
 * @brief Tests of the system calls.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Tests of the system calls.

use std::ops::ControlFlow;

use tailjump_core::cpu::Cpu;
use tailjump_core::exec::{Exception, Protection};
use tailjump_core::inst::Gpr;
use tailjump_core::mem::{AddressSpace, Fault, FaultKind, PAGE_SIZE};
use tailjump_linux::binfmt::{Layout, map_stack};
use tailjump_linux::errno::Errno;
use tailjump_linux::process::{Call, Process, Stream, UnknownCalls};
use tailjump_linux::signal::Signal;
use tailjump_linux::syscalls::{End, TABLE, dispatch, name};

use crate::calls::{MEMORY, OUTPUT_LIMIT, check, memory};
use crate::random::Random;

/// @brief Writes and gives what the program finds in RAX.
///
/// @param space The memory.
///
/// @param process The process.
///
/// @param arguments The descriptor, the address and the count.
///
/// @return The result.
///
/// @retval `Err(End)` The program ended.
fn write(space: &mut AddressSpace, process: &mut Process, arguments: [u64; 3]) -> Result<i64, End> {
    let mut cpu = Cpu::new();
    cpu.set_gpr(Gpr::Rax, 1);
    for (register, value) in [Gpr::Rdi, Gpr::Rsi, Gpr::Rdx].into_iter().zip(arguments) {
        cpu.set_gpr(register, value);
    }
    match dispatch(&mut cpu, space, process) {
        ControlFlow::Continue(()) => Ok(cpu.gpr(Gpr::Rax).cast_signed()),
        ControlFlow::Break(end) => Err(end),
    }
}

/// @brief The size of each piece of the output and its stream.
///
/// @param process The process.
///
/// @return The pieces.
fn pieces(process: &Process) -> Vec<(Stream, usize)> {
    let pieces = process.output().pieces();
    pieces
        .map(|(stream, bytes)| (stream, bytes.len()))
        .collect()
}

#[test]
fn the_table_has_a_name_for_each_number_and_no_number_twice() {
    let names: Vec<_> = TABLE
        .iter()
        .map(|call| (call.number, call.name()))
        .collect();
    assert_eq!(names, [(1, "write"), (60, "exit"), (231, "exit_group")]);
}

#[test]
fn the_names_are_those_of_the_kernel() {
    for (number, expected) in [
        (0, Some("read")),
        (2, Some("open")),
        (9, Some("mmap")),
        (10, Some("mprotect")),
        (158, Some("arch_prctl")),
        (257, Some("openat")),
        (319, Some("memfd_create")),
        (334, Some("rseq")),
        (337, None),
        (423, None),
        (424, Some("pidfd_send_signal")),
        (435, Some("clone3")),
        (469, Some("file_setattr")),
        (470, None),
        (u32::MAX, None),
    ] {
        assert_eq!(name(number), expected, "{number}");
    }
}

#[test]
fn both_outputs_are_kept_in_order() {
    let (mut space, mut process) = (memory(), Process::new(OUTPUT_LIMIT));
    assert!(process.output().is_empty());
    // The kernel does not look at the upper half of a descriptor.
    for (descriptor, count) in [(1, 3), ((7 << 32) | 1, 4), (2, 5), (1, 0), (2, 1), (1, 2)] {
        let result = write(&mut space, &mut process, [descriptor, MEMORY, count]);
        assert_eq!(result, Ok(count.cast_signed()));
    }
    let expected = [
        (Stream::Stdout, 7),
        (Stream::Stderr, 6),
        (Stream::Stdout, 2),
    ];
    assert_eq!(pieces(&process), expected);
    assert_eq!(process.output().len(), 15);
    let (_, first) = process.output().pieces().next().expect("three pieces");
    assert_eq!(first, [0, 1, 2, 0, 1, 2, 3]);
}

#[test]
fn a_buffer_that_is_readable_in_part_is_written_in_part() {
    let (mut space, mut process) = (memory(), Process::new(OUTPUT_LIMIT));
    let hole = MEMORY + 2 * PAGE_SIZE;
    let result = write(&mut space, &mut process, [1, hole - 10, 5000]);
    assert_eq!(result, Ok(10));
    // Nothing of it, whether nothing is there or it has no permission.
    for address in [
        0,
        hole,
        hole + PAGE_SIZE,
        0x7fff_ffff_e000,
        u64::MAX,
        1 << 63,
    ] {
        let result = write(&mut space, &mut process, [1, address, 8]);
        assert_eq!(result, Ok(-14), "{address:#x}");
    }
    assert_eq!(process.output().len(), 10);
}

#[test]
fn the_whole_buffer_has_to_be_below_the_end_of_the_addresses() {
    let layout = Layout::default();
    let (mut space, mut process) = (memory(), Process::new(OUTPUT_LIMIT));
    map_stack(&mut space, &layout).expect("it is free");
    let last = layout.map_window - 8;
    assert_eq!(write(&mut space, &mut process, [1, last, 8]), Ok(8));
    // It is not written in part, although its start can be read.
    assert_eq!(write(&mut space, &mut process, [1, last, 9]), Ok(-14));
}

#[test]
fn what_does_not_fit_in_the_limit_ends_the_run() {
    let mut space = memory();
    let mut process = Process::new(5000);
    assert_eq!(write(&mut space, &mut process, [1, MEMORY, 4990]), Ok(4990));
    assert_eq!(write(&mut space, &mut process, [2, MEMORY, 10]), Ok(10));
    assert_eq!(process.output().room(), 0);
    // Nothing more to write is not more than the limit.
    assert_eq!(write(&mut space, &mut process, [1, MEMORY, 0]), Ok(0));
    let end = write(&mut space, &mut process, [1, MEMORY, 1]);
    assert_eq!(end, Err(End::OutputLimit));

    let mut process = Process::new(5000);
    let end = write(&mut space, &mut process, [1, MEMORY, 8192]);
    assert_eq!(end, Err(End::OutputLimit));
    assert_eq!(pieces(&process), [(Stream::Stdout, 5000)]);
}

#[test]
fn unknown_calls_are_kept_up_to_a_limit() {
    let (mut space, mut process) = (memory(), Process::new(OUTPUT_LIMIT));
    let many = UnknownCalls::KEPT as u64 + 10;
    for number in 0..many {
        let arguments = [number, 2, 3, 4, 5, 6];
        let _ = check(&mut space, &mut process, false, 5000 + number, arguments);
    }
    let calls = process.unknown_calls();
    assert_eq!(calls.total(), many);
    assert_eq!(calls.first().len(), UnknownCalls::KEPT);
    let second = Call {
        number: 5001,
        arguments: [1, 2, 3, 4, 5, 6],
        next: 0x40_1002,
    };
    assert_eq!(calls.first()[1], second);
}

#[test]
fn a_strict_process_ends_at_an_unknown_call() {
    let mut process = Process::new(OUTPUT_LIMIT).with_strict_calls(true);
    // The kernel does not look at the upper half of RAX.
    let number = 0xffff_ffff_0000_0009;
    let flow = check(&mut memory(), &mut process, true, number, [0; 6]);
    assert!(matches!(flow, ControlFlow::Break(End::Unknown(call)) if call.number == 9));
    assert_eq!(process.unknown_calls().total(), 1);
}

#[test]
fn any_call_with_any_argument_keeps_the_rules() {
    let mut random = Random::new(0x2026_1227_0000_0001);
    let numbers = [1, 1, 1, 1, 1, 1, 60, 231, 9, 1 << 32 | 1, u64::MAX];
    let mut ends = 0;
    for round in 0..300 {
        let strict = round % 3 == 0;
        let mut space = memory();
        let mut process = Process::new(OUTPUT_LIMIT).with_strict_calls(strict);
        for _ in 0..20 {
            let number = random.pick(&numbers);
            let mut arguments = [(); 6].map(|()| random.next());
            if random.below(8) != 0 {
                arguments[0] = random.below(4) as u64;
                arguments[1] = MEMORY + random.below(6 * 4096) as u64;
                arguments[2] = random.below(3 * 4096) as u64;
            }
            if check(&mut space, &mut process, strict, number, arguments).is_break() {
                ends += 1;
                break;
            }
        }
    }
    assert!(ends > 100, "{ends}");
}

#[test]
fn errors_have_the_numbers_and_names_of_linux() {
    for (error, code, name) in [
        (Errno::Ebadf, 9, "EBADF"),
        (Errno::Efault, 14, "EFAULT"),
        (Errno::Enosys, 38, "ENOSYS"),
    ] {
        assert_eq!((error.code(), &*error.to_string()), (code, name));
        assert_eq!(error.register().cast_signed(), -i64::from(code));
    }
}

#[test]
fn exceptions_become_the_signals_of_linux() {
    let page_fault = |kind| Exception::PageFault(Fault { address: 1, kind });
    for (exception, number, name) in [
        (Exception::DivideError, 8, "SIGFPE"),
        (Exception::InvalidOpcode, 4, "SIGILL"),
        (Exception::StackFault { address: 1 }, 7, "SIGBUS"),
        (
            Exception::GeneralProtection(Protection::Privileged),
            11,
            "SIGSEGV",
        ),
        (page_fault(FaultKind::Unmapped), 11, "SIGSEGV"),
        (page_fault(FaultKind::BeyondObject), 7, "SIGBUS"),
    ] {
        let signal = Signal::of(&exception);
        assert_eq!((signal.number(), &*signal.to_string()), (number, name));
    }
}
