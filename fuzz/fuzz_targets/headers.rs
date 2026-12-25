/*
 * @file headers.rs
 * @brief Fuzzes the header encoders and decoders and rebuilds files from them.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Fuzzes the header encoders and decoders, and rebuilds files from
//! what they decode.

#![no_main]

use libfuzzer_sys::fuzz_target;
use tailjump_elf::{Header, Segment, SegmentKind, parse};
use tailjump_fuzz::{check_refusal, field};

/// @brief Decodes a file header and checks every field and the way back.
///
/// @param bytes The header as stored.
///
/// @return The decoded header.
fn header(bytes: &[u8; Header::SIZE]) -> Header {
    let header = Header::from_bytes(bytes);
    assert_eq!(header.to_bytes(), *bytes);
    assert_eq!(header.e_ident, bytes[..16]);
    // The round trip alone accepts two fields that are swapped in both
    // directions, so each one is also compared with its place in the file.
    let fields = [
        (u64::from(header.e_type), 16, 2),
        (u64::from(header.e_machine), 18, 2),
        (u64::from(header.e_version), 20, 4),
        (header.e_entry, 24, 8),
        (header.e_phoff, 32, 8),
        (header.e_shoff, 40, 8),
        (u64::from(header.e_flags), 48, 4),
        (u64::from(header.e_ehsize), 52, 2),
        (u64::from(header.e_phentsize), 54, 2),
        (u64::from(header.e_phnum), 56, 2),
        (u64::from(header.e_shentsize), 58, 2),
        (u64::from(header.e_shnum), 60, 2),
        (u64::from(header.e_shstrndx), 62, 2),
    ];
    for (value, at, size) in fields {
        assert_eq!(value, field(bytes, at, size), "header field at {at}");
    }
    header
}

/// @brief Decodes a program header and checks every field and the way back.
///
/// @param bytes The entry as stored.
///
/// @return The decoded program header.
fn segment(bytes: &[u8; Segment::SIZE]) -> Segment {
    let segment = Segment::from_bytes(bytes);
    assert_eq!(segment.to_bytes(), *bytes);
    let fields = [
        (u64::from(segment.p_type), 0, 4),
        (u64::from(segment.p_flags), 4, 4),
        (segment.p_offset, 8, 8),
        (segment.p_vaddr, 16, 8),
        (segment.p_paddr, 24, 8),
        (segment.p_filesz, 32, 8),
        (segment.p_memsz, 40, 8),
        (segment.p_align, 48, 8),
    ];
    for (value, at, size) in fields {
        assert_eq!(
            value,
            field(bytes, at, size),
            "program header field at {at}"
        );
    }
    assert_eq!(
        SegmentKind::from_raw(segment.p_type).to_raw(),
        segment.p_type
    );
    assert_eq!(segment.flags().bits(), segment.p_flags);
    segment
}

/// @brief Writes a header and a table right after it, and parses the result.
///
/// @param header The file header.
///
/// @param segments The program headers.
///
/// @return Whether the file was accepted.
fn rebuild(header: &Header, segments: &[Segment]) -> bool {
    let mut file = header.to_bytes().to_vec();
    for segment in segments {
        file.extend(segment.to_bytes());
    }
    match parse(&file) {
        Ok(elf) => {
            assert_eq!(elf.header(), header);
            // A header from the input can declare another table. The one
            // written here is only expected back if it is the one declared.
            if header.e_phoff == Header::SIZE as u64 {
                let count = usize::from(header.e_phnum);
                assert_eq!(elf.segments(), &segments[..count]);
            }
            true
        }
        Err(refusal) => {
            check_refusal(&file, &refusal);
            false
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((first, rest)) = data.split_first_chunk::<{ Header::SIZE }>() else {
        return;
    };
    let decoded = header(first);
    let (entries, _) = rest.as_chunks::<{ Segment::SIZE }>();
    let segments: Vec<Segment> = entries.iter().map(segment).collect();

    // As decoded.
    rebuild(&decoded, &segments);

    // With the fields that the parser demands, so that most inputs reach it.
    let Ok(count @ 1..=1170) = u16::try_from(segments.len()) else {
        return;
    };
    let mut accepted = Header {
        e_type: if decoded.e_type & 1 == 0 {
            Header::ET_EXEC
        } else {
            Header::ET_DYN
        },
        e_machine: Header::EM_X86_64,
        e_phoff: Header::SIZE as u64,
        e_phentsize: Segment::ENTRY_SIZE,
        e_phnum: count,
        ..decoded
    };
    accepted.e_ident[..4].copy_from_slice(&Header::MAGIC);
    let parsed = rebuild(&accepted, &segments);
    // Only an interpreter path can still make the parser refuse the file.
    assert!(
        parsed
            || segments
                .iter()
                .any(|segment| segment.kind() == SegmentKind::Interp)
    );
});
