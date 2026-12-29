/*
 * @file file_calls.rs
 * @brief Tests of the system calls about files.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Tests of the system calls about files.
//!
//! The results of the tables are those of Linux: `samples/src/calls.asm` makes
//! the same calls, except for those whose result depends on the machine, and
//! `samples/run.sh` compares them with the running kernel.

use tailjump_core::mem::{Limit, Limits};
use tailjump_linux::exec::ExecError;
use tailjump_linux::files::MissingFiles;
use tailjump_linux::process::Stream;
use tailjump_linux::syscalls::End;

use crate::linux::{
    CLOSE, FTRUNCATE, LIMITS, LSEEK, Linux, MEMFD, MMAP, OPEN, OPENAT, PAGE, PATH, PREAD, READ,
    READLINK, SCRATCH, WRITE, program,
};

/// @brief `AT_FDCWD`.
const HERE: u64 = (-100_i64).cast_unsigned();
/// @brief A buffer.
const BUFFER: u64 = SCRATCH + 8 * PAGE;
/// @brief The largest offset of a file.
const LARGEST: u64 = 0x7fff_ffff_ffff_ffff;

/// @brief `ENOENT` as a result.
const ENOENT: i64 = -2;
/// @brief `EBADF`.
const EBADF: i64 = -9;
/// @brief `EACCES`.
const EACCES: i64 = -13;
/// @brief `EFAULT`.
const EFAULT: i64 = -14;
/// @brief `EEXIST`.
const EEXIST: i64 = -17;
/// @brief `ENOTDIR`.
const ENOTDIR: i64 = -20;
/// @brief `EINVAL`.
const EINVAL: i64 = -22;
/// @brief `EMFILE`.
const EMFILE: i64 = -24;
/// @brief `ETXTBSY`.
const ETXTBSY: i64 = -26;
/// @brief `EFBIG`.
const EFBIG: i64 = -27;
/// @brief `ESPIPE`.
const ESPIPE: i64 = -29;
/// @brief `ENAMETOOLONG`.
const ENAMETOOLONG: i64 = -36;
/// @brief `ELOOP`.
const ELOOP: i64 = -40;

/// @brief A program with two files.
///
/// @return The program.
fn with_files() -> Linux {
    let files = [
        (b"/etc/../etc//hostname".to_vec(), b"host\n".to_vec()),
        (b"data/notes".to_vec(), vec![b'n'; 5000]),
    ];
    Linux::start(&files, LIMITS).expect("it starts")
}

/// @brief Opens a path to read it.
///
/// @param linux The program.
///
/// @param path The path.
///
/// @return The result.
fn open(linux: &mut Linux, path: &[u8]) -> i64 {
    let address = linux.text(path);
    linux.call(OPEN, &[address, 0])
}

#[test]
fn a_program_finds_itself_and_what_the_analyst_gave() {
    let mut linux = with_files();
    for (path, content) in [
        (&b"/proc/self/exe"[..], &program()[..]),
        (b"/proc/thread-self/exe", &program()),
        (PATH, &program()),
        (b"program", &program()),
        (b"//proc/./self/../self/exe", &program()),
        (b"/etc/hostname", b"host\n"),
        (b"../../etc/hostname", b"host\n"),
        (b"/home/user/data/notes", &[b'n'; 5000]),
        (b"./data/../data/notes", &[b'n'; 5000]),
    ] {
        let number = open(&mut linux, path);
        assert_eq!(number, 3, "{}", path.escape_ascii());
        let read = linux.call(PREAD, &[3, BUFFER, 8 * PAGE, 0]);
        assert_eq!(read, i64::try_from(content.len()).expect("small"));
        assert_eq!(linux.bytes(BUFFER, content.len()), content);
        assert_eq!(linux.call(CLOSE, &[3]), 0);
    }
    assert_eq!(linux.process.files().missing().total(), 0);
}

#[test]
fn the_status_of_the_process_is_made_when_it_is_opened() {
    let mut linux = Linux::new();
    let pages = linux.space.pages_in_use();
    for (number, path) in [
        (3, &b"/proc/self/status"[..]),
        (4, b"/proc/4242/status"),
        (5, b"/proc/self/../self/status"),
    ] {
        assert_eq!(open(&mut linux, path), number);
    }
    let end = linux.call(READ, &[3, BUFFER, PAGE]);
    let text = linux.bytes(BUFFER, usize::try_from(end).expect("a size"));
    let text = String::from_utf8(text).expect("it is text");
    assert!(text.starts_with("Name:\tprogram\nUmask:\t0022\nState:\tR (running)\n"));
    assert!(text.contains("\nPid:\t4242\nPPid:\t4200\nTracerPid:\t0\nUid:\t1000\t"));
    let path = linux.text(b"/proc/self/status");
    let directory = linux.text(b"/proc/self/status/");
    linux.check(&[
        (READ, &[3, BUFFER, PAGE], 0),
        (WRITE, &[3, BUFFER, 1], EBADF),
        // To write, as a directory, and to create it.
        (OPEN, &[path, 1], -13),
        (OPEN, &[path, 0o20_0000], -20),
        (OPEN, &[path, 0o300], -17),
        (OPEN, &[directory, 0], ENOENT),
        (READLINK, &[path, BUFFER, 10], EINVAL),
        (4, &[path, BUFFER], 0),
        (6, &[path, BUFFER + 200], 0),
        (5, &[3, BUFFER + 400], 0),
    ]);
    // A regular file that says that it is empty.
    let status = linux.words::<18>(BUFFER);
    assert_eq!((status[3] & 0xffff_ffff, status[6]), (0o100_444, 0));
    assert_eq!(linux.words::<18>(BUFFER + 200), status);
    assert_eq!(linux.words::<18>(BUFFER + 400), status);
    for number in 3..=5 {
        linux.check(&[(CLOSE, &[number], 0)]);
    }
    assert!(linux.space.pages_in_use() <= pages + 2);
}

#[test]
fn the_auxiliary_vector_is_the_one_of_the_kernel() {
    let mut linux = Linux::new();
    // The number of arguments, one of them, and the two ends.
    let vector = linux.cpu.gpr(tailjump_core::inst::Gpr::Rsp) + 4 * 8;
    let original = linux.bytes(vector, 368);
    assert_eq!(&original[352..], [0; 16]);
    // What the program writes over it changes nothing.
    linux.space.write(vector, &[1; 32]).expect("the stack");
    for (number, path) in [(3, &b"/proc/self/auxv"[..]), (4, b"/proc/4242/auxv")] {
        assert_eq!(open(&mut linux, path), number);
        let number = number.cast_unsigned();
        assert_eq!(linux.call(READ, &[number, BUFFER, PAGE]), 368);
        assert_eq!(linux.bytes(BUFFER, 368), original);
    }
}

#[test]
fn a_status_that_was_given_goes_first() {
    let files = [(b"/proc/self/status".to_vec(), b"given".to_vec())];
    let mut linux = Linux::start(&files, LIMITS).expect("it starts");
    assert_eq!(open(&mut linux, b"/proc/self/status"), 3);
    assert_eq!(linux.call(READ, &[3, BUFFER, PAGE]), 5);
    assert_eq!(linux.bytes(BUFFER, 5), b"given");
}

#[test]
fn nothing_else_exists_and_it_is_recorded() {
    let mut linux = with_files();
    let paths: [&[u8]; 8] = [
        b"/etc/passwd",
        b"../../../../../../etc/passwd",
        b"/proc/self/exe/../../../etc/passwd",
        b"/",
        b"..",
        b"/etc",
        b"/proc/self/maps",
        b"\x1b[2J\xff\n",
    ];
    for path in paths {
        assert_eq!(open(&mut linux, path), ENOENT, "{}", path.escape_ascii());
    }
    let missing = linux.process.files().missing();
    assert_eq!(missing.first(), paths);
    assert_eq!(missing.total(), 8);
    // A file is not a directory, whatever is asked for in it.
    for path in [
        &b"/proc/self/exe/"[..],
        b"/proc/self/exe/.",
        b"/etc/hostname/x/y",
    ] {
        assert_eq!(open(&mut linux, path), ENOTDIR, "{}", path.escape_ascii());
    }
    assert_eq!(linux.process.files().missing().total(), 8);
    let path = linux.text(b"/nowhere");
    for _ in 0..300 {
        assert_eq!(linux.call(READLINK, &[path, BUFFER, 1]), ENOENT);
    }
    let missing = linux.process.files().missing();
    assert_eq!(missing.first().len(), MissingFiles::KEPT);
    assert_eq!(missing.total(), 308);
}

#[test]
fn a_stand_in_is_only_where_a_dynamic_linker_would_be() {
    let given = (
        b"/lib/ld-musl-x86_64.so.1".to_vec(),
        b"the real one".to_vec(),
    );
    let mut linux = Linux::start(&[given], LIMITS).expect("it starts");
    let object = linux.space.create_object(b"nobody").expect("there is room");
    let files = linux.process.files().clone().with_stand_in(object);
    linux.process = linux.process.clone().with_files(files);
    for (path, content) in [
        // A file that was given goes before it, and only with its own path.
        (&b"/lib/ld-musl-x86_64.so.1"[..], &b"the real one"[..]),
        (b"/lib64/ld-linux-x86-64.so.2", b"nobody"),
        (b"/lib/ld64-uClibc.so.1", b"nobody"),
        (b"/system/bin/linker64", b"nobody"),
        (b"../ld-linux.so.2", b"nobody"),
    ] {
        let number = open(&mut linux, path);
        assert_eq!(number, 3, "{}", path.escape_ascii());
        let read = linux.call(PREAD, &[3, BUFFER, PAGE, 0]);
        assert_eq!(read, i64::try_from(content.len()).expect("small"));
        assert_eq!(linux.bytes(BUFFER, content.len()), content);
        assert_eq!(linux.call(CLOSE, &[3]), 0);
    }
    assert_eq!(linux.process.files().missing().total(), 0);
    // It cannot be written, as the files of the analyst.
    let path = linux.text(b"/lib64/ld-linux-x86-64.so.2");
    assert_eq!(linux.call(OPEN, &[path, 1]), EACCES);
    let others: [&[u8]; 5] = [
        b"/lib/libc.so.6",
        b"/bin/ld",
        b"/lib/old-ld-linux.so.2",
        b"/system/bin/linker",
        b"/ld-linux.so.2/..",
    ];
    for path in others {
        assert!(open(&mut linux, path) < 0, "{}", path.escape_ascii());
    }

    let files = linux.process.files();
    assert_eq!(files.is_stand_in(object), Some(true));
    let other = linux.space.create_object(b"nobody").expect("there is room");
    assert_eq!(files.is_stand_in(other), None);
}

#[test]
fn a_path_has_the_limits_of_linux() {
    let mut linux = Linux::new();
    assert_eq!(open(&mut linux, b""), ENOENT);
    assert_eq!(linux.process.files().missing().total(), 0);
    let name = [b'n'; 256];
    assert_eq!(open(&mut linux, &name), ENAMETOOLONG);
    assert_eq!(open(&mut linux, &name[1..]), ENOENT);
    let long = b"./".repeat(2048);
    assert_eq!(open(&mut linux, &long), ENAMETOOLONG);
    assert_eq!(open(&mut linux, &[&long[2..], b"x"].concat()), ENOENT);
    // It is not mapped, or not to its end.
    assert_eq!(linux.call(OPEN, &[8, 0]), EFAULT);
    let end = SCRATCH + 16 * PAGE;
    linux.space.write(end - 4, b"/abc").expect("it is writable");
    assert_eq!(linux.call(OPEN, &[end - 4, 0]), EFAULT);
}

#[test]
fn nothing_can_be_opened_to_write() {
    let mut linux = with_files();
    let own = linux.text(b"/proc/self/exe");
    let given = linux.text(b"/etc/hostname");
    let new = linux.text(b"/tmp/new");
    linux.check(&[
        (OPEN, &[own, 0o1], ETXTBSY),
        (OPEN, &[own, 0o2], ETXTBSY),
        (OPEN, &[own, 0o1000], ETXTBSY),
        (OPEN, &[given, 0o1], EACCES),
        (OPEN, &[given, 0o1000], EACCES),
        (OPEN, &[own, 0o300], EEXIST),
        (OPEN, &[own, 0o20_0000], ENOTDIR),
        (OPEN, &[own, 0o40_0000], ELOOP),
        (OPEN, &[given, 0o1020_0000], ENOTDIR),
        (OPEN, &[new, 0o101], ENOENT),
        (OPEN, &[given, 0o40_0000], 3),
        // O_CREAT alone opens what exists, and O_PATH looks at little else.
        (OPEN, &[own, 0o100], 4),
        (OPEN, &[own, 0o1000_0002], 5),
        (READ, &[5, BUFFER, 4], EBADF),
        (MMAP, &[0, PAGE, 1, 2, 5], EBADF),
        (CLOSE, &[5], 0),
        (CLOSE, &[5], EBADF),
    ]);
}

#[test]
fn openat_looks_at_its_descriptor_for_relative_paths() {
    let mut linux = with_files();
    let own = linux.text(b"/proc/self/exe");
    let name = linux.text(b"program");
    linux.check(&[
        (OPENAT, &[HERE, name, 0], 3),
        // The kernel looks at the lower half.
        (OPENAT, &[0xffff_ff9c, name, 0], 4),
        (OPENAT, &[3, name, 0], ENOTDIR),
        (OPENAT, &[99, name, 0], EBADF),
        (OPENAT, &[99, own, 0], 5),
        (OPENAT, &[99, 8, 0], EFAULT),
    ]);
}

#[test]
fn a_file_is_read_from_its_position() {
    let mut linux = with_files();
    assert_eq!(open(&mut linux, b"/etc/hostname"), 3);
    linux.check(&[
        (READ, &[3, BUFFER, 2], 2),
        (LSEEK, &[3, 0, 1], 2),
        (READ, &[3, BUFFER, 100], 3),
        (READ, &[3, BUFFER, 100], 0),
        // At the end nothing is written, so the address does not matter.
        (READ, &[3, 8, 100], 0),
        (READ, &[3, u64::MAX, 100], EFAULT),
        (LSEEK, &[3, (-6_i64).cast_unsigned(), 1], EINVAL),
        (LSEEK, &[3, (-4_i64).cast_unsigned(), 2], 1),
        (LSEEK, &[3, 0, 9], EINVAL),
        (LSEEK, &[3, LARGEST, 0], LARGEST.cast_signed()),
        (LSEEK, &[3, 1, 1], EINVAL),
        (READ, &[3, BUFFER, 4], 0),
        (LSEEK, &[3, 1, 0], 1),
        // This does not move it.
        (PREAD, &[3, BUFFER, 2, 3], 2),
        (PREAD, &[3, BUFFER, 4, u64::MAX], EINVAL),
        (PREAD, &[3, 8, 4, 0], EFAULT),
        (LSEEK, &[3, 0, 1], 1),
        (WRITE, &[3, BUFFER, 1], EBADF),
        (FTRUNCATE, &[3, 0], EINVAL),
        // The standard descriptors.
        (READ, &[0, BUFFER, 10], 0),
        (READ, &[0, u64::MAX, 10], EFAULT),
        (READ, &[1, BUFFER, 10], EBADF),
        (WRITE, &[0, BUFFER, 1], EBADF),
        (LSEEK, &[1, 0, 1], ESPIPE),
        (PREAD, &[0, BUFFER, 1, 0], ESPIPE),
        (PREAD, &[2, BUFFER, 1, 0], ESPIPE),
        (FTRUNCATE, &[1, 0], EINVAL),
    ]);
    assert_eq!(linux.bytes(BUFFER, 2), b"t\n");
    // Only the start of the buffer can be written.
    let end = SCRATCH + 16 * PAGE;
    assert_eq!(linux.call(PREAD, &[3, end - 3, 5, 0]), 3);
    assert_eq!(linux.bytes(end - 3, 3), b"hos");
}

#[test]
fn a_memfd_is_a_file_that_can_be_written() {
    let mut linux = Linux::new();
    let name = linux.text(b"name");
    let long = linux.text(&[b'n'; 250]);
    let own = linux.text(b"/proc/self/exe");
    linux.check(&[
        (MEMFD, &[8, 0], EFAULT),
        (MEMFD, &[name, 0x20], EINVAL),
        (MEMFD, &[name, 0x18], EINVAL),
        (MEMFD, &[long, 0], EINVAL),
        (MEMFD, &[long + 1, 1 << 32 | 0xb], 3),
        (WRITE, &[3, own, 14], 14),
        (LSEEK, &[3, 6, 0], 6),
        (READ, &[3, BUFFER, 100], 8),
        (WRITE, &[3, 8, 1], EFAULT),
        (FTRUNCATE, &[3, u64::MAX], EINVAL),
        (FTRUNCATE, &[99, 0], EBADF),
        (FTRUNCATE, &[3, 5], 0),
        (LSEEK, &[3, 0, 2], 5),
        (FTRUNCATE, &[3, 5000], 0),
        (PREAD, &[3, BUFFER, 8, 0], 8),
        // It can be written after its end.
        (LSEEK, &[3, 9000, 0], 9000),
        (WRITE, &[3, own, 1], 1),
        (LSEEK, &[3, 0, 2], 9001),
        (LSEEK, &[3, LARGEST, 0], LARGEST.cast_signed()),
        (WRITE, &[3, own, 1], EFBIG),
        (WRITE, &[3, own, 0], 0),
    ]);
    assert_eq!(linux.bytes(BUFFER, 8), b"/proc\0\0\0");
    assert!(linux.process.output().is_empty());
}

#[test]
fn readlink_gives_the_path_that_the_program_sees() {
    let mut linux = with_files();
    let own = linux.text(b"/proc/self/exe");
    let given = linux.text(b"/etc/hostname");
    let empty = linux.text(b"");
    let all = i64::try_from(PATH.len()).expect("short");
    linux.check(&[
        (READLINK, &[own, BUFFER, 0], EINVAL),
        (READLINK, &[own, BUFFER, u64::MAX], EINVAL),
        (READLINK, &[own, BUFFER, 1 << 31], EINVAL),
        (READLINK, &[own, BUFFER, 4095], all),
        (READLINK, &[own, BUFFER + 100, 1 << 32 | 5], 5),
        (READLINK, &[own, 8, 1], EFAULT),
        (READLINK, &[8, BUFFER, 1], EFAULT),
        (READLINK, &[given, BUFFER, 1], EINVAL),
        (READLINK, &[empty, BUFFER, 1], ENOENT),
    ]);
    // Without a NUL, so the byte after it does not change.
    assert_eq!(linux.bytes(BUFFER, 19), b"/home/user/program\0");
    assert_eq!(linux.bytes(BUFFER + 100, 6), b"/home\0");
}

#[test]
fn a_closed_descriptor_is_the_next_one() {
    let mut linux = Linux::new();
    let name = linux.text(b"one");
    linux.check(&[
        (CLOSE, &[u64::MAX], EBADF),
        (CLOSE, &[1 << 32 | 1], 0),
        (WRITE, &[1, name, 3], EBADF),
        (MEMFD, &[name, 0], 1),
        // What was the output is a file now.
        (WRITE, &[1, name, 3], 3),
        (WRITE, &[2, name, 3], 3),
        (MEMFD, &[name, 0], 3),
    ]);
    let output: Vec<_> = linux.process.output().pieces().collect();
    assert_eq!(output, [(Stream::Stderr, &b"one"[..])]);
}

#[test]
fn a_process_has_1024_descriptors() {
    let mut linux = Linux::new();
    let name = linux.text(b"/proc/self/exe");
    for number in 3..1024 {
        let call = if number % 2 == 0 { OPEN } else { MEMFD };
        assert_eq!(linux.call(call, &[name, 0]), number);
    }
    assert_eq!(linux.call(OPEN, &[name, 0]), EMFILE);
    // That goes before the file, and nothing is created.
    let missing = linux.text(b"/nowhere");
    assert_eq!(linux.call(OPEN, &[missing, 0]), EMFILE);
    for _ in 0..LIMITS.objects {
        assert_eq!(linux.call(MEMFD, &[name, 0]), EMFILE);
    }
    assert_eq!(linux.call(CLOSE, &[500]), 0);
    assert_eq!(linux.call(MEMFD, &[name, 0]), 500);
}

#[test]
fn a_memfd_that_is_closed_gives_its_memory_back() {
    let few = Limits {
        pages: 40,
        objects: 3,
        ..LIMITS
    };
    let mut linux = Linux::start(&[], few).expect("it starts");
    let name = linux.text(b"name");
    let before = linux.space.pages_in_use();
    for _ in 0..50 {
        assert_eq!(linux.call(MEMFD, &[name, 0]), 3);
        assert_eq!(linux.call(WRITE, &[3, SCRATCH, 8 * PAGE]), 8 * 4096);
        assert!(linux.space.pages_in_use() > before);
        assert_eq!(linux.call(CLOSE, &[3]), 0);
        assert_eq!(linux.space.pages_in_use(), before);
    }
    // And one that is not closed reaches the limit of the emulator.
    assert_eq!(linux.call(MEMFD, &[name, 0]), 3);
    let end = (0..100).find_map(|_| linux.try_call(WRITE, &[3, SCRATCH, 8 * PAGE]).err());
    assert_eq!(end, Some(End::Memory(Limit::Pages)));
    assert_eq!(linux.call(MEMFD, &[name, 0]), 4);
    let end = linux.try_call(MEMFD, &[name, 0]);
    assert_eq!(end, Err(End::Memory(Limit::Objects)));
}

#[test]
fn a_file_that_cannot_be_given_is_an_error() {
    let long = vec![b'a'; 256];
    let good = (b"/a".to_vec(), Vec::new());
    for path in [&b""[..], &long] {
        let files = [good.clone(), (path.to_vec(), Vec::new())];
        let error = Linux::start(&files, LIMITS).err();
        assert_eq!(error, Some(ExecError::Path(1)));
    }
    let large = [(b"/a".to_vec(), vec![1; 1 << 20])];
    let few = Limits {
        pages: 50,
        ..LIMITS
    };
    let error = Linux::start(&large, few).err();
    assert_eq!(error, Some(ExecError::Limit(Limit::Pages)));
    let few = Limits {
        objects: 1,
        ..LIMITS
    };
    let error = Linux::start(&large, few).err().expect("one is the program");
    assert_eq!(error, ExecError::Limit(Limit::Objects));
    assert_ne!(error.to_string(), "");
    assert!(ExecError::Path(1).to_string().contains("the file 1"));
}
