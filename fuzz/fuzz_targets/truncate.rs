/*
 * @file truncate.rs
 * @brief Fuzzes parse with files that are cut short or extended.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Fuzzes `parse` with files that are cut short or extended.
//!
//! An accepted file has its program header table and its interpreter path
//! inside it, and the parser reads nothing else but the header. Therefore:
//!
//! * A prefix of at least 64 bytes has the same header. It is accepted if and
//!   only if it still holds the table and the path, and then gives the same
//!   header, segments and path.
//! * A shorter prefix reads as if padded with zeros to 64 bytes. It can give a
//!   different header, which must be the padded prefix, or be refused.
//! * Bytes appended to a file of at least 64 bytes change nothing of what was
//!   read, whatever the segments say about that region: the parser does not
//!   read the contents of segments. A shorter file is first padded with zeros
//!   to 64 bytes, which is what its header already meant. A file that loads
//!   keeps loading, because the size of the file only matters to
//!   `load_check` when it is too small.

#![no_main]

use libfuzzer_sys::fuzz_target;
use tailjump_elf::{Elf, Header, LoadLimits, Segment, SegmentKind, parse};
use tailjump_fuzz::{check_refusal, kernel_header};

/// @brief Number of prefix lengths spread over the file.
const SPREAD: usize = 64;

/// @brief Offset after the last byte of the table and of the interpreter path.
///
/// @param elf An accepted file.
///
/// @return The end of the table, and the end of the path or 0 without one.
fn ends(elf: &Elf<'_>) -> (usize, usize) {
    let end =
        |offset: u64, size: u64| usize::try_from(offset + size).expect("an accepted file holds it");
    let table = end(elf.header().e_phoff, elf.header().segment_table_size());
    let path = elf
        .segments()
        .iter()
        .find(|segment| segment.kind() == SegmentKind::Interp)
        .map_or(0, |segment| end(segment.p_offset, segment.p_filesz));
    (table, path)
}

/// @brief Asserts that two accepted files were read in the same way.
///
/// @param one The first file.
///
/// @param other The second file.
fn same(one: &Elf<'_>, other: &Elf<'_>) {
    assert_eq!(one.header(), other.header());
    assert_eq!(one.segments(), other.segments());
    assert_eq!(one.interpreter(), other.interpreter());
}

fuzz_target!(|data: &[u8]| {
    let whole = parse(data);
    let (table, path) = whole.as_ref().map_or((0, 0), ends);
    let needed = table.max(path);

    // Every short length, lengths spread over the file, and the boundaries.
    let spread = (0..SPREAD).map(|step| data.len() * step / SPREAD);
    let edges = [table, path, data.len()]
        .into_iter()
        .flat_map(|edge| [edge.saturating_sub(1), edge, edge + 1]);
    let lengths = (0..=Header::SIZE + 1)
        .chain(spread)
        .chain(edges)
        .filter(|length| *length <= data.len());

    for length in lengths {
        let prefix = &data[..length];
        let cut = parse(prefix);
        match &cut {
            Ok(elf) => assert_eq!(elf.header().to_bytes(), kernel_header(prefix)),
            Err(refusal) => check_refusal(prefix, refusal),
        }
        if length >= Header::SIZE
            && let Ok(original) = &whole
        {
            assert_eq!(cut.is_ok(), length >= needed, "prefix of {length} bytes");
            if let Ok(elf) = &cut {
                same(elf, original);
            }
        }
    }

    let Ok(original) = whole else {
        return;
    };
    let mut base = data.to_vec();
    base.resize(data.len().max(Header::SIZE), 0);
    let tails: [Vec<u8>; 3] = [
        vec![0; Segment::SIZE],
        vec![0xff; 4096],
        data.iter().rev().map(|byte| !byte).collect(),
    ];
    let limits = LoadLimits::default();
    let loads = original.load_check(&limits).is_ok();
    for tail in tails {
        let longer = [&base[..], &tail].concat();
        let elf = parse(&longer).expect("appending to an accepted file");
        same(&elf, &original);
        assert!(!loads || elf.load_check(&limits).is_ok());
    }
});
