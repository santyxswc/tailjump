/*
 * @file writing.rs
 * @brief What is written is what is read.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief What is written is what is read.

use tailjump_elf::{Header, Part, Refusal, Segment, WriteError, parse, write};

use crate::build::{BASE, RX};
use crate::random::Random;

/// @brief The largest file of these tests.
const LIMIT: u64 = 1 << 16;

/// @brief A program header with a random content, and an offset and a size that
/// are small most of the time.
///
/// @param random The source of the numbers.
///
/// @return The program header.
fn segment(random: &mut Random) -> Segment {
    let mut segment = Segment::from_bytes(&random.bytes());
    segment.p_type = random.pick(&[0, 1, 1, 1, 2, 4, 6, 0x6474_e551]);
    segment.p_offset = random.below(0x3000) as u64;
    segment.p_filesz = random.below(0x1000) as u64;
    segment
}

#[test]
fn the_parser_reads_what_the_writer_was_given() {
    let mut random = Random::new(0x7772_6974_6572_0001);
    let mut written = 0;
    for _ in 0..3000 {
        let segments: Vec<Segment> = (0..=random.below(5))
            .map(|_| segment(&mut random))
            .collect();
        let header = Header {
            e_entry: random.next(),
            e_phoff: random.pick(&[64, 64, 72, 0x1000, 0x2ff8]),
            e_shoff: random.next(),
            e_flags: 7,
            e_type: random.pick(&[Header::ET_EXEC, Header::ET_DYN]),
            e_phnum: u16::try_from(segments.len()).expect("few"),
            ..Header::default()
        };
        let contents: Vec<Vec<u8>> = segments
            .iter()
            .map(|segment| {
                (0..segment.p_filesz)
                    .map(|_| random.bytes::<1>()[0])
                    .collect()
            })
            .collect();
        let parts: Vec<Part<'_>> = segments
            .iter()
            .zip(&contents)
            .map(|(segment, bytes)| Part {
                offset: segment.p_offset,
                bytes,
            })
            .collect();
        let file = match write(&header, &segments, &parts, LIMIT) {
            Ok(file) => file,
            Err(WriteError::Conflict { offset }) => {
                // Something else goes to that place.
                let here = |start: u64, size: u64| (start..start + size).contains(&offset);
                let table = 56 * segments.len() as u64;
                let owners = usize::from(here(0, 64))
                    + usize::from(here(header.e_phoff, table))
                    + segments
                        .iter()
                        .filter(|segment| here(segment.p_offset, segment.p_filesz))
                        .count();
                assert!(owners > 1, "{offset:#x}");
                continue;
            }
            Err(error) => panic!("{error}"),
        };
        written += 1;
        let elf = parse(&file).expect("the headers are valid");
        assert_eq!(elf.header(), &header);
        assert_eq!(elf.segments(), segments);
        for part in &parts {
            let start = usize::try_from(part.offset).expect("small");
            assert_eq!(&file[start..start + part.bytes.len()], part.bytes);
        }
        assert_eq!(write(&header, &segments, &parts, LIMIT), Ok(file));
    }
    assert!(written > 500, "only {written}");
}

#[test]
fn a_real_file_can_be_written_again() {
    // The segment has the headers too, so it overlaps them and agrees.
    let header = Header {
        e_entry: BASE + 120,
        e_phnum: 1,
        ..Header::default()
    };
    let load = Segment {
        p_type: 1,
        p_flags: RX,
        p_vaddr: BASE,
        p_filesz: 122,
        p_memsz: 122,
        ..Segment::default()
    };
    let code = Part {
        offset: 120,
        bytes: &[0x0f, 0x05],
    };
    let file = write(&header, &[load], &[code], LIMIT).expect("valid");
    let whole = Part {
        offset: 0,
        bytes: &file,
    };
    assert_eq!(write(&header, &[load], &[whole], LIMIT), Ok(file.clone()));
    let mut other = file.clone();
    other[70] ^= 1;
    let changed = Part {
        offset: 0,
        bytes: &other,
    };
    assert_eq!(
        write(&header, &[load], &[changed], LIMIT),
        Err(WriteError::Conflict { offset: 70 })
    );
}

#[test]
fn a_file_that_would_be_read_differently_is_not_written() {
    let header = Header::default();
    assert_eq!(
        write(&header, &[Segment::default()], &[], LIMIT),
        Err(WriteError::SegmentCount {
            declared: 0,
            given: 1
        })
    );
    let other = Header {
        e_phentsize: 32,
        ..header
    };
    assert_eq!(
        write(&other, &[], &[], LIMIT),
        Err(WriteError::SegmentEntrySize { value: 32 })
    );
    // Without program headers it is a file, and not one that Linux takes.
    let empty = write(&header, &[], &[], LIMIT).expect("valid");
    assert_eq!(empty, header.to_bytes());
    assert_eq!(parse(&empty), Err(Refusal::SegmentCount { value: 0 }));
}

#[test]
fn the_size_is_checked_before_making_the_file() {
    let header = Header::default();
    let write = |offset, limit| {
        let part = Part {
            offset,
            bytes: &[1, 2],
        };
        write(&header, &[], &[part], limit)
    };
    assert_eq!(write(98, 100).map(|file| file.len()), Ok(100));
    for (offset, size) in [
        (99, 101),
        (1 << 60, (1 << 60) + 2),
        (u64::MAX - 1, u64::MAX),
    ] {
        let limit = 100;
        assert_eq!(
            write(offset, limit),
            Err(WriteError::TooLarge { size, limit })
        );
    }
    // Not even without a limit.
    assert_eq!(
        write(u64::MAX - 1, u64::MAX),
        Err(WriteError::TooLarge {
            size: u64::MAX,
            limit: u64::MAX
        })
    );
}

#[test]
fn every_error_has_a_text() {
    for (error, word) in [
        (
            WriteError::SegmentCount {
                declared: 1,
                given: 2,
            },
            "e_phnum",
        ),
        (WriteError::SegmentEntrySize { value: 1 }, "e_phentsize"),
        (WriteError::Conflict { offset: 16 }, "0x10"),
        (WriteError::TooLarge { size: 9, limit: 8 }, "limit is 8"),
    ] {
        assert!(error.to_string().contains(word), "{error}");
    }
}
