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

use crate::calls::{FIRST_PATH, MEMORY, NUMBERS, OUTPUT_LIMIT, PATH_ROOM, PATHS, Session, memory};
use crate::linux::Linux;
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
    let expected = [
        (0, "read"),
        (1, "write"),
        (2, "open"),
        (3, "close"),
        (4, "stat"),
        (5, "fstat"),
        (6, "lstat"),
        (8, "lseek"),
        (9, "mmap"),
        (10, "mprotect"),
        (11, "munmap"),
        (12, "brk"),
        (13, "rt_sigaction"),
        (14, "rt_sigprocmask"),
        (16, "ioctl"),
        (17, "pread64"),
        (19, "readv"),
        (20, "writev"),
        (25, "mremap"),
        (26, "msync"),
        (35, "nanosleep"),
        (39, "getpid"),
        (41, "socket"),
        (42, "connect"),
        (44, "sendto"),
        (59, "execve"),
        (60, "exit"),
        (63, "uname"),
        (77, "ftruncate"),
        (89, "readlink"),
        (96, "gettimeofday"),
        (97, "getrlimit"),
        (101, "ptrace"),
        (102, "getuid"),
        (104, "getgid"),
        (107, "geteuid"),
        (108, "getegid"),
        (110, "getppid"),
        (158, "arch_prctl"),
        (186, "gettid"),
        (201, "time"),
        (218, "set_tid_address"),
        (228, "clock_gettime"),
        (230, "clock_nanosleep"),
        (231, "exit_group"),
        (257, "openat"),
        (267, "readlinkat"),
        (273, "set_robust_list"),
        (302, "prlimit64"),
        (318, "getrandom"),
        (319, "memfd_create"),
        (322, "execveat"),
    ];
    assert_eq!(names, expected);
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
    let mut linux = Linux::new();
    let many = UnknownCalls::KEPT as u64 + 10;
    for number in 0..many {
        assert_eq!(linux.call(5000 + number, &[number, 2, 3, 4, 5, 6]), -38);
    }
    let calls = linux.process.unknown_calls();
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
    let mut linux = Linux::new();
    linux.process = Process::new(OUTPUT_LIMIT).with_strict_calls(true);
    // The kernel does not look at the upper half of RAX.
    let end = linux.try_call(0xffff_ffff_0000_0039, &[]);
    assert!(matches!(end, Err(End::Unknown(call)) if call.number == 57));
    assert_eq!(linux.process.unknown_calls().total(), 1);
}

#[test]
fn the_random_calls_have_every_number_of_the_table() {
    let table = TABLE.iter().map(|call| u64::from(call.number));
    assert_eq!(table.chain([5000]).collect::<Vec<_>>(), NUMBERS);
}

#[test]
fn ptrace_is_only_known_with_the_request_that_there_is() {
    // Found by the fuzz target `syscall`, whose model did not have the call.
    let mut session = Session::new(false);
    for request in [0, 0, 16, 1 << 32] {
        let flow = session.check(101, [request, 0, 0, 0, 0, 0]);
        assert_eq!(flow, ControlFlow::Continue(()), "{request:#x}");
    }
    let mut strict = Session::new(true);
    assert!(strict.check(101, [0; 6]).is_continue());
    assert!(strict.check(101, [16, 0, 0, 0, 0, 0]).is_break());
}

#[test]
fn any_call_with_any_argument_keeps_the_rules() {
    let mut random = Random::new(0x2026_1227_0000_0001);
    let sizes = [0, 1, 4096, 5000, 3 * 4096, 1 << 21, 1 << 40, u64::MAX];
    let (mut ends, mut successes) = (0, [0; NUMBERS.len()]);
    for round in 0..3000 {
        let mut session = Session::new(round % 3 == 0);
        for _ in 0..30 {
            let index = random.below(NUMBERS.len());
            let number = NUMBERS[index];
            if matches!(number, 60 | 231 | 5000) && random.below(8) != 0 {
                continue;
            }
            let mut arguments = [(); 6].map(|()| match random.below(8) {
                0 => random.next(),
                1 => random.pick(&sizes),
                2 => MEMORY + random.below(6 * 4096) as u64,
                3 => MEMORY + 4096 * random.below(16) as u64,
                4 => FIRST_PATH + PATH_ROOM * random.below(PATHS.len()) as u64,
                _ => random.below(64) as u64,
            });
            match number {
                0 | 1 | 3 | 5 | 8 | 16 | 17 | 19 | 20 | 42 | 44 | 77 if random.below(4) != 0 => {
                    arguments[0] = random.below(6) as u64;
                    arguments[1] = arguments[1].max(random.below(9000) as u64);
                }
                9 if random.below(4) != 0 => {
                    arguments[1] = random.pick(&sizes);
                    arguments[2] = random.below(8) as u64;
                    arguments[3] = random.pick(&[0x22, 0x32, 0x21, 1, 2, 0x11, 0x12, 0x62]);
                    arguments[4] = random.below(6) as u64;
                    arguments[5] = 4096 * random.below(3) as u64;
                }
                25 if random.below(8) != 0 => {
                    arguments[0] = MEMORY + 4096 * random.below(6) as u64;
                    arguments[1] = 4096 * random.below(3) as u64;
                    arguments[2] = 4096 * random.below(5) as u64;
                    arguments[3] = random.pick(&[0, 1, 1, 1, 2, 3]);
                }
                41 if random.below(8) != 0 => {
                    arguments[0] = random.pick(&[1, 2, 10, 16]);
                    arguments[1] = random.pick(&[1, 2, 3, 0x80801]);
                    arguments[2] = 0;
                }
                2 | 89 | 319 if random.below(4) != 0 => {
                    arguments[0] = FIRST_PATH + PATH_ROOM * random.below(PATHS.len()) as u64;
                    arguments[1] = MEMORY + 4096;
                }
                _ => {}
            }
            let pages = session.mapped_pages();
            if session.check(number, arguments).is_break() {
                ends += 1;
                break;
            }
            successes[index] += u32::from(session.mapped_pages() != pages);
        }
    }
    assert!(ends > 100, "{ends}");
    // mmap, munmap, brk and mremap are not only refused.
    for number in [9, 11, 12, 25] {
        let index = NUMBERS.iter().position(|known| *known == number);
        let count = successes[index.expect("it is there")];
        assert!(count > 100, "{number}: {count}");
    }
}

#[test]
fn errors_have_the_numbers_and_names_of_linux() {
    for (error, code, name) in [
        (Errno::Eperm, 1, "EPERM"),
        (Errno::Enoent, 2, "ENOENT"),
        (Errno::Esrch, 3, "ESRCH"),
        (Errno::Ebadf, 9, "EBADF"),
        (Errno::Eagain, 11, "EAGAIN"),
        (Errno::Enomem, 12, "ENOMEM"),
        (Errno::Eacces, 13, "EACCES"),
        (Errno::Efault, 14, "EFAULT"),
        (Errno::Eexist, 17, "EEXIST"),
        (Errno::Enodev, 19, "ENODEV"),
        (Errno::Enotdir, 20, "ENOTDIR"),
        (Errno::Einval, 22, "EINVAL"),
        (Errno::Emfile, 24, "EMFILE"),
        (Errno::Enotty, 25, "ENOTTY"),
        (Errno::Etxtbsy, 26, "ETXTBSY"),
        (Errno::Efbig, 27, "EFBIG"),
        (Errno::Espipe, 29, "ESPIPE"),
        (Errno::Epipe, 32, "EPIPE"),
        (Errno::Enametoolong, 36, "ENAMETOOLONG"),
        (Errno::Enosys, 38, "ENOSYS"),
        (Errno::Eloop, 40, "ELOOP"),
        (Errno::Eoverflow, 75, "EOVERFLOW"),
        (Errno::Enotsock, 88, "ENOTSOCK"),
        (Errno::Edestaddrreq, 89, "EDESTADDRREQ"),
        (Errno::Eprotonosupport, 93, "EPROTONOSUPPORT"),
        (Errno::Esocktnosupport, 94, "ESOCKTNOSUPPORT"),
        (Errno::Eopnotsupp, 95, "EOPNOTSUPP"),
        (Errno::Eafnosupport, 97, "EAFNOSUPPORT"),
        (Errno::Enetunreach, 101, "ENETUNREACH"),
        (Errno::Enotconn, 107, "ENOTCONN"),
        (Errno::Econnrefused, 111, "ECONNREFUSED"),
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
        (Exception::FloatingPoint, 8, "SIGFPE"),
        (Exception::InvalidOpcode, 4, "SIGILL"),
        (Exception::Breakpoint, 5, "SIGTRAP"),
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
