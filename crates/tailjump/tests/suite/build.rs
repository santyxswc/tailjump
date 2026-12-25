/*
 * @file build.rs
 * @brief Builds ELF files for the tests.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Builds ELF files for the tests.

use tailjump::{Finding, Inspection, inspect};
use tailjump_elf::{Header, Segment};

/// @brief Readable, as a `p_flags` value.
pub const R: u32 = 4;
/// @brief Readable and executable.
pub const RX: u32 = 5;
/// @brief Readable, writable and executable.
pub const RWX: u32 = 7;
/// @brief File offset of the contents of the second page.
pub const DATA: u64 = 0x1000;
/// @brief Address of the first page.
pub const BASE: u64 = 0x40_0000;

/// @brief A `PT_LOAD` at the usual address for its offset.
///
/// @param offset File offset. The address is [`BASE`] plus this.
///
/// @param size Number of bytes, both in the file and in memory.
///
/// @param flags Permissions, as a `p_flags` value.
///
/// @return The program header.
pub fn load(offset: u64, size: u64, flags: u32) -> Segment {
    Segment {
        p_type: 1,
        p_flags: flags,
        p_offset: offset,
        p_vaddr: BASE + offset,
        p_filesz: size,
        p_memsz: size,
        p_align: 4096,
        ..Segment::default()
    }
}

/// @brief A file with these program headers, and contents from [`DATA`] on.
///
/// @param header The file header. Its `e_phnum` is replaced.
///
/// @param segments The program headers, written after the file header.
///
/// @param data The contents.
///
/// @return The bytes of the file.
pub fn file(header: Header, segments: &[Segment], data: &[u8]) -> Vec<u8> {
    let header = Header {
        e_phnum: u16::try_from(segments.len()).expect("few segments"),
        ..header
    };
    let mut file = header.to_bytes().to_vec();
    for segment in segments {
        file.extend(segment.to_bytes());
    }
    let start = usize::try_from(DATA).expect("small");
    assert!(file.len() <= start);
    file.resize(start, 0);
    file.extend(data);
    file
}

/// @brief Bytes that do not compress, the same ones every time.
///
/// @param size How many.
///
/// @return The first bytes of a xorshift32 generator.
pub fn noise(size: usize) -> Vec<u8> {
    let mut state = 0x2545_f491_u32;
    std::iter::repeat_with(|| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state.to_be_bytes()[0]
    })
    .take(size)
    .collect()
}

/// @brief A header that declares a section table at the start of the file, so
/// that no indicator is reported for it.
///
/// @param entry Address of the entry point.
///
/// @return The header.
pub fn with_sections(entry: u64) -> Header {
    Header {
        e_entry: entry,
        e_shnum: 1,
        ..Header::default()
    }
}

/// @brief Inspects a file that must be accepted.
///
/// @param file Contents of the whole file.
///
/// @return The description.
pub fn accept(file: &[u8]) -> Inspection {
    inspect(file).expect("the file should be accepted")
}

/// @brief The names of some findings.
///
/// @param findings Anomalies or indicators.
///
/// @return The `kind` of each one, in the same order.
pub fn kinds(findings: &[Finding]) -> Vec<&'static str> {
    findings.iter().map(|finding| finding.kind).collect()
}
