/*
 * @file description.rs
 * @brief Tests of what is said about a system call, and of the calls that end in another program.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief Tests of what is said about a system call, and of the calls that end in another program.

use tailjump_core::mem::{AddressSpace, Limits};
use tailjump_linux::binfmt::{Launch, Layout};
use tailjump_linux::description::{Meaning, SocketAddress, describe, error_name, execution};
use tailjump_linux::process::Call;
use tailjump_linux::raw::{Raw, RawError, exec_raw};
use tailjump_linux::syscalls::End;

use crate::linux::{LIMITS, Linux, MEMFD, MMAP, OPEN, OPENAT, PAGE, SCRATCH, WRITE};
use crate::random::Random;

/// @brief `connect`.
const CONNECT: u64 = 42;
/// @brief `sendto`.
const SENDTO: u64 = 44;
/// @brief `writev`.
const WRITEV: u64 = 20;
/// @brief `nanosleep`.
const NANOSLEEP: u64 = 35;
/// @brief `clock_nanosleep`.
const CLOCK_NANOSLEEP: u64 = 230;
/// @brief `execve`.
const EXECVE: u64 = 59;
/// @brief `execveat`.
const EXECVEAT: u64 = 322;
/// @brief The last bytes of the memory of the tests.
const END: u64 = SCRATCH + 16 * PAGE;

/// @brief Describes a call.
///
/// @param linux The program that makes it.
///
/// @param number Its number.
///
/// @param arguments Its arguments. The rest are zero.
///
/// @return The meaning of each argument.
fn meanings(linux: &Linux, number: u64, arguments: &[u64]) -> Vec<Meaning> {
    let mut registers = [0; 6];
    registers[..arguments.len()].copy_from_slice(arguments);
    let call = Call {
        number: u32::try_from(number).expect("small"),
        arguments: registers,
        next: 0,
    };
    let arguments = describe(&call, &linux.space);
    arguments.into_iter().map(|it| it.meaning).collect()
}

/// @brief The flags of an argument.
///
/// @param linux The program.
///
/// @param number The number of the call.
///
/// @param index The argument.
///
/// @param value Its value.
///
/// @return The text.
fn flags(linux: &Linux, number: u64, index: usize, value: u64) -> String {
    let mut arguments = [0; 6];
    arguments[index] = value;
    match meanings(linux, number, &arguments).swap_remove(index) {
        Meaning::Flags(text) => text,
        other => panic!("{other:?}"),
    }
}

/// @brief Writes a list of pointers.
///
/// @param linux The program.
///
/// @param address Where.
///
/// @param pointers The pointers. A null one goes after them.
fn list(linux: &mut Linux, address: u64, pointers: &[u64]) {
    let bytes: Vec<u8> = pointers
        .iter()
        .chain(&[0])
        .flat_map(|pointer| pointer.to_le_bytes())
        .collect();
    linux.space.write(address, &bytes).expect("there is room");
}

#[test]
fn flags_have_the_names_of_linux() {
    let linux = Linux::new();
    for (number, index, value, expected) in [
        (OPEN, 1, 0, "O_RDONLY"),
        (OPEN, 1, 0o1101, "O_WRONLY|O_CREAT|O_TRUNC"),
        (OPEN, 1, 3, "0x3"),
        // Those that share bits are not said twice.
        (OPEN, 1, 0o401_0000, "O_RDONLY|O_SYNC"),
        (OPEN, 1, 0o1_0000, "O_RDONLY|O_DSYNC"),
        (OPEN, 1, 0o2020_0002, "O_RDWR|O_TMPFILE"),
        (OPEN, 1, 0x8000_0000, "O_RDONLY|0x80000000"),
        (OPENAT, 0, 0xffff_ffff_ffff_ff9c, "AT_FDCWD"),
        (OPENAT, 0, 3, "3"),
        (OPENAT, 0, 0xffff_ffff, "-1"),
        (MMAP, 2, 7, "PROT_READ|PROT_WRITE|PROT_EXEC"),
        (MMAP, 2, 0, "PROT_NONE"),
        (MMAP, 3, 0x32, "MAP_PRIVATE|MAP_FIXED|MAP_ANONYMOUS"),
        (MMAP, 3, 0, "0"),
        (MEMFD, 1, 0, "0"),
        (MEMFD, 1, 1, "MFD_CLOEXEC"),
    ] {
        assert_eq!(flags(&linux, number, index, value), expected);
    }
}

#[test]
fn what_cannot_be_read_is_said_and_never_guessed() {
    let mut linux = Linux::new();
    let path = linux.text(b"/etc/passwd");
    let read = |linux: &Linux, path| meanings(linux, OPEN, &[path]).swap_remove(0);
    let Meaning::Path(text) = read(&linux, path) else {
        panic!("it is a path");
    };
    assert_eq!((&text.bytes[..], text.more), (&b"/etc/passwd"[..], false));
    assert_eq!(read(&linux, 0), Meaning::Plain);
    assert_eq!(read(&linux, 8), Meaning::Unreadable);
    assert_eq!(read(&linux, u64::MAX), Meaning::Unreadable);
    // Without an end before the memory ends, the kernel gives EFAULT.
    linux.space.write(END - 3, b"abc").expect("mapped");
    assert_eq!(read(&linux, END - 3), Meaning::Unreadable);
    // A path that is too long has a start.
    linux
        .space
        .write(SCRATCH + PAGE, &[b'a'; 5000])
        .expect("mapped");
    let Meaning::Path(text) = read(&linux, SCRATCH + PAGE) else {
        panic!("it is a path");
    };
    assert_eq!((text.bytes.len(), text.more), (512, true));
}

#[test]
fn bytes_that_are_written_have_a_limit() {
    let mut linux = Linux::new();
    let text = linux.text(&[7; 100]);
    let data = |linux: &Linux, address, size| match meanings(linux, WRITE, &[1, address, size])
        .swap_remove(1)
    {
        Meaning::Data(text) => Some((text.bytes.len(), text.more)),
        Meaning::Unreadable => None,
        other => panic!("{other:?}"),
    };
    assert_eq!(data(&linux, text, 0), Some((0, false)));
    assert_eq!(data(&linux, text, 10), Some((10, false)));
    assert_eq!(data(&linux, text, 64), Some((64, false)));
    assert_eq!(data(&linux, text, 65), Some((64, true)));
    assert_eq!(data(&linux, text, u64::MAX), Some((64, true)));
    // As the kernel, it takes what there is.
    assert_eq!(data(&linux, END - 5, 10), Some((5, true)));
    assert_eq!(data(&linux, 8, 10), None);
}

#[test]
fn addresses_of_sockets_are_decoded() {
    let mut linux = Linux::new();
    let mut socket = |bytes: &[u8]| {
        linux.space.write(SCRATCH, bytes).expect("mapped");
        let size = bytes.len() as u64;
        let connect = meanings(&linux, CONNECT, &[3, SCRATCH, size]).swap_remove(1);
        let send = meanings(&linux, SENDTO, &[3, 0, 0, 0, SCRATCH, size]).swap_remove(4);
        assert_eq!(connect, send);
        connect
    };
    let inet = b"\x02\0\x11\x5c\xc0\0\x02\x01\0\0\0\0\0\0\0\0";
    let expected = SocketAddress::Inet {
        address: [192, 0, 2, 1].into(),
        port: 4444,
    };
    assert_eq!(socket(inet), Meaning::Socket(expected));
    let mut inet6 = b"\x0a\0\0\x35\0\0\0\0\x20\x01\x0d\xb8".to_vec();
    inet6.resize(28, 0);
    inet6[23] = 1;
    let expected = SocketAddress::Inet6 {
        address: "2001:db8::1".parse().expect("valid"),
        port: 53,
    };
    assert_eq!(socket(&inet6), Meaning::Socket(expected));
    for (bytes, path) in [
        (&b"\x01\0/tmp/s\0rest"[..], &b"/tmp/s"[..]),
        (b"\x01\0\0abstract\0x", b"\0abstract\0x"),
    ] {
        let path = path.to_vec();
        assert_eq!(socket(bytes), Meaning::Socket(SocketAddress::Unix { path }));
    }
    for (bytes, family) in [
        (&inet[..7], 2),
        (&inet6[..23], 10),
        (&b"\x10\0\0\0"[..], 16),
        (b"\x02\0", 2),
        (b"\x01\0", 1),
    ] {
        assert_eq!(
            socket(bytes),
            Meaning::Socket(SocketAddress::Other {
                family,
                bytes: bytes[2..].to_vec(),
            })
        );
    }
    assert_eq!(socket(b"\x02"), Meaning::Unreadable);
    assert_eq!(socket(b""), Meaning::Unreadable);
    // It goes past the end of the memory.
    let past = meanings(&linux, CONNECT, &[3, END - 4, 16]);
    assert_eq!(past[1], Meaning::Unreadable);
    // The largest address is 128 bytes, whatever the size says.
    let huge = meanings(&linux, CONNECT, &[3, SCRATCH, u64::MAX]);
    assert!(matches!(huge[1], Meaning::Socket(_)));
}

#[test]
fn what_is_in_a_structure_is_shown() {
    let mut linux = Linux::new();
    let one = linux.text(b"one ");
    let two = linux.text(b"two");
    let long = linux.text(&[b'x'; 100]);
    let at = SCRATCH + 2 * PAGE;
    let mut show = |numbers: &[u64], count| {
        let bytes: Vec<_> = numbers.iter().flat_map(|it| it.to_le_bytes()).collect();
        linux.space.write(at, &bytes).expect("mapped");
        match meanings(&linux, WRITEV, &[1, at, count]).swap_remove(1) {
            Meaning::Data(text) => Some((text.bytes, text.more)),
            Meaning::Unreadable => None,
            other => panic!("{other:?}"),
        }
    };
    let pieces = [one, 4, 0, 0, two, 3];
    assert_eq!(show(&pieces, 3), Some((b"one two".to_vec(), false)));
    assert_eq!(show(&pieces, 0), Some((Vec::new(), false)));
    // The bytes stop at the limit, and what comes after it is not read.
    let mut start = b"one ".to_vec();
    start.resize(64, b'x');
    assert_eq!(show(&[one, 4, long, 100, 8, 1], 3), Some((start, true)));
    assert_eq!(show(&[one, 4, 8, 1], 2), None);
    // Pieces without a byte do not go on for ever.
    linux.space.write(at, &[0; 0x4000]).expect("mapped");
    let empty = meanings(&linux, WRITEV, &[1, at, u64::MAX]).swap_remove(1);
    let more = matches!(&empty, Meaning::Data(text) if text.more && text.bytes.is_empty());
    assert!(more, "{empty:?}");

    linux.space.write(at, &1_u64.to_le_bytes()).expect("mapped");
    let half = (-5_i64).to_le_bytes();
    linux.space.write(at + 8, &half).expect("mapped");
    let time = Meaning::Time {
        seconds: 1,
        nanoseconds: -5,
    };
    assert_eq!(meanings(&linux, NANOSLEEP, &[at, 0])[0], time);
    assert_eq!(meanings(&linux, CLOCK_NANOSLEEP, &[1, 1, at, 0])[2], time);
    let missing = meanings(&linux, NANOSLEEP, &[END - 8, 0]);
    assert_eq!(missing[0], Meaning::Unreadable);
    assert_eq!(flags(&linux, CLOCK_NANOSLEEP, 1, 1), "TIMER_ABSTIME");
    assert_eq!(flags(&linux, 14, 0, 2), "SIG_SETMASK");
    assert_eq!(flags(&linux, 302, 1, 3), "RLIMIT_STACK");
}

#[test]
fn any_call_can_be_described() {
    let mut linux = Linux::new();
    let mut random = Random::new(0x7a11);
    let mut noise = vec![0; usize::try_from(16 * PAGE).expect("small")];
    noise.fill_with(|| random.next().to_le_bytes()[0]);
    linux.space.write(SCRATCH, &noise).expect("mapped");
    for _ in 0..20_000 {
        let mut value = || match random.below(4) {
            0 => random.next() % 8,
            1 => u64::MAX - random.next() % 300,
            _ => SCRATCH + random.next() % (17 * PAGE),
        };
        let arguments = [value(), value(), value(), value(), value(), value()];
        let number = random.next() % 480;
        for meaning in meanings(&linux, number, &arguments) {
            let size = match meaning {
                Meaning::Path(text) | Meaning::Data(text) => text.bytes.len(),
                Meaning::Strings { strings, .. } => {
                    assert!(strings.iter().all(|text| text.bytes.len() <= 256));
                    strings.len()
                }
                Meaning::Flags(text) => text.len(),
                _ => 0,
            };
            assert!(size <= 512, "{size}");
        }
    }
}

#[test]
fn errors_have_names() {
    for (result, name) in [
        (-1_i64, Some("EPERM")),
        (-38, Some("ENOSYS")),
        (-111, Some("ECONNREFUSED")),
        (0, None),
        (5, None),
        (-4096, None),
        (i64::MIN, None),
    ] {
        assert_eq!(error_name(result.cast_unsigned()), name);
    }
}

#[test]
fn another_program_is_an_end() {
    let mut linux = Linux::new();
    let shell = linux.text(b"/bin/sh");
    let option = linux.text(b"-c");
    let command = linux.text(b"id");
    let arguments = SCRATCH + PAGE;
    list(&mut linux, arguments, &[shell, option, command]);
    let end = linux.try_call(EXECVE, &[shell, arguments, 0]);
    let Err(End::Executed(call)) = end else {
        panic!("{end:?}");
    };
    let asked = execution(&call, &linux.space);
    assert_eq!(asked.path.bytes, b"/bin/sh");
    let given: Vec<_> = asked.arguments.iter().map(|it| &it.bytes[..]).collect();
    assert_eq!(given, [&b"/bin/sh"[..], b"-c", b"id"]);
    assert!(!asked.more);

    // The errors come in the order of the kernel, and the program goes on.
    let empty = linux.text(b"");
    let bad = SCRATCH + 2 * PAGE;
    list(&mut linux, bad, &[shell, 8]);
    for (arguments, error) in [
        ([8, arguments, 0], -14),
        ([empty, arguments, 0], -2),
        ([shell, 8, 0], -14),
        ([shell, u64::MAX - 7, 0], -14),
        ([shell, bad, 0], -14),
        ([shell, arguments, bad], -14),
        ([shell, END - 8, 0], 0),
    ] {
        match linux.try_call(EXECVE, &arguments) {
            Ok(result) => assert_eq!(result, error, "{arguments:x?}"),
            // The last pointer of the memory is null.
            Err(end) => assert!(error == 0 && matches!(end, End::Executed(_))),
        }
    }
}

#[test]
fn a_file_in_memory_can_be_the_other_program() {
    let mut linux = Linux::new();
    let name = linux.text(b"hidden");
    let empty = linux.text(b"");
    let descriptor = linux.call(MEMFD, &[name, 0]);
    assert_eq!(descriptor, 3);
    let end = linux.try_call(EXECVEAT, &[3, empty, 0, 0, 0x1000]);
    let Err(End::Executed(call)) = end else {
        panic!("{end:?}");
    };
    assert_eq!(execution(&call, &linux.space).path.bytes, b"/dev/fd/3");
    linux.check(&[
        (EXECVEAT, &[9, empty, 0, 0, 0x1000], -9),
        (EXECVEAT, &[3, empty, 0, 0, 0], -2),
        (EXECVEAT, &[3, name, 0, 0, 0], -20),
        (EXECVEAT, &[3, name, 0, 0, 1], -22),
        (EXECVEAT, &[3, 8, 0, 0, 0x1000], -14),
    ]);
    let end = linux.try_call(EXECVEAT, &[0xffff_ff9c, name, 0, 0, 0]);
    assert!(matches!(end, Err(End::Executed(_))), "{end:?}");
}

/// @brief Starts bare code.
///
/// @param code The code.
///
/// @param base Its address.
///
/// @param entry Where it starts.
///
/// @param limits The limits of the memory.
///
/// @return The memory and the first instruction.
///
/// @retval `Err(RawError)` It does not start.
fn raw(
    code: &[u8],
    base: u64,
    entry: u64,
    limits: Limits,
) -> Result<(AddressSpace, u64), RawError> {
    let started = exec_raw(&Raw {
        code,
        base,
        entry,
        launch: Launch {
            path: b"/home/user/program",
            arguments: &[b"program".to_vec()],
            environment: &[],
            random: [0; 16],
        },
        files: &[],
        layout: Layout::default(),
        limits,
        output_limit: 1,
    })?;
    Ok((started.space, started.cpu.rip()))
}

#[test]
fn bare_code_is_where_it_was_asked() {
    for base in [0x1_0000, 0x40_0000, 0x7000_0000_0000] {
        let (space, first) = raw(&[0x90; 5000], base, 4999, LIMITS).expect("it starts");
        assert_eq!(first, base + 4999);
        let mapping = space.mapping_at(base).expect("mapped");
        assert_eq!(mapping.permissions.to_string(), "rwx");
        assert_eq!(mapping.range.end(), base + 0x2000);
        // The rest of the last page is zeros.
        let mut bytes = [1; 2];
        space.read(base + 4999, &mut bytes).expect("mapped");
        assert_eq!(bytes, [0x90, 0]);
        let stack = space.mappings().last().expect("a stack");
        assert_eq!(stack.permissions.to_string(), "rwx");
    }
}

#[test]
fn bare_code_that_cannot_be_there_is_refused() {
    for (code, base, entry, expected) in [
        (&b""[..], 0x1_0000, 0, RawError::Empty),
        (b"\x90", 0x1_0001, 0, RawError::Unaligned { base: 0x1_0001 }),
        (b"\x90", 0x1_0000, 1, RawError::EntryOutside { entry: 1 }),
        // Page zero, the stack, the end of the user addresses and the kernel.
        (b"\x90", 0, 0, RawError::Occupied { base: 0 }),
        (
            b"\x90",
            0x7fff_ffff_e000,
            0,
            RawError::Occupied {
                base: 0x7fff_ffff_e000,
            },
        ),
        (
            b"\x90",
            0x7fff_ffff_f000,
            0,
            RawError::Occupied {
                base: 0x7fff_ffff_f000,
            },
        ),
        (
            b"\x90",
            u64::MAX - 0xfff,
            0,
            RawError::Occupied {
                base: u64::MAX - 0xfff,
            },
        ),
    ] {
        let error = raw(code, base, entry, LIMITS).expect_err("it is refused");
        assert_eq!(error, expected);
        assert_ne!(error.to_string(), "");
    }
    let none = Limits {
        objects: 0,
        ..LIMITS
    };
    let error = raw(b"\x90", 0x1_0000, 0, none).expect_err("no room");
    assert!(matches!(error, RawError::Exec(_)), "{error:?}");
}
