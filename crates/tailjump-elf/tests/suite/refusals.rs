/*
 * @file refusals.rs
 * @brief Files for which execve returns an error.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Files for which execve returns an error.

use tailjump_elf::{Errno, Header, Refusal, Segment, parse};

use crate::build::{Image, accept};

/// @brief Parses a file that must be refused, and checks the error number.
///
/// @param image The file.
///
/// @param errno The error number that is expected.
///
/// @return The refusal.
fn refuse(image: &Image, errno: Errno) -> Refusal {
    let refusal = parse(&image.bytes()).expect_err("the file should be refused");
    assert_eq!(refusal.errno(), errno, "{refusal}");
    refusal
}

#[test]
fn bad_magic() {
    let mut image = Image::program();
    image.header.e_ident[3] = b'G';
    assert_eq!(
        refuse(&image, Errno::Enoexec),
        Refusal::BadMagic { found: *b"\x7fELG" }
    );
}

#[test]
fn files_shorter_than_the_magic_read_as_zero() {
    assert_eq!(parse(b""), Err(Refusal::BadMagic { found: [0; 4] }));
    assert_eq!(
        parse(b"\x7fEL"),
        Err(Refusal::BadMagic {
            found: *b"\x7fEL\0"
        })
    );
}

#[test]
fn a_short_header_is_not_refused_for_being_short() {
    // The magic is there and e_type reads as zero, which is the first complaint.
    assert_eq!(
        parse(b"\x7fELF"),
        Err(Refusal::UnsupportedType { value: 0 })
    );
}

#[test]
fn unsupported_type() {
    for value in [0, 1, 4, 0xffff] {
        let mut image = Image::program();
        image.header.e_type = value;
        assert_eq!(
            refuse(&image, Errno::Enoexec),
            Refusal::UnsupportedType { value }
        );
    }
    for value in [Header::ET_EXEC, Header::ET_DYN] {
        let mut image = Image::program();
        image.header.e_type = value;
        accept(&image.bytes());
    }
}

#[test]
fn unsupported_machine() {
    // i386, AArch64, and the neighbours of 62.
    for value in [0, 3, 61, 63, 183] {
        let mut image = Image::program();
        image.header.e_machine = value;
        assert_eq!(
            refuse(&image, Errno::Enoexec),
            Refusal::UnsupportedMachine { value }
        );
    }
}

#[test]
fn segment_entry_size() {
    for value in [0, 32, 55, 57, 0xffff] {
        let mut image = Image::program();
        image.header.e_phentsize = value;
        assert_eq!(
            refuse(&image, Errno::Enoexec),
            Refusal::SegmentEntrySize { value }
        );
    }
}

#[test]
fn segment_count() {
    let mut image = Image::program();
    image.size = 0x40_0000;
    for value in [0, 1171, 0xffff] {
        image.header.e_phnum = value;
        assert_eq!(
            refuse(&image, Errno::Enoexec),
            Refusal::SegmentCount { value }
        );
    }
    for value in [1, 1170] {
        image.header.e_phnum = value;
        assert_eq!(accept(&image.bytes()).segments().len(), usize::from(value));
    }
}

#[test]
fn segment_table_outside_file() {
    let mut image = Image::program();
    let size = 2 * 56;
    image.header.e_phoff = 0x2000 - size;
    accept(&image.bytes());
    for offset in [
        0x2000 - size + 1,
        0x2000,
        i64::MAX.unsigned_abs(),
        1 << 63,
        u64::MAX,
    ] {
        image.header.e_phoff = offset;
        assert_eq!(
            refuse(&image, Errno::Enoexec),
            Refusal::SegmentTableOutsideFile {
                offset,
                size,
                file_size: 0x2000
            }
        );
    }
}

#[test]
fn interpreter_size() {
    let mut image = Image::with_interpreter(b"/lib/ld.so\0");
    image.size = 0x4000;
    for size in [0, 1, 4097, u64::MAX] {
        image.segments[2].p_filesz = size;
        assert_eq!(
            refuse(&image, Errno::Enoexec),
            Refusal::InterpreterSize { segment: 2, size }
        );
    }
    // The rest of the page is zero, so both paths end with NUL.
    image.segments[2].p_filesz = 4096;
    assert_eq!(
        accept(&image.bytes()).interpreter(),
        Some(&b"/lib/ld.so"[..])
    );
    let shortest = Image::with_interpreter(b"x\0");
    assert_eq!(accept(&shortest.bytes()).interpreter(), Some(&b"x"[..]));
}

#[test]
fn interpreter_outside_file() {
    let mut image = Image::with_interpreter(b"/lib/ld.so\0");
    image.segments[2].p_offset = 0x2000 - 11;
    accept(&image.bytes());
    // The last offset is the largest one that ends at a valid file position.
    for offset in [0x2000 - 10, 0x2000, i64::MAX.unsigned_abs() - 11] {
        image.segments[2].p_offset = offset;
        assert_eq!(
            refuse(&image, Errno::Eio),
            Refusal::InterpreterOutsideFile {
                segment: 2,
                offset,
                size: 11,
                file_size: 0x2000
            }
        );
    }
}

#[test]
fn interpreter_offset() {
    let mut image = Image::with_interpreter(b"/lib/ld.so\0");
    for offset in [i64::MAX.unsigned_abs() - 10, 1 << 63, u64::MAX] {
        image.segments[2].p_offset = offset;
        assert_eq!(
            refuse(&image, Errno::Einval),
            Refusal::InterpreterOffset {
                segment: 2,
                offset,
                size: 11
            }
        );
    }
}

#[test]
fn interpreter_not_terminated() {
    let image = Image::with_interpreter(b"/lib/ld.so");
    assert_eq!(
        refuse(&image, Errno::Enoexec),
        Refusal::InterpreterNotTerminated {
            segment: 2,
            last: b'o'
        }
    );
}

#[test]
fn checks_run_in_the_order_of_the_kernel() {
    // Everything is wrong at the start, and each repair uncovers the next check.
    let mut image = Image::with_interpreter(b"no");
    image.header.e_ident[0] = 0;
    image.header.e_type = 9;
    image.header.e_machine = 9;
    image.header.e_phentsize = 9;
    image.header.e_phnum = 0;
    image.header.e_phoff = u64::MAX;
    assert!(matches!(
        refuse(&image, Errno::Enoexec),
        Refusal::BadMagic { .. }
    ));
    image.header.e_ident[0] = 0x7f;
    assert!(matches!(
        refuse(&image, Errno::Enoexec),
        Refusal::UnsupportedType { .. }
    ));
    image.header.e_type = Header::ET_EXEC;
    assert!(matches!(
        refuse(&image, Errno::Enoexec),
        Refusal::UnsupportedMachine { .. }
    ));
    image.header.e_machine = Header::EM_X86_64;
    assert!(matches!(
        refuse(&image, Errno::Enoexec),
        Refusal::SegmentEntrySize { .. }
    ));
    image.header.e_phentsize = Segment::ENTRY_SIZE;
    assert!(matches!(
        refuse(&image, Errno::Enoexec),
        Refusal::SegmentCount { .. }
    ));
    image.header.e_phnum = 3;
    assert!(matches!(
        refuse(&image, Errno::Enoexec),
        Refusal::SegmentTableOutsideFile { .. }
    ));
    image.header.e_phoff = 64;
    assert!(matches!(
        refuse(&image, Errno::Enoexec),
        Refusal::InterpreterNotTerminated { .. }
    ));
}

#[test]
fn messages_do_not_echo_raw_bytes() {
    let refusal = parse(b"\x1b[2J").expect_err("not an ELF file");
    assert_eq!(
        refusal.to_string(),
        "the file starts with [1b, 5b, 32, 4a] and not with the ELF magic [7f, 45, 4c, 46]"
    );
    assert_eq!(Errno::Enoexec.to_string(), "ENOEXEC");
    assert_eq!(
        [Errno::Eio, Errno::Enoexec, Errno::Einval].map(Errno::code),
        [5, 8, 22]
    );
}
