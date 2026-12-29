/*
 * @file process_calls.rs
 * @brief Tests of the system calls that a C library makes: the process, its signals, the time, random bytes and the network.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief Tests of the system calls that a C library makes: the process, its
//! signals, the time, random bytes and the network.
//!
//! `samples/src/process.asm` makes most of them on the kernel too, and
//! `samples/run.sh` compares the results.

use std::net::{Ipv4Addr, Ipv6Addr};

use tailjump_core::inst::Segment;
use tailjump_core::mem::{Limit, Limits};
use tailjump_linux::binfmt::Layout;
use tailjump_linux::clock::{BOOT_DATE, START};
use tailjump_linux::network::{NetworkRequest, NetworkRequests, SocketAddress};
use tailjump_linux::random::Random;
use tailjump_linux::syscalls::End;

use crate::linux::{
    CLOSE, FTRUNCATE, LIMITS, LSEEK, Linux, MEMFD, MMAP, MPROTECT, OPEN, PAGE, PREAD, READ,
    SCRATCH, WRITE,
};

/// @brief `stat`.
const STAT: u64 = 4;
/// @brief `lstat`.
const LSTAT: u64 = 6;
/// @brief `fstat`.
const FSTAT: u64 = 5;
/// @brief `rt_sigaction`.
const SIGACTION: u64 = 13;
/// @brief `rt_sigprocmask`.
const SIGPROCMASK: u64 = 14;
/// @brief `ioctl`.
const IOCTL: u64 = 16;
/// @brief `readv`.
const READV: u64 = 19;
/// @brief `writev`.
const WRITEV: u64 = 20;
/// @brief `mremap`.
const MREMAP: u64 = 25;
/// @brief `nanosleep`.
const NANOSLEEP: u64 = 35;
/// @brief `socket`.
const SOCKET: u64 = 41;
/// @brief `connect`.
const CONNECT: u64 = 42;
/// @brief `sendto`.
const SENDTO: u64 = 44;
/// @brief `ptrace`.
const PTRACE: u64 = 101;
/// @brief `gettimeofday`.
const GETTIMEOFDAY: u64 = 96;
/// @brief `getrlimit`.
const GETRLIMIT: u64 = 97;
/// @brief `arch_prctl`.
const ARCH_PRCTL: u64 = 158;
/// @brief `time`.
const TIME: u64 = 201;
/// @brief `clock_gettime`.
const CLOCK: u64 = 228;
/// @brief `clock_nanosleep`.
const CLOCK_NANOSLEEP: u64 = 230;
/// @brief `readlinkat`.
const READLINKAT: u64 = 267;
/// @brief `prlimit64`.
const PRLIMIT: u64 = 302;
/// @brief `getrandom`.
const GETRANDOM: u64 = 318;

/// @brief Nanoseconds in a second.
const SECOND: u64 = 1_000_000_000;
/// @brief Where the calls leave their results.
const RESULT: u64 = SCRATCH + 8 * PAGE;
/// @brief The first address after the memory of the tests.
const END: u64 = SCRATCH + 16 * PAGE;
/// @brief An address where nothing is mapped.
const A: u64 = 0x1000_0000;
/// @brief The end of the addresses.
const TOP: u64 = 0x7fff_ffff_f000;
/// @brief `MAP_PRIVATE`, `MAP_ANONYMOUS` and `MAP_FIXED`.
const FIXED: u64 = 0x32;

/// @brief `EPERM` as a result.
const EPERM: i64 = -1;
/// @brief `ESRCH`.
const ESRCH: i64 = -3;
/// @brief `EBADF`.
const EBADF: i64 = -9;
/// @brief `ENOMEM`.
const ENOMEM: i64 = -12;
/// @brief `EFAULT`.
const EFAULT: i64 = -14;
/// @brief `EINVAL`.
const EINVAL: i64 = -22;
/// @brief `ENOTTY`.
const ENOTTY: i64 = -25;
/// @brief `ENOSYS`.
const ENOSYS: i64 = -38;
/// @brief `EOPNOTSUPP`.
const EOPNOTSUPP: i64 = -95;

#[test]
fn the_bases_of_the_segments_are_addresses_of_the_program() {
    for layout in [Layout::FOUR_LEVEL, Layout::FIVE_LEVEL] {
        let mut linux = Linux::start_in(layout, &[], LIMITS).expect("it starts");
        let top = layout.task_size();
        linux.check(&[
            (ARCH_PRCTL, &[0x1002, 0x1234], 0),
            (ARCH_PRCTL, &[0x1001, top - 1], 0),
            (ARCH_PRCTL, &[0x1002, top], EPERM),
            (ARCH_PRCTL, &[0x1001, 1 << 63], EPERM),
            (ARCH_PRCTL, &[0x1002, u64::MAX], EPERM),
            (ARCH_PRCTL, &[0x1003, RESULT], 0),
            (ARCH_PRCTL, &[0x1004, RESULT + 8], 0),
            (ARCH_PRCTL, &[0x1003, 8], EFAULT),
            (ARCH_PRCTL, &[0x1005, RESULT], EINVAL),
        ]);
        assert_eq!(linux.words(RESULT), [0x1234, top - 1]);
        assert_eq!(linux.cpu.segment_base(Segment::Fs), 0x1234);
        assert_eq!(linux.cpu.segment_base(Segment::Gs), top - 1);
    }
}

#[test]
fn a_process_is_always_the_same_one() {
    let mut linux = Linux::new();
    // getpid, gettid, set_tid_address, getppid, and the user and the group
    linux.check(&[
        (39, &[], 4242),
        (186, &[], 4242),
        (218, &[8], 4242),
        (110, &[], 4200),
        (102, &[], 1000),
        (104, &[], 1000),
        (107, &[], 1000),
        (108, &[], 1000),
        // set_robust_list
        (273, &[8, 24], 0),
        (273, &[8, 25], EINVAL),
        // uname
        (63, &[RESULT], 0),
        (63, &[END - 389], EFAULT),
    ]);
    let names = linux.bytes(RESULT, 6 * 65);
    let names: Vec<_> = names
        .chunks(65)
        .map(|name| {
            String::from_utf8_lossy(name)
                .trim_end_matches('\0')
                .to_owned()
        })
        .collect();
    let expected = [
        "Linux",
        "localhost",
        "6.18.0",
        "#1 SMP PREEMPT_DYNAMIC",
        "x86_64",
        "(none)",
    ];
    assert_eq!(names, expected);
}

#[test]
fn the_actions_and_the_mask_of_the_signals_are_kept() {
    let mut linux = Linux::new();
    let all = u64::MAX;
    let action = linux.put(&[1, 0x1400_0404, 2, all]);
    linux.check(&[
        (SIGACTION, &[10, action, RESULT, 8], 0),
        (SIGACTION, &[10, 0, RESULT + 32, 8], 0),
        (SIGACTION, &[9, action, 0, 8], EINVAL),
        (SIGACTION, &[19, action, 0, 8], EINVAL),
        (SIGACTION, &[19, 0, 0, 8], 0),
        (SIGACTION, &[0, 0, 0, 8], EINVAL),
        (SIGACTION, &[65, action, 0, 8], EINVAL),
        (SIGACTION, &[10, action, 0, 9], EINVAL),
        (SIGACTION, &[65, 8, 0, 8], EFAULT),
        (SIGACTION, &[10, 0, 8, 8], EFAULT),
    ]);
    // SIGKILL and SIGSTOP are not in the mask, and one flag does not exist.
    let blocked = all & !(1 << 8) & !(1 << 18);
    assert_eq!(linux.words(RESULT), [0; 4]);
    assert_eq!(linux.words(RESULT + 32), [1, 0x1400_0004, 2, blocked]);

    let set = linux.put(&[0b1100]);
    let everything = linux.put(&[all]);
    linux.check(&[
        (SIGPROCMASK, &[0, set, RESULT, 8], 0),
        (SIGPROCMASK, &[2, everything, RESULT + 8, 8], 0),
        (SIGPROCMASK, &[1, set, RESULT + 16, 8], 0),
        (SIGPROCMASK, &[9, 0, RESULT + 24, 8], 0),
        (SIGPROCMASK, &[3, set, 0, 8], EINVAL),
        (SIGPROCMASK, &[0, set, 0, 4], EINVAL),
        (SIGPROCMASK, &[0, 8, 0, 8], EFAULT),
        (SIGPROCMASK, &[0, 0, 8, 8], EFAULT),
    ]);
    assert_eq!(linux.words(RESULT), [0, 0b1100, blocked, blocked & !0b1100]);
}

#[test]
fn the_limits_are_numbers_that_the_program_can_lower() {
    let mut linux = Linux::new();
    let lower = linux.put(&[10, 20]);
    let higher = linux.put(&[10, 21]);
    let wrong = linux.put(&[2, 1]);
    let many = linux.put(&[1, 1 << 21]);
    linux.check(&[
        (GETRLIMIT, &[3, RESULT], 0),
        (PRLIMIT, &[0, 7, lower, RESULT + 16], 0),
        (PRLIMIT, &[4242, 7, 0, RESULT + 32], 0),
        (PRLIMIT, &[0, 7, higher, 0], EPERM),
        (PRLIMIT, &[0, 7, wrong, 0], EINVAL),
        (PRLIMIT, &[0, 7, many, 0], EPERM),
        (PRLIMIT, &[0, 16, 0, RESULT], EINVAL),
        (PRLIMIT, &[1, 7, 0, RESULT], ESRCH),
        (PRLIMIT, &[1, 7, 8, RESULT], EFAULT),
        (PRLIMIT, &[0, 7, 0, 8], EFAULT),
        (GETRLIMIT, &[16, 8], EINVAL),
        (GETRLIMIT, &[3, 8], EFAULT),
    ]);
    let expected = [8 << 20, u64::MAX, 1024, 524_288, 10, 20];
    assert_eq!(linux.words(RESULT), expected);
}

#[test]
fn every_clock_is_the_counter_of_the_processor() {
    let mut linux = Linux::new();
    assert_eq!(linux.cpu.time_stamp(), START);
    linux.cpu.set_time_stamp(START + 5 * SECOND + 7_001_002);
    let uptime = START / SECOND + 5;
    let date = BOOT_DATE + uptime;
    for (clock, expected) in [
        (0, [date, 7_001_002]),
        (1, [uptime, 7_001_002]),
        // The processor time starts with the program.
        (2, [5, 7_001_002]),
        (3, [5, 7_001_002]),
        (4, [uptime, 7_001_002]),
        // These change every 4 ms.
        (5, [date, 4_000_000]),
        (6, [uptime, 4_000_000]),
        (7, [uptime, 7_001_002]),
        (8, [date, 7_001_002]),
        (9, [uptime, 7_001_002]),
        (11, [date, 7_001_002]),
    ] {
        assert_eq!(linux.call(CLOCK, &[clock, RESULT]), 0);
        assert_eq!(linux.words(RESULT), expected, "{clock}");
    }
    linux.check(&[
        (CLOCK, &[10, 8], EINVAL),
        (CLOCK, &[u64::MAX, RESULT], EINVAL),
        (CLOCK, &[0, 8], EFAULT),
        (GETTIMEOFDAY, &[RESULT, RESULT + 16], 0),
        (GETTIMEOFDAY, &[0, 0], 0),
        (GETTIMEOFDAY, &[8, 0], EFAULT),
        (GETTIMEOFDAY, &[0, 8], EFAULT),
        (TIME, &[0], date.cast_signed()),
        (TIME, &[RESULT + 24], date.cast_signed()),
        (TIME, &[8], EFAULT),
    ]);
    assert_eq!(linux.words(RESULT), [date, 7001, 0, date]);
}

#[test]
fn a_nap_takes_no_time_and_moves_every_clock() {
    let mut linux = Linux::new();
    let nap = linux.put(&[2, 3]);
    let wrong = linux.put(&[0, SECOND]);
    let negative = linux.put(&[u64::MAX, 0]);
    let moment = linux.put(&[START / SECOND + 10, 0]);
    let date = linux.put(&[BOOT_DATE + START / SECOND + 20, 0]);
    let now = |linux: &Linux| linux.cpu.time_stamp() - START;
    linux.check(&[
        (NANOSLEEP, &[nap, 8], 0),
        (NANOSLEEP, &[wrong, 0], EINVAL),
        (NANOSLEEP, &[negative, 0], EINVAL),
        (NANOSLEEP, &[8, 0], EFAULT),
    ]);
    assert_eq!(now(&linux), 2 * SECOND + 3);
    assert_eq!(linux.call(CLOCK_NANOSLEEP, &[1, 0, nap, 0]), 0);
    assert_eq!(now(&linux), 4 * SECOND + 6);
    // Up to a moment, and up to one that has passed.
    for _ in 0..2 {
        assert_eq!(linux.call(CLOCK_NANOSLEEP, &[7, 1, moment, 0]), 0);
        assert_eq!(now(&linux), 10 * SECOND);
    }
    assert_eq!(linux.call(CLOCK_NANOSLEEP, &[0, 1, date, 0]), 0);
    assert_eq!(now(&linux), 20 * SECOND);
    linux.check(&[
        (CLOCK_NANOSLEEP, &[4, 0, nap, 0], EOPNOTSUPP),
        (CLOCK_NANOSLEEP, &[9, 0, nap, 0], EPERM),
        (CLOCK_NANOSLEEP, &[10, 0, nap, 0], EINVAL),
        (CLOCK_NANOSLEEP, &[1, 0, wrong, 0], EINVAL),
        // The program did not use the processor meanwhile.
        (CLOCK, &[2, RESULT], 0),
    ]);
    assert_eq!(linux.words(RESULT), [0, 0]);
    // For ever is as far as the clock gets.
    let forever = linux.put(&[i64::MAX.cast_unsigned(), 0]);
    for _ in 0..2 {
        assert_eq!(linux.call(NANOSLEEP, &[forever, 0]), 0);
        assert_eq!(linux.cpu.time_stamp(), i64::MAX.cast_unsigned());
    }
    assert_eq!(linux.call(CLOCK, &[0, RESULT]), 0);
}

#[test]
fn random_bytes_come_from_the_seed() {
    let mut linux = Linux::new();
    linux.process = linux.process.clone().with_random(Random::new(7));
    linux.check(&[
        (GETRANDOM, &[RESULT, 600, 0], 600),
        (GETRANDOM, &[RESULT, 0, 1], 0),
        (GETRANDOM, &[RESULT, 1, 8], EINVAL),
        (GETRANDOM, &[RESULT, 1, 6], EINVAL),
        (GETRANDOM, &[8, 1, 0], EFAULT),
        (GETRANDOM, &[u64::MAX, 2, 0], EFAULT),
        (GETRANDOM, &[END - 10, 100, 0], 10),
    ]);
    let mut expected = [0; 600];
    let mut random = Random::new(7);
    for block in expected.chunks_mut(256) {
        random.fill(block);
    }
    assert_eq!(linux.bytes(RESULT, 600), expected);
    // The first numbers of the published generator for the seed 0.
    let mut first = [0; 12];
    Random::new(0).fill(&mut first);
    let number = 0xe220_a839_7b1d_cdaf_u64.to_le_bytes();
    assert_eq!(first[..8], number);
    assert_eq!(first[8..], 0x6e78_9e6a_a1b9_65f4_u64.to_le_bytes()[..4]);
}

#[test]
fn no_descriptor_is_a_terminal() {
    let mut linux = Linux::new();
    let path = linux.text(b"/proc/self/exe");
    linux.check(&[
        (OPEN, &[path, 0], 3),
        (IOCTL, &[0, 0x5401, RESULT], ENOTTY),
        (IOCTL, &[1, 0x5413, 8], ENOTTY),
        (IOCTL, &[3, 0x5401, RESULT], ENOTTY),
        (IOCTL, &[4, 0x5401, RESULT], EBADF),
        (IOCTL, &[1, 0x5451, 0], 0),
        (IOCTL, &[1, 0x5450, 0], 0),
        (IOCTL, &[1, 0x5421, RESULT], 0),
        (IOCTL, &[1, 0x5421, 8], EFAULT),
    ]);
}

#[test]
fn fstat_describes_each_kind_of_descriptor() {
    let mut linux = Linux::new();
    let path = linux.text(b"/proc/self/exe");
    linux.check(&[
        (OPEN, &[path, 0], 3),
        // O_PATH
        (OPEN, &[path, 0o1000_0000], 4),
        (MEMFD, &[path, 0], 5),
        (FTRUNCATE, &[5, 5000], 0),
        (SOCKET, &[1, 1, 0], 6),
    ]);
    let size = crate::linux::program().len() as u64;
    let mut inodes = Vec::new();
    for (number, mode, links, size) in [
        (0, 0o010_600, 1, 0),
        (1, 0o010_600, 1, 0),
        (2, 0o010_600, 1, 0),
        (3, 0o100_755, 1, size),
        (4, 0o100_755, 1, size),
        (5, 0o100_777, 0, 5000),
        (6, 0o140_777, 1, 0),
    ] {
        assert_eq!(linux.call(FSTAT, &[number, RESULT]), 0);
        let status: [u64; 18] = linux.words(RESULT);
        assert_eq!(status[2..5], [links, mode | (1000 << 32), 1000]);
        assert_eq!(status[6..8], [size, 4096]);
        assert_eq!(status[8], size.div_ceil(4096) * 8);
        assert_eq!(status[11..13], [BOOT_DATE, 0]);
        inodes.push(status[1]);
    }
    assert_eq!(inodes[3], inodes[4], "they are the same file");
    inodes.sort_unstable();
    inodes.dedup();
    assert_eq!(inodes.len(), 6);
    linux.check(&[
        (FSTAT, &[7, RESULT], EBADF),
        (FSTAT, &[1, END - 143], EFAULT),
    ]);
}

#[test]
fn a_file_has_the_same_status_by_its_path() {
    let files = [(b"/data".to_vec(), vec![0; 5000])];
    let mut linux = Linux::start(&files, LIMITS).expect("it starts");
    let (own, data) = (linux.text(b"/proc/self/exe"), linux.text(b"/data"));
    let nowhere = linux.text(b"/nowhere");
    linux.check(&[
        (OPEN, &[data, 0], 3),
        (FSTAT, &[3, RESULT], 0),
        (STAT, &[data, RESULT + 200], 0),
        (LSTAT, &[data, RESULT + 400], 0),
        (OPEN, &[own, 0], 4),
        (FSTAT, &[4, RESULT + 600], 0),
        (STAT, &[own, RESULT + 800], 0),
        (LSTAT, &[own, RESULT + 1000], 0),
        (STAT, &[nowhere, RESULT], -2),
        (LSTAT, &[nowhere, RESULT], -2),
        (STAT, &[data, 8], EFAULT),
        (LSTAT, &[8, RESULT], EFAULT),
    ]);
    let status = |index: u64| linux.bytes(RESULT + 200 * index, 144);
    assert_eq!(status(0), status(1));
    assert_eq!(status(0), status(2));
    assert_eq!(status(3), status(4));
    let [mode] = linux.words(RESULT + 1000 + 24);
    assert_eq!(mode, 0o120_777 | (1000 << 32));
    assert_eq!(linux.process.files().missing().total(), 2);
}

#[test]
fn several_buffers_are_as_one() {
    let mut linux = Linux::new();
    let text = linux.text(b"one two ");
    let parts = linux.put(&[text, 4, 8, 0, text + 4, 4]);
    let half = linux.put(&[text, 4, 8, 4, text, 4]);
    let edge = linux.put(&[END - 2, 4, text, 4]);
    let bad = linux.put(&[8, 4, text, 4]);
    let negative = linux.put(&[text, 4, text, 1 << 63]);
    let high = linux.put(&[text, 4, TOP, 1]);
    let into = linux.put(&[RESULT, 3, RESULT + 100, 50]);
    linux.check(&[
        (MEMFD, &[text, 0], 3),
        (WRITEV, &[1, parts, 3], 8),
        (WRITEV, &[3, parts, 3], 8),
        (WRITEV, &[3, parts, 0], 0),
        // Only what is before the first problem is written.
        (WRITEV, &[3, half, 3], 4),
        (WRITEV, &[3, edge, 2], 2),
        (WRITEV, &[3, bad, 2], EFAULT),
        (WRITEV, &[3, negative, 2], EINVAL),
        (WRITEV, &[3, high, 2], EFAULT),
        (WRITEV, &[3, parts, 1025], EINVAL),
        (WRITEV, &[3, parts, u64::MAX], EINVAL),
        (WRITEV, &[3, END - 16, 2], EFAULT),
        (WRITEV, &[0, 8, u64::MAX], EBADF),
        (WRITEV, &[4, parts, 3], EBADF),
        (LSEEK, &[3, 0, 1], 14),
        (LSEEK, &[3, 0, 0], 0),
        (READV, &[3, into, 2], 14),
        (READV, &[3, into, 2], 0),
        (READV, &[0, into, 2], 0),
        (READV, &[1, into, 2], EBADF),
    ]);
    assert_eq!(linux.bytes(RESULT, 4), b"one\0");
    assert_eq!(linux.bytes(RESULT + 100, 12), b" two one \0\0\0");
    let output: Vec<_> = linux.process.output().pieces().collect();
    assert_eq!(output.len(), 1);
    assert_eq!(output[0].1, b"one two ");
}

#[test]
fn several_buffers_have_one_limit_of_output() {
    let mut linux = Linux::new();
    let parts = linux.put(&[SCRATCH, 4 * PAGE, SCRATCH, 4 * PAGE]);
    let end = (0..40).find_map(|_| linux.try_call(WRITEV, &[1, parts, 2]).err());
    assert_eq!(end, Some(End::OutputLimit));
    assert_eq!(linux.process.output().len(), 1 << 20);
}

#[test]
fn a_mapping_grows_where_it_is_or_somewhere_else() {
    let mut linux = Linux::new();
    linux.check(&[
        (MMAP, &[A, 3 * PAGE, 3, FIXED, u64::MAX, 0], A.cast_signed()),
        (GETRANDOM, &[A, 2 * PAGE, 0], 8192),
        // The arguments
        (MREMAP, &[A + 1, PAGE, PAGE, 1], EINVAL),
        (MREMAP, &[A, PAGE, 0, 1], EINVAL),
        (MREMAP, &[A, PAGE, PAGE, 8], EINVAL),
        (MREMAP, &[A, PAGE, PAGE, 2, A], EINVAL),
        (MREMAP, &[A, 0, PAGE, 1], EINVAL),
        (MREMAP, &[A - PAGE, PAGE, PAGE, 1], EFAULT),
        (MREMAP, &[A, 4 * PAGE, 5 * PAGE, 1], EFAULT),
        (MREMAP, &[A, PAGE, 1 << 46, 1], ENOMEM),
        // It becomes smaller, stays, and grows.
        (MREMAP, &[A, 3 * PAGE, 2 * PAGE + 1, 0], A.cast_signed()),
        (MREMAP, &[A, 3 * PAGE, 2 * PAGE, 0], A.cast_signed()),
        (MPROTECT, &[A + 2 * PAGE, PAGE, 1], ENOMEM),
        (MREMAP, &[A, 2 * PAGE, 4 * PAGE, 0], A.cast_signed()),
        // Something is in the way of the first two pages.
        (MREMAP, &[A, 2 * PAGE, 3 * PAGE, 0], ENOMEM),
    ]);
    let content = linux.bytes(A, 8192);
    assert_eq!(linux.process.unknown_calls().total(), 0);
    let pages = linux.space.pages_in_use();
    let new = linux.call(MREMAP, &[A, 2 * PAGE, 6 * PAGE, 1]);
    assert_eq!(new, 0x7fff_f7ff_7000 - 6 * PAGE.cast_signed());
    let new = new.cast_unsigned();
    assert_eq!(linux.bytes(new, 8192), content);
    assert_eq!(linux.bytes(new + 2 * PAGE, 16384), [0; 16384]);
    assert_eq!(linux.space.pages_in_use(), pages, "nothing is there twice");
    assert_eq!(linux.access(A), "");
    assert_eq!(linux.access(A + 2 * PAGE), "rw-");
    // MREMAP_FIXED is not here, and that is recorded.
    assert_eq!(linux.call(MREMAP, &[new, PAGE, PAGE, 3, A]), ENOSYS);
    assert_eq!(linux.process.unknown_calls().total(), 1);
}

#[test]
fn what_moves_keeps_its_file_and_its_permissions() {
    let content: Vec<u8> = (0..3 * PAGE).map(|it| (it / 7).to_le_bytes()[0]).collect();
    let files = [(b"/data".to_vec(), content.clone())];
    let mut linux = Linux::start(&files, LIMITS).expect("it starts");
    let path = linux.text(b"/data");
    linux.check(&[
        (OPEN, &[path, 0], 3),
        // A private copy of the last two pages, with a change, read-only.
        (MMAP, &[A, 2 * PAGE, 3, 0x12, 3, PAGE], A.cast_signed()),
        (PREAD, &[3, A + PAGE, 4, 0], 4),
        (MPROTECT, &[A, 2 * PAGE, 1], 0),
    ]);
    let new = linux.call(MREMAP, &[A + PAGE, PAGE, 2 * PAGE, 1]);
    assert_eq!(new.cast_unsigned(), A + PAGE, "there is room after it");
    linux.check(&[(MREMAP, &[A, 2 * PAGE, 3 * PAGE, 0], ENOMEM)]);
    let new = linux
        .call(MREMAP, &[A, 2 * PAGE, 3 * PAGE, 1])
        .cast_unsigned();
    assert_ne!(new, A);
    assert_eq!(linux.access(new), "r--");
    let page = usize::try_from(PAGE).expect("it is small");
    assert_eq!(linux.bytes(new, page), content[page..2 * page]);
    assert_eq!(linux.bytes(new + PAGE, 4), content[..4]);
    assert_eq!(
        linux.bytes(new + PAGE + 4, 100),
        content[2 * page + 4..2 * page + 104]
    );

    // Shared memory is the same memory in the new place.
    linux.check(&[
        (MEMFD, &[path, 0], 4),
        (FTRUNCATE, &[4, 2 * PAGE], 0),
        (MMAP, &[A, PAGE, 3, 0x11, 4, 0], A.cast_signed()),
        (MREMAP, &[A, 0, PAGE, 1], ENOSYS),
    ]);
    let new = linux.call(MREMAP, &[A, PAGE, 2 * PAGE, 1]);
    linux.check(&[
        (PREAD, &[3, new.cast_unsigned() + PAGE, 4, 0], 4),
        (PREAD, &[4, RESULT, 4, PAGE], 4),
    ]);
    assert_eq!(linux.bytes(RESULT, 4), content[..4]);
}

#[test]
fn memory_that_moves_is_aligned_to_huge_pages() {
    const HUGE: u64 = 2 << 20;
    let mut linux = Linux::new();
    let other = A + 2 * PAGE;
    for (start, protection) in [(A, 3), (A + PAGE, 1), (other, 3), (other + PAGE, 1)] {
        let arguments = [start, PAGE, protection, FIXED, u64::MAX, 0];
        assert_eq!(linux.call(MMAP, &arguments), start.cast_signed());
    }
    // From this address there is no whole huge page in the size of one.
    let new = linux.call(MREMAP, &[other, PAGE, HUGE, 1]);
    assert_eq!(new.cast_unsigned(), 0x7fff_f7ff_7000 - HUGE);
    let new = linux.call(MREMAP, &[A, PAGE, HUGE, 1]);
    assert_eq!(new.cast_unsigned() % HUGE, 0);
}

#[test]
fn readlinkat_is_readlink_with_a_directory() {
    let mut linux = Linux::new();
    let path = linux.text(b"/proc/self/exe");
    let relative = linux.text(b"file");
    let empty = linux.text(b"");
    let here = 0xffff_ff9c;
    linux.check(&[
        (READLINKAT, &[here, path, RESULT, 100], 18),
        (READLINKAT, &[99, path, RESULT, 5], 5),
        (READLINKAT, &[here, relative, RESULT, 5], -2),
        (READLINKAT, &[1, relative, RESULT, 5], -20),
        (READLINKAT, &[1, empty, RESULT, 5], -2),
        (READLINKAT, &[99, relative, RESULT, 5], EBADF),
        (READLINKAT, &[here, path, RESULT, 0], EINVAL),
        (READLINKAT, &[here, 8, RESULT, 5], EFAULT),
    ]);
}

/// @brief A `struct sockaddr_in`: 10.0.0.1, port 443.
const INET: [u8; 16] = [2, 0, 1, 187, 10, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0];

#[test]
fn nothing_can_be_reached_and_the_addresses_are_kept() {
    let mut linux = Linux::new();
    let inet = linux.text(&INET);
    let mut bytes = [0; 28];
    bytes[..4].copy_from_slice(&[10, 0, 0, 53]);
    bytes[8..12].copy_from_slice(&[0x20, 1, 0xd, 0xb8]);
    bytes[23] = 1;
    let inet6 = linux.text(&bytes);
    let local = linux.text(b"\x01\0/run/socket\0rest");
    let unnamed = linux.text(b"\x01\0\0name");
    let nothing = linux.text(&[0; 16]);
    linux.check(&[
        (SOCKET, &[2, 1, 0], 3),
        (SOCKET, &[10, 0x8_0802, 17], 4),
        (SOCKET, &[1, 1, 0], 5),
        (CONNECT, &[3, inet, 16], -101),
        (CONNECT, &[4, inet6, 28], -101),
        (CONNECT, &[5, local, 14], -2),
        (CONNECT, &[5, unnamed, 7], -111),
        (SENDTO, &[4, inet, 9, 0, inet6, 28], -101),
        (CONNECT, &[3, nothing, 16], 0),
        // With another family, or cut.
        (CONNECT, &[3, inet6, 28], -97),
        (CONNECT, &[3, inet, 15], EINVAL),
        (CONNECT, &[5, inet, 16], EINVAL),
        // These have no address that could be kept.
        (CONNECT, &[3, inet, 1], EINVAL),
        (CONNECT, &[3, inet, 129], EINVAL),
        (CONNECT, &[3, 8, 16], EFAULT),
        (CONNECT, &[1, inet, 16], -88),
        (CONNECT, &[9, inet, 16], EBADF),
    ]);
    let network = linux.process.network();
    let asked: Vec<_> = network
        .first()
        .iter()
        .map(|(_, request)| request.clone())
        .collect();
    let socket = |family, kind, protocol| NetworkRequest::Socket {
        family,
        kind,
        protocol,
    };
    let v4 = SocketAddress::Inet {
        address: Ipv4Addr::new(10, 0, 0, 1),
        port: 443,
    };
    let v6 = SocketAddress::Inet6 {
        address: Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1),
        port: 53,
    };
    let path = |path: &[u8]| SocketAddress::Unix {
        path: path.to_vec(),
    };
    let other = |family, bytes: &[u8]| SocketAddress::Other {
        family,
        bytes: bytes.to_vec(),
    };
    let connect = |to: &SocketAddress| NetworkRequest::Connect { to: to.clone() };
    let expected = [
        socket(2, 1, 0),
        socket(10, 2, 17),
        socket(1, 1, 0),
        connect(&v4),
        connect(&v6),
        connect(&path(b"/run/socket")),
        connect(&path(b"\0name")),
        NetworkRequest::Send {
            to: v6.clone(),
            size: 9,
        },
        connect(&other(0, &[0; 14])),
        connect(&v6),
        connect(&other(2, &INET[2..15])),
        connect(&v4),
    ];
    assert_eq!(asked, expected);
    assert_eq!(network.total(), 12);
    assert_eq!(network.first()[3].0.number, 42);
}

#[test]
fn a_closed_port_of_the_same_machine_refuses_the_connection() {
    let mut linux = Linux::new();
    let mut own = INET;
    own[4..8].copy_from_slice(&[127, 1, 2, 3]);
    let own = linux.text(&own);
    let mut any = INET;
    any[4..8].fill(0);
    let any = linux.text(&any);
    linux.check(&[
        (SOCKET, &[2, 1, 0], 3),
        (SOCKET, &[2, 2, 0], 4),
        (SOCKET, &[10, 1, 0], 5),
        (CONNECT, &[3, own, 16], -111),
        (CONNECT, &[3, any, 16], -111),
        // Nobody answers a datagram, and this kernel does not send it.
        (CONNECT, &[4, own, 16], -101),
        (CONNECT, &[5, own, 28], -97),
    ]);
}

#[test]
fn a_program_can_ask_its_parent_to_trace_it_once() {
    let mut linux = Linux::new();
    let path = linux.text(b"/proc/self/status");
    let tracer = |linux: &mut Linux, number: u64| {
        assert_eq!(linux.call(OPEN, &[path, 0]), number.cast_signed());
        let size = linux.call(READ, &[number, SCRATCH + 8 * PAGE, PAGE]);
        let text = linux.bytes(SCRATCH + 8 * PAGE, usize::try_from(size).expect("a size"));
        let text = String::from_utf8(text).expect("it is text");
        let line = text.lines().find(|line| line.starts_with("TracerPid:"));
        line.expect("it is there").to_owned()
    };
    assert_eq!(tracer(&mut linux, 3), "TracerPid:\t0");
    linux.check(&[(PTRACE, &[0], 0), (PTRACE, &[0], -1)]);
    assert_eq!(tracer(&mut linux, 4), "TracerPid:\t4200");
    // PTRACE_ATTACH
    assert_eq!(linux.process.unknown_calls().total(), 0);
    linux.check(&[(PTRACE, &[16, 1], -38)]);
    assert_eq!(linux.process.unknown_calls().total(), 1);
}

#[test]
fn a_socket_is_a_descriptor_that_does_nothing() {
    let mut linux = Linux::new();
    let inet = linux.text(&INET);
    linux.check(&[
        (SOCKET, &[2, 1, 6], 3),
        (SOCKET, &[2, 2, 0], 4),
        (SOCKET, &[1, 2, 0], 5),
        (WRITE, &[3, inet, 4], -32),
        (WRITE, &[4, inet, 4], -89),
        (WRITE, &[5, inet, 4], -107),
        (WRITE, &[4, TOP, 4], EFAULT),
        (READ, &[3, inet, 4], -107),
        (READ, &[4, inet, 4], -11),
        (READ, &[3, inet, 0], 0),
        (PREAD, &[3, inet, 4, 0], -29),
        (LSEEK, &[3, 0, 0], -29),
        (FTRUNCATE, &[3, 0], EINVAL),
        (MMAP, &[0, PAGE, 1, 2, 4, 0], -19),
        (SENDTO, &[3, inet, 4, 0, inet, 16], -32),
        (SENDTO, &[4, inet, 4, 0, 0, 0], -89),
        (SENDTO, &[4, TOP, 4, 0, 0, 0], EFAULT),
        (CLOSE, &[3], 0),
        (CLOSE, &[3], EBADF),
        // What there is not.
        (SOCKET, &[2, 3, 1], EPERM),
        (SOCKET, &[2, 2, 1], -13),
        (SOCKET, &[2, 3, 0], -93),
        (SOCKET, &[2, 1, 17], -93),
        (SOCKET, &[1, 1, 6], -93),
        (SOCKET, &[2, 5, 0], -94),
        (SOCKET, &[1, 4, 0], -94),
        (SOCKET, &[16, 3, 0], -97),
        (SOCKET, &[2, 0x11, 0], EINVAL),
    ]);
}

#[test]
fn the_requests_that_are_kept_have_a_limit() {
    let mut linux = Linux::new();
    for _ in 0..NetworkRequests::KEPT + 5 {
        assert_eq!(linux.call(SOCKET, &[99, 1, 0]), -97);
    }
    let network = linux.process.network();
    assert_eq!(network.first().len(), NetworkRequests::KEPT);
    assert_eq!(network.total(), NetworkRequests::KEPT as u64 + 5);
}

#[test]
fn a_mapping_cannot_grow_past_the_end_of_the_addresses() {
    let mut linux = Linux::new();
    // It is read-only, so the size alone does not refuse it.
    linux.check(&[(MMAP, &[A, PAGE, 1, FIXED, u64::MAX, 0], A.cast_signed())]);
    for size in [1 << 47, 1 << 63, PAGE.wrapping_neg()] {
        linux.check(&[
            (MREMAP, &[A, PAGE, size, 0], ENOMEM),
            (MREMAP, &[A, PAGE, size, 1], ENOMEM),
        ]);
    }
    // Rounded up to whole pages, this size is zero.
    linux.check(&[(MREMAP, &[A, PAGE, u64::MAX, 1], EINVAL)]);
    assert_eq!(linux.access(A), "r--");
    assert_eq!(linux.access(A + PAGE), "");
}

#[test]
fn a_mapping_that_grows_has_the_limits_of_the_emulator() {
    let limits = Limits {
        mapping_size: 1 << 23,
        ..LIMITS
    };
    let mut linux = Linux::start(&[], limits).expect("it starts");
    linux.check(&[(MMAP, &[A, PAGE, 3, FIXED, u64::MAX, 0], A.cast_signed())]);
    let end = linux.try_call(MREMAP, &[A, PAGE, 1 << 30, 0]);
    assert_eq!(end, Err(End::Memory(Limit::MappingSize)));
    // With something after it, it would have to go somewhere else.
    let next = A + PAGE;
    linux.check(&[(
        MMAP,
        &[next, PAGE, 1, FIXED, u64::MAX, 0],
        next.cast_signed(),
    )]);
    let end = linux.try_call(MREMAP, &[A, PAGE, 1 << 30, 1]);
    assert_eq!(end, Err(End::Memory(Limit::MappingSize)));
    assert_eq!(linux.access(A), "rw-");
}

#[test]
fn a_mapping_that_moves_next_to_another_can_be_one_too_many() {
    // The new place is next to memory that can be written, so while its content
    // is copied both are one mapping. They are two when it gets its own
    // permissions back, and what is left of the old one stays.
    let move_with = |mappings: usize| {
        let limits = Limits { mappings, ..LIMITS };
        let mut linux = Linux::start(&[], limits).expect("it starts");
        let new = [0, PAGE, 3, 0x22, u64::MAX, 0];
        let old = [A, 2 * PAGE, 1, FIXED, u64::MAX, 0];
        linux.try_call(MMAP, &new).ok()?;
        linux.try_call(MMAP, &old).ok()?;
        let count = linux.space.mappings().count();
        let moved = linux.try_call(MREMAP, &[A, PAGE, 3 * PAGE, 1]);
        Some((count, moved.map(i64::cast_unsigned), linux))
    };
    let first = Linux::new().space.mappings().count();
    let (count, moved, linux) = (first..).find_map(move_with).expect("one is enough");
    assert_eq!(moved, Err(End::Memory(Limit::Mappings)));
    drop(linux);
    let (_, moved, linux) = move_with(count + 1).expect("there is room");
    let moved = moved.expect("there is room");
    assert_eq!(linux.access(moved), "r--");
    assert_eq!(linux.access(moved + 3 * PAGE), "rw-");
    assert_eq!(
        (linux.access(A), linux.access(A + PAGE)),
        (String::new(), "r--".to_owned())
    );
}
