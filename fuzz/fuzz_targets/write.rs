/*
 * @file write.rs
 * @brief Fuzzes the ELF writer against the parser.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Fuzzes the ELF writer against the parser.
//!
//! The input is a file. Its headers are read without checking them and given to
//! the writer, with pieces of the input as contents. Whatever is written has
//! those pieces in their places, does not go past the limit, and has for the
//! parser the headers that the writer received.

#![no_main]

use libfuzzer_sys::fuzz_target;
use tailjump_elf::{Header, Part, Segment, parse, write};
use tailjump_fuzz::kernel_header;

/// @brief The largest file.
const LIMIT: u64 = 1 << 18;

fuzz_target!(|data: &[u8]| {
    let header = Header::from_bytes(&kernel_header(data));
    let rest = data.get(Header::SIZE..).unwrap_or_default();
    let count = usize::from(header.e_phnum).min(rest.len() / Segment::SIZE);
    let (table, contents) = rest.split_at(count * Segment::SIZE);
    let segments: Vec<Segment> = table
        .as_chunks::<{ Segment::SIZE }>()
        .0
        .iter()
        .map(Segment::from_bytes)
        .collect();
    let parts: Vec<Part<'_>> = segments
        .iter()
        .take(16)
        .map(|segment| {
            let size = usize::try_from(segment.p_filesz).unwrap_or(usize::MAX);
            Part {
                offset: segment.p_offset,
                bytes: &contents[..size.min(contents.len())],
            }
        })
        .collect();
    let Ok(file) = write(&header, &segments, &parts, LIMIT) else {
        return;
    };
    assert!(file.len() as u64 <= LIMIT);
    for part in &parts {
        let start = usize::try_from(part.offset).expect("inside the file");
        assert_eq!(&file[start..start + part.bytes.len()], part.bytes);
    }
    if let Ok(elf) = parse(&file) {
        assert_eq!(elf.header(), &header);
        assert_eq!(elf.segments(), segments);
    }
});
