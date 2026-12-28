/*
 * @file anomalies.rs
 * @brief Malformed fields that the kernel ignores.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Malformed fields that the kernel ignores.

use tailjump_elf::{Anomaly, Segment, SegmentKind};

use crate::build::{BASE, Image, R, RW, RWX, RX, accept, load};

/// @brief What every test file has, because none of them has sections.
const NO_SECTIONS: Anomaly = Anomaly::NoSectionTable { offset: 0 };

/// @brief Anomalies of a file that must be accepted and must load.
///
/// @param image The file.
///
/// @return The anomalies in the order of the parser.
fn anomalies(image: &Image) -> Vec<Anomaly> {
    assert_eq!(image.load(), Ok(()));
    accept(&image.bytes()).anomalies().to_vec()
}

/// @brief Anomalies of the well-formed program after a change.
///
/// @param change Edits the program.
///
/// @return The anomalies, without the one that every test file has.
fn after(change: impl FnOnce(&mut Image)) -> Vec<Anomaly> {
    let mut image = Image::program();
    change(&mut image);
    let mut found = anomalies(&image);
    found.retain(|anomaly| *anomaly != NO_SECTIONS);
    found
}

#[test]
fn no_section_table() {
    assert_eq!(anomalies(&Image::program()), [NO_SECTIONS]);
    let found = after(|image| image.header.e_shoff = 0x1800);
    assert_eq!(found, [Anomaly::NoSectionTable { offset: 0x1800 }]);
}

#[test]
fn a_file_with_sections_can_have_no_anomaly() {
    let found = after(|image| {
        image.header.e_shoff = 0x2000 - 2 * 64;
        image.header.e_shnum = 2;
        image.header.e_shstrndx = 1;
    });
    assert_eq!(found, []);
}

#[test]
fn identification() {
    assert_eq!(
        after(|i| i.header.e_ident[4] = 1),
        [Anomaly::IdentClass { value: 1 }]
    );
    assert_eq!(
        after(|i| i.header.e_ident[5] = 2),
        [Anomaly::IdentData { value: 2 }]
    );
    assert_eq!(
        after(|i| i.header.e_ident[6] = 0),
        [Anomaly::IdentVersion { value: 0 }]
    );
    assert_eq!(
        after(|i| i.header.e_version = 7),
        [Anomaly::Version { value: 7 }]
    );
    assert_eq!(
        after(|i| i.header.e_ehsize = 52),
        [Anomaly::HeaderSize { value: 52 }]
    );
}

#[test]
fn a_big_endian_mark_does_not_change_how_fields_are_read() {
    let mut image = Image::program();
    image.header.e_ident[5] = 2;
    assert_eq!(accept(&image.bytes()).header().e_entry, BASE + 0x1000);
}

#[test]
fn short_header() {
    // 60 bytes: the program header starts right after the magic, and what the
    // file lacks of the ELF header reads as zero.
    let mut image = Image::new(vec![Segment::default()]);
    image.header.e_phoff = 4;
    let mut file = image.bytes();
    let header = image.header.to_bytes();
    file[..64].copy_from_slice(&header);
    file.truncate(60);
    let elf = accept(&file);
    assert_eq!(elf.header().e_shstrndx, 0);
    assert!(
        elf.anomalies()
            .contains(&Anomaly::ShortHeader { file_size: 60 })
    );

    assert!(!accept_overlapped(64).contains(&Anomaly::ShortHeader { file_size: 64 }));
    assert!(accept_overlapped(63).contains(&Anomaly::ShortHeader { file_size: 63 }));
}

/// @brief Anomalies of a file whose table starts at offset 4, cut to a size.
///
/// @param size Size of the file in bytes.
///
/// @return The anomalies in the order of the parser.
fn accept_overlapped(size: usize) -> Vec<Anomaly> {
    let mut image = Image::new(vec![]);
    image.header.e_phoff = 4;
    image.header.e_phnum = 1;
    image.size = size;
    accept(&image.bytes()).anomalies().to_vec()
}

#[test]
fn segment_table_overlaps_header() {
    assert!(accept_overlapped(64).contains(&Anomaly::SegmentTableOverlapsHeader { offset: 4 }));
    // Offset 64 is the usual place, right after the header.
    assert_eq!(after(|image| image.header.e_phoff = 64), []);
}

#[test]
fn section_table_fields() {
    let sections = |change: fn(&mut Image)| {
        after(|image| {
            image.header.e_shoff = 0x2000 - 2 * 64;
            image.header.e_shnum = 2;
            change(image);
        })
    };
    assert_eq!(sections(|_| ()), []);
    assert_eq!(
        sections(|image| image.header.e_shentsize = 40),
        [Anomaly::SectionEntrySize { value: 40 }]
    );
    assert_eq!(
        sections(|image| image.header.e_shoff += 1),
        [Anomaly::SectionTableOutsideFile {
            offset: 0x1f81,
            size: 128,
            file_size: 0x2000
        }]
    );
    assert_eq!(
        sections(|image| image.header.e_shoff = u64::MAX),
        [Anomaly::SectionTableOutsideFile {
            offset: u64::MAX,
            size: 128,
            file_size: 0x2000
        }]
    );
    assert_eq!(sections(|image| image.header.e_shstrndx = 1), []);
    assert_eq!(
        sections(|image| image.header.e_shstrndx = 2),
        [Anomaly::SectionNameIndex { index: 2, count: 2 }]
    );
}

#[test]
fn alignment_not_power_of_two() {
    for alignment in [0, 1, 1 << 63] {
        assert_eq!(after(|image| image.segments[1].p_align = alignment), []);
    }
    for alignment in [3, 4097, u64::MAX] {
        assert_eq!(
            after(|image| image.segments[1].p_align = alignment),
            [Anomaly::AlignmentNotPowerOfTwo {
                segment: 1,
                alignment
            }]
        );
    }
}

#[test]
fn segment_outside_file() {
    let sized = |size| {
        after(|image| {
            image.segments[1].p_filesz = size;
            image.segments[1].p_memsz = size;
        })
    };
    assert_eq!(sized(0x1000), []);
    assert_eq!(
        sized(0x1001),
        [Anomaly::SegmentOutsideFile {
            segment: 1,
            offset: 0x1000,
            size: 0x1001,
            file_size: 0x2000
        }]
    );
    // Without contents, the offset means nothing.
    let empty = Segment {
        p_filesz: 0,
        p_offset: u64::MAX,
        ..load(0, BASE + 0x5000, 8, RW)
    };
    assert_eq!(after(|image| image.push(empty)), []);
}

#[test]
fn writable_and_executable() {
    assert_eq!(
        after(|image| image.segments[1].p_flags = RWX),
        [Anomaly::WritableAndExecutable {
            segment: 1,
            kind: SegmentKind::Load
        }]
    );
    let stack = Segment {
        p_type: SegmentKind::GnuStack.to_raw(),
        p_flags: RWX,
        ..Segment::default()
    };
    assert_eq!(
        after(|image| image.push(stack)),
        [Anomaly::WritableAndExecutable {
            segment: 2,
            kind: SegmentKind::GnuStack
        }]
    );
}

#[test]
fn unused_entries_are_not_examined() {
    let garbage = Segment {
        p_type: 0,
        p_flags: RWX,
        p_offset: u64::MAX,
        p_filesz: u64::MAX,
        p_align: 3,
        ..Segment::default()
    };
    assert_eq!(after(|image| image.push(garbage)), []);
}

#[test]
fn interpreter_anomalies() {
    let mut image = Image::with_interpreter(b"/ld\0/evil\0");
    let second = image.segments[2];
    image.push(second);
    let file = image.bytes();
    let elf = accept(&file);
    assert_eq!(elf.interpreter(), Some(&b"/ld"[..]));
    assert_eq!(
        elf.anomalies(),
        [
            NO_SECTIONS,
            Anomaly::InterpreterTruncated {
                used: 3,
                declared: 9
            },
            Anomaly::ExtraInterpreter { segment: 3 },
        ]
    );
}

#[test]
fn load_order() {
    assert_eq!(
        after(|image| image.segments.swap(0, 1)),
        [Anomaly::LoadOrder {
            segment: 1,
            address: BASE,
            previous: BASE + 0x1000
        }]
    );
}

#[test]
fn load_overlap() {
    // Adjacent is fine, and one shared byte is not.
    let third_at = |address| after(|image| image.push(load(0, address, 0x1000, R)));
    assert_eq!(third_at(BASE + 0x2000), []);
    let grown = |size| {
        after(|image| {
            image.segments[0].p_filesz = size;
            image.segments[0].p_memsz = size;
        })
    };
    assert_eq!(grown(0x1000), []);
    assert_eq!(
        grown(0x1001),
        [Anomaly::LoadOverlap {
            segment: 1,
            other: 0
        }]
    );
    // An empty segment overlaps nothing.
    let inside = load(0, BASE + 0x1000, 0, R);
    assert_eq!(after(|image| image.push(inside)), []);
    // One that starts before another and has all of it, wherever it is in the
    // table.
    let around = load(0, BASE - 0x1000, 0x1800, R);
    let overlap = |segment, other| Anomaly::LoadOverlap { segment, other };
    assert!(after(|image| image.push(around)).contains(&overlap(2, 0)));
    assert!(after(|image| image.segments.insert(0, around)).contains(&overlap(1, 0)));
    // The same, when what is inside is empty.
    let empty = load(0, BASE - 0x800, 0, R);
    let found = after(|image| {
        image.push(empty);
        image.push(load(0, BASE - 0x1000, 0x1000, R));
    });
    assert!(
        !found
            .iter()
            .any(|found| matches!(found, Anomaly::LoadOverlap { .. }))
    );
}

#[test]
fn no_load() {
    let image = Image::new(vec![Segment::default()]);
    assert_eq!(anomalies(&image), [NO_SECTIONS, Anomaly::NoLoad]);
}

#[test]
fn entry_point() {
    let entry_at = |entry| after(|image| image.header.e_entry = entry);
    assert_eq!(entry_at(BASE + 0x100f), []);
    let entry = BASE + 0x1010;
    assert_eq!(entry_at(entry), [Anomaly::EntryOutsideLoads { entry }]);
    let entry = BASE + 0x100;
    assert_eq!(
        entry_at(entry),
        [Anomaly::EntryNotExecutable { entry, segment: 0 }]
    );
}

#[test]
fn the_later_of_two_overlapping_segments_decides_the_entry_point() {
    let found = after(|image| image.push(load(0x1000, BASE + 0x1000, 0x10, R)));
    assert_eq!(
        found,
        [
            Anomaly::LoadOverlap {
                segment: 2,
                other: 1
            },
            Anomaly::EntryNotExecutable {
                entry: BASE + 0x1000,
                segment: 2
            },
        ]
    );
    let found = after(|image| {
        image.segments[1].p_flags = R;
        image.push(load(0x1000, BASE + 0x1000, 0x10, RX));
    });
    assert_eq!(
        found,
        [Anomaly::LoadOverlap {
            segment: 2,
            other: 1
        }]
    );
}

#[test]
fn segment_table_not_loaded() {
    // The table takes bytes 64..176 of the file.
    let mapped = |size| {
        after(|image| {
            image.segments[0].p_filesz = size;
            image.segments[0].p_memsz = size;
        })
    };
    assert_eq!(mapped(176), []);
    assert_eq!(
        mapped(175),
        [Anomaly::SegmentTableNotLoaded {
            offset: 64,
            size: 112
        }]
    );
}

#[test]
fn every_anomaly_has_a_message() {
    for anomaly in accept_overlapped(63) {
        assert_ne!(anomaly.to_string(), "");
    }
    assert_eq!(
        Anomaly::IdentClass { value: 1 }.to_string(),
        "EI_CLASS is 1 and not 2 (64-bit)"
    );
}
