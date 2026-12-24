/*
 * @file kernel_cases.rs
 * @brief Files whose fate was predicted from the source of the kernel.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Files whose fate was predicted from the source of the kernel.

use tailjump_elf::{Anomaly, Errno, Header, LoadFailure, LoadLimits, Segment, SegmentKind, parse};

use crate::build::{BASE, Image, PAGE, R, RW, RX, accept, load};

/// @brief What Linux does with a file, read from its source and not yet
/// confirmed by running the file.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    /// @brief `execve` succeeds and the program starts.
    Loads,
    /// @brief `execve` returns an error.
    Refused(Errno),
    /// @brief The process dies with `SIGSEGV` inside `execve`.
    Killed,
}

/// @brief The outcome that the parser predicts.
///
/// @param file Contents of the file.
///
/// @return The outcome with the default limits.
fn outcome(file: &[u8]) -> Outcome {
    match parse(file) {
        Err(refusal) => Outcome::Refused(refusal.errno()),
        Ok(elf) => match elf.load_check(&LoadLimits::default()) {
            Ok(()) => Outcome::Loads,
            Err(_) => Outcome::Killed,
        },
    }
}

/// @brief A program header that the kernel ignores.
///
/// @param kind Type of the program header.
///
/// @param offset Offset in the file.
///
/// @param size Size in the file.
///
/// @return The program header.
fn ignored(kind: SegmentKind, offset: u64, size: u64) -> Segment {
    Segment {
        p_type: kind.to_raw(),
        p_offset: offset,
        p_filesz: size,
        ..Segment::default()
    }
}

#[test]
fn case_01_wrecked_identity_and_section_fields_load() {
    let mut image = Image::program();
    for class in [1, 0xff] {
        image.header = Header {
            e_version: 0xdead_beef,
            e_ehsize: 0,
            e_shoff: u64::MAX,
            e_shnum: 0xffff,
            e_shentsize: 0xffff,
            e_shstrndx: 0xffff,
            e_flags: u32::MAX,
            ..image.header
        };
        image.header.e_ident[4..8].copy_from_slice(&[class, 2, 0, 0xff]);
        let file = image.bytes();
        assert_eq!(outcome(&file), Outcome::Loads);
        assert_eq!(accept(&file).anomalies().len(), 8);
    }
}

#[test]
fn case_02_overlapped_tiny_file_loads() {
    // The program header starts at offset 56. Its p_type takes the place of
    // e_phnum and e_shentsize, and its p_flags that of e_shnum and e_shstrndx.
    let code = [0x31, 0xff, 0x6a, 0x3c, 0x58, 0x0f, 0x05];
    let segment = load(0, BASE, 56 + 56 + 7, RX);
    let header = Header {
        e_entry: BASE + 112,
        e_phoff: 56,
        e_phnum: 1,
        e_shentsize: 0,
        e_shnum: 5,
        ..Header::default()
    };
    let mut file = header.to_bytes()[..56].to_vec();
    file.extend(segment.to_bytes());
    file.extend(code);
    assert_eq!(file.len(), 119);
    assert_eq!(outcome(&file), Outcome::Loads);
    let elf = accept(&file);
    assert_eq!(*elf.header(), header);
    assert_eq!(elf.segments(), [segment]);
    assert!(
        elf.anomalies()
            .contains(&Anomaly::SegmentTableOverlapsHeader { offset: 56 })
    );
}

#[test]
fn case_03_segment_count_limit() {
    let mut image = Image::program();
    image.header.e_phoff = 0x2000;
    image.size = 0x2000 + 0xffff * Segment::SIZE;
    for (count, expected) in [
        (1170, Outcome::Loads),
        (1171, Outcome::Refused(Errno::Enoexec)),
        (0xffff, Outcome::Refused(Errno::Enoexec)),
    ] {
        image.header.e_phnum = count;
        assert_eq!(outcome(&image.bytes()), expected);
    }
}

#[test]
fn case_04_offset_and_address_that_disagree_kill() {
    let file = Image::new(vec![load(0, 0x40_0001, 0x100, RX)]).bytes();
    assert_eq!(outcome(&file), Outcome::Killed);
}

#[test]
fn case_05_odd_alignment_and_descending_addresses_load() {
    let mut image = Image::program();
    image.segments.reverse();
    for segment in &mut image.segments {
        segment.p_align = 3;
    }
    assert_eq!(outcome(&image.bytes()), Outcome::Loads);
}

#[test]
fn case_06_more_bytes_in_the_file_than_in_memory_kill() {
    let mut image = Image::program();
    image.segments[1].p_memsz = image.segments[1].p_filesz - 1;
    assert_eq!(outcome(&image.bytes()), Outcome::Killed);
}

#[test]
fn case_07_garbage_after_the_first_interpreter_loads() {
    let mut image = Image::with_interpreter(b"/lib64/ld-linux-x86-64.so.2\0");
    image.push(ignored(SegmentKind::Interp, 0xffff_0000, 0));
    let file = image.bytes();
    assert_eq!(outcome(&file), Outcome::Loads);
    assert_eq!(
        accept(&file).interpreter(),
        Some(&b"/lib64/ld-linux-x86-64.so.2"[..])
    );

    let mut image = Image::program();
    image.push(ignored(SegmentKind::GnuProperty, u64::MAX, u64::MAX));
    assert_eq!(outcome(&image.bytes()), Outcome::Loads);
}

#[test]
fn case_08_static_pie_that_starts_with_zeroes_is_killed() {
    let mut image = Image::new(vec![
        Segment {
            p_filesz: 0,
            ..load(0, 0, PAGE, RW)
        },
        load(0x1000, 0x1000, 0x10, RX),
    ]);
    image.header.e_type = Header::ET_DYN;
    image.header.e_entry = 0x1000;
    let file = image.bytes();
    assert_eq!(outcome(&file), Outcome::Killed);
    assert_eq!(
        accept(&file).load_check(&LoadLimits::default()),
        Err(LoadFailure::BelowMinimumAddress {
            segment: 0,
            address: 0
        })
    );
    // With an interpreter the kernel chooses a base address first.
    let mut image = Image {
        data: vec![(0x800, b"/ld\0".to_vec())],
        ..image
    };
    image.push(ignored(SegmentKind::Interp, 0x800, 4));
    assert_eq!(outcome(&image.bytes()), Outcome::Loads);
}

#[test]
fn case_09_nothing_to_map_loads_and_crashes_later() {
    let mut image = Image::new(vec![Segment::default()]);
    image.header.e_entry = 0x1000;
    let file = image.bytes();
    assert_eq!(outcome(&file), Outcome::Loads);
    assert!(accept(&file).anomalies().contains(&Anomaly::NoLoad));

    // An entry point in memory that is not mapped or not executable.
    for entry in [0x1000, BASE] {
        let mut image = Image::program();
        image.header.e_entry = entry;
        assert_eq!(outcome(&image.bytes()), Outcome::Loads);
    }
}

/// @brief The half of the case that concerns the interpreter file belongs to the
/// loader, because this crate never sees that file.
#[test]
fn case_10_errors_before_the_point_of_no_return_have_a_number() {
    let mut cut = Image::program().bytes();
    cut.truncate(64 + 2 * 56 - 1);
    assert_eq!(outcome(&cut), Outcome::Refused(Errno::Enoexec));

    let unterminated = Image::with_interpreter(b"/lib64/ld.so");
    assert_eq!(
        outcome(&unterminated.bytes()),
        Outcome::Refused(Errno::Enoexec)
    );

    let mut outside = Image::with_interpreter(b"/lib64/ld.so\0");
    outside.segments[2].p_offset = 0x2000;
    assert_eq!(outcome(&outside.bytes()), Outcome::Refused(Errno::Eio));
    // The same file is fine if the path is where it should be.
    outside.segments[2] = Segment {
        p_flags: R,
        p_offset: 0x800,
        ..outside.segments[2]
    };
    assert_eq!(outcome(&outside.bytes()), Outcome::Loads);
}
