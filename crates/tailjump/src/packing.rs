/*
 * @file packing.rs
 * @brief Decides whether a file looks packed, and says why.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Decides whether a file looks packed, and says why.
//!
//! It is a heuristic. A program that unpacks itself needs two things, and each
//! one leaves a sign in the file:
//!
//! * Compressed data next to code, which is the sign `compressed_code`. It is
//!   the packed program, or the part of the packer that is compressed too.
//! * A place to unpack to. It is memory that a segment asks for and has no
//!   contents of its own, the sign `reserved_memory`, or a hole that is left
//!   between two segments, the sign `address_gap`. Packed programs have the
//!   first one and packed libraries the second one.
//!
//! With both things the answer is [`PackingVerdict::Packed`], with one it is
//! [`PackingVerdict::Inconclusive`] and with none it is
//! [`PackingVerdict::NotPacked`]. Nothing else changes the answer: neither the
//! marks of a packer, which are bytes that nobody reads while the program runs,
//! nor the section table.
//!
//! A program can have both signs and not be packed, and a packer that is written
//! to avoid them is not found. `docs/triage.md` in the repository has the
//! measurements behind the limits, and what an attacker can do about each sign.

use std::ops::Range;

use serde::Serialize;
use tailjump_elf::{Elf, Segment, SegmentFlags, SegmentKind};

use crate::entropy::{self, COMPRESSED_ENTROPY, COMPRESSED_WINDOW, CompressedRun};
use crate::finding::{Finding, Hex, Value};
use crate::indicators::UPX_MAGIC;

/// @brief Size from which a run of compressed windows is a sign, in bytes.
///
/// A table of constants, such as those of a cipher, can fill one window. The
/// shortest run in a packed sample was 1536 bytes.
pub const COMPRESSED_RUN: usize = 1024;

/// @brief Memory without contents from which a segment is a sign, in bytes.
///
/// It is one page. The smallest value in a packed sample was 4116.
pub const RESERVED_MEMORY: u64 = 4096;

/// @brief How many times the alignment fits in a hole that a linker leaves.
///
/// Linkers start a segment at the next multiple of the alignment, and the GNU
/// one can skip a whole one more before the data. A sign has at least
/// [`RESERVED_MEMORY`] bytes over that.
const ORDINARY_GAP: u64 = 2;

/// @brief How the identification string of the UPX stub starts.
const UPX_ID: &[u8] = b"$Id: UPX ";

/// @brief Longest version that is accepted after [`UPX_ID`].
const VERSION_SIZE: usize = 8;

/// @brief Whether the file looks packed, with what the answer is based on.
///
/// @see [`crate::Inspection::packing`]
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Packing {
    /// @brief The answer.
    pub verdict: PackingVerdict,
    /// @brief The answer as a sentence for people. It can change between versions.
    pub message: &'static str,
    /// @brief The signs that were found: `compressed_code`, `reserved_memory` and
    /// `address_gap`.
    pub evidence: Vec<Finding>,
    /// @brief What was measured, also when it is below the limits.
    pub measured: Measured,
    /// @brief The packer whose marks are in the file, if the verdict is not
    /// [`PackingVerdict::NotPacked`]. The verdict does not depend on it.
    pub attribution: Option<Attribution>,
}

/// @brief The answer to whether a file is packed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum PackingVerdict {
    /// @brief There is compressed data next to code, and a place to unpack to.
    Packed,
    /// @brief There is one of the two things.
    Inconclusive,
    /// @brief There is neither. It does not mean that the file is benign.
    NotPacked,
}

/// @brief The measurements that are compared with the limits.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Measured {
    /// @brief Highest entropy of a window of [`COMPRESSED_WINDOW`] bytes in the
    /// executable segments, in bits per byte. `None` if they are shorter.
    pub code_entropy: Option<f64>,
    /// @brief Size in bytes of the longest run of compressed windows there.
    pub compressed_run: usize,
    /// @brief Largest memory without contents of a segment that has none of its
    /// own, in bytes.
    pub reserved_memory: Hex,
    /// @brief Largest hole between two segments that is not explained by their
    /// alignment, in bytes.
    pub address_gap: Hex,
}

/// @brief The packer that the marks in the file name.
///
/// Anybody can erase the marks of a packed file, change them or add them to
/// another program.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Attribution {
    /// @brief Name of the packer. Always `UPX` in this version.
    pub packer: &'static str,
    /// @brief The version as UPX writes it, such as `4.24` for the release 4.2.4.
    /// It has only digits and dots. `None` if the file does not say it.
    pub version: Option<String>,
    /// @brief The marks: `upx_magic`, `upx_version` or both.
    pub evidence: Vec<Finding>,
}

/// @brief Decides whether a file looks packed.
///
/// @param file Contents of the whole file.
///
/// @param elf The parsed headers.
///
/// @param ranges The bytes of the file that each program header loads.
///
/// @return The answer and its reasons.
pub(crate) fn triage(file: &[u8], elf: &Elf<'_>, ranges: &[Range<usize>]) -> Packing {
    let code = compressed_code(file, elf.segments(), ranges);
    let reserved = reserved_segment(elf.segments());
    let gap = address_gap(elf.segments());

    let compressed = code.run.size >= COMPRESSED_RUN;
    let mut evidence = Vec::new();
    if compressed {
        evidence.push(code.finding());
    }
    if let Some((index, size)) = reserved.filter(|(_, size)| *size >= RESERVED_MEMORY) {
        evidence.push(Finding {
            kind: "reserved_memory",
            values: vec![
                ("segment", Value::index(index)),
                ("size", Value::hex(size)),
                ("threshold", Value::hex(RESERVED_MEMORY)),
            ],
            message: format!(
                "segment {index} has {size:#x} bytes of memory without contents, and no bytes of the file that are only its own, as the place where a program is unpacked"
            ),
        });
    }
    if let Some((index, size)) = gap {
        evidence.push(Finding {
            kind: "address_gap",
            values: vec![("segment", Value::index(index)), ("size", Value::hex(size))],
            message: format!(
                "there are {size:#x} unused bytes of memory before segment {index}, more than its alignment explains, as the place where a library is unpacked"
            ),
        });
    }
    let (verdict, message) = match (compressed, evidence.len()) {
        (_, 0) => (
            PackingVerdict::NotPacked,
            "there is neither compressed data next to code nor a place to unpack it; a packer that avoids both is not detected",
        ),
        (true, 1) | (false, _) => (
            PackingVerdict::Inconclusive,
            "there is either compressed data next to code or a place to unpack it, but not both; it can be an unusual program or a packed file that was edited",
        ),
        _ => (
            PackingVerdict::Packed,
            "there is compressed data next to code, and a place in memory to unpack it",
        ),
    };
    Packing {
        verdict,
        message,
        evidence,
        measured: Measured {
            code_entropy: code.run.highest,
            compressed_run: code.run.size,
            reserved_memory: Hex(reserved.map_or(0, |(_, size)| size)),
            address_gap: Hex(gap.map_or(0, |(_, size)| size)),
        },
        attribution: (verdict != PackingVerdict::NotPacked)
            .then(|| attribution(file))
            .flatten(),
    }
}

/// @brief The longest run of compressed data next to code.
struct CompressedCode {
    /// @brief The run. Its position counts from the start of the file.
    run: CompressedRun,
    /// @brief The first executable segment that has the start of the run.
    segment: usize,
    /// @brief Number of bytes of the file that are in executable segments.
    executable: usize,
}

impl CompressedCode {
    /// @brief Describes the run.
    ///
    /// @return The finding.
    fn finding(&self) -> Finding {
        let Self {
            run,
            segment,
            executable,
        } = self;
        Finding {
            kind: "compressed_code",
            values: vec![
                ("segment", Value::index(*segment)),
                (
                    "offset",
                    Value::hex(u64::try_from(run.start).unwrap_or(u64::MAX)),
                ),
                ("size", Value::index(run.size)),
                ("executable_size", Value::index(*executable)),
                ("entropy", Value::Decimal(run.highest.unwrap_or_default())),
                ("window", Value::index(COMPRESSED_WINDOW)),
                ("entropy_threshold", Value::Decimal(COMPRESSED_ENTROPY)),
                ("size_threshold", Value::index(COMPRESSED_RUN)),
            ],
            message: format!(
                "{} of the {executable} bytes in executable segments look compressed or encrypted, in one run that starts at offset {:#x}",
                run.size, run.start
            ),
        }
    }
}

/// @brief Measures the bytes of the file that are loaded as code.
///
/// Every executable segment counts, not only the one of the entry point: a
/// library starts somewhere else, and a hostile file can too. Bytes that several
/// segments load are measured once, so the time depends on the size of the file
/// and not on how many segments it declares.
///
/// @param file Contents of the whole file.
///
/// @param segments The program headers.
///
/// @param ranges The bytes of the file that each program header loads.
///
/// @return The longest run, with a size of 0 if there is none.
fn compressed_code(file: &[u8], segments: &[Segment], ranges: &[Range<usize>]) -> CompressedCode {
    let mut code: Vec<_> = segments
        .iter()
        .zip(ranges)
        .filter(|(segment, range)| {
            segment.flags().contains(SegmentFlags::EXECUTE) && !range.is_empty()
        })
        .map(|(_, range)| range.clone())
        .collect();
    code.sort_by_key(|range| range.start);
    // Joins the ranges that overlap or touch.
    let mut joined: Vec<Range<usize>> = Vec::new();
    for range in code {
        match joined.last_mut().filter(|last| range.start <= last.end) {
            Some(last) => last.end = last.end.max(range.end),
            None => joined.push(range),
        }
    }

    let mut found = CompressedRun::default();
    for range in &joined {
        let run = entropy::compressed_run(file.get(range.clone()).unwrap_or_default());
        // On equal sizes the first one stays.
        if run.size > found.size {
            found.start = range.start.saturating_add(run.start);
            found.size = run.size;
        }
        found.highest = match (found.highest, run.highest) {
            (Some(one), Some(other)) => Some(f64::max(one, other)),
            (one, other) => one.or(other),
        };
    }
    CompressedCode {
        run: found,
        segment: segments
            .iter()
            .zip(ranges)
            .position(|(segment, range)| {
                segment.flags().contains(SegmentFlags::EXECUTE) && range.contains(&found.start)
            })
            .unwrap_or_default(),
        executable: joined
            .iter()
            .fold(0, |sum, range| sum.saturating_add(range.len())),
    }
}

/// @brief Finds the largest hole between two segments that a linker would not
/// leave.
///
/// A packed library keeps its data where it was, and its code takes less space
/// than before. The hole is where the code is unpacked.
///
/// @param segments The program headers.
///
/// @return The index of the segment after the hole and the size of the hole, or
/// `None` if the alignment explains them all.
fn address_gap(segments: &[Segment]) -> Option<(usize, u64)> {
    let mut loads: Vec<_> = segments
        .iter()
        .enumerate()
        .filter(|(_, segment)| segment.kind() == SegmentKind::Load)
        .collect();
    loads.sort_by_key(|(_, segment)| segment.p_vaddr);
    let mut largest: Option<(usize, u64)> = None;
    // The end of what is mapped so far and the largest alignment seen.
    let mut end = None;
    let mut alignment = RESERVED_MEMORY;
    for (index, segment) in loads {
        alignment = alignment.max(segment.p_align);
        let ordinary = alignment
            .saturating_mul(ORDINARY_GAP)
            .saturating_add(RESERVED_MEMORY);
        let gap = segment
            .p_vaddr
            .saturating_sub(end.unwrap_or(segment.p_vaddr));
        if gap >= ordinary && largest.is_none_or(|(_, size)| gap > size) {
            largest = Some((index, gap));
        }
        let last = segment.p_vaddr.saturating_add(segment.p_memsz);
        end = Some(end.map_or(last, |end: u64| end.max(last)));
    }
    largest
}

/// @brief Finds the segment that reserves the most memory.
///
/// A segment counts if it has no bytes in the file, or if it shares some of them
/// with another segment. Linkers never do the second, and UPX does it since
/// version 4. The memory of an ordinary `.bss` follows the initialized data,
/// which belongs to its segment only, so it does not count however large it is.
///
/// @param segments The program headers.
///
/// @return Its index and the number of bytes it has only in memory, or `None` if
/// no segment is like that.
fn reserved_segment(segments: &[Segment]) -> Option<(usize, u64)> {
    let loads = || {
        segments
            .iter()
            .enumerate()
            .filter(|(_, segment)| segment.kind() == SegmentKind::Load)
    };
    loads()
        .filter(|(index, segment)| {
            segment.p_filesz == 0
                || loads().any(|(other, load)| other != *index && share_bytes(segment, load))
        })
        .map(|(index, segment)| (index, segment.p_memsz.saturating_sub(segment.p_filesz)))
        // On equal sizes the first one, which `max_by_key` would not give.
        .rev()
        .max_by_key(|(_, size)| *size)
}

/// @brief Tells whether two segments load some byte of the file twice.
///
/// @param one A program header.
///
/// @param other Another one.
///
/// @return `true` if their ranges of the file have a byte in common.
const fn share_bytes(one: &Segment, other: &Segment) -> bool {
    one.p_filesz != 0
        && other.p_filesz != 0
        && one.p_offset < other.p_offset.saturating_add(other.p_filesz)
        && other.p_offset < one.p_offset.saturating_add(one.p_filesz)
}

/// @brief Looks for the marks of a packer.
///
/// @param file Contents of the whole file.
///
/// @return The packer they name, or `None` if there are none.
fn attribution(file: &[u8]) -> Option<Attribution> {
    let mut evidence = Vec::new();
    if let Some(at) = position(file, &UPX_MAGIC) {
        evidence.push(Finding {
            kind: "upx_magic",
            values: vec![("offset", Value::hex(at))],
            message: format!("the bytes UPX! are in the file, first at offset {at:#x}"),
        });
    }
    let version = upx_version(file);
    if let Some((at, version)) = &version {
        evidence.push(Finding {
            kind: "upx_version",
            values: vec![
                ("offset", Value::hex(*at)),
                ("version", Value::Name(version.clone())),
            ],
            message: format!(
                "the text that UPX leaves in its files is at offset {at:#x} and says version {version}"
            ),
        });
    }
    (!evidence.is_empty()).then_some(Attribution {
        packer: "UPX",
        version: version.map(|(_, version)| version),
        evidence,
    })
}

/// @brief Reads the version from the identification string of the UPX stub.
///
/// @param file Contents of the whole file.
///
/// @return The offset of the first string with a version and the version, which
/// has only digits and dots whatever the file holds.
fn upx_version(file: &[u8]) -> Option<(u64, String)> {
    file.windows(UPX_ID.len())
        .enumerate()
        .filter(|(_, bytes)| *bytes == UPX_ID)
        .find_map(|(at, _)| {
            let version: String = file
                .get(at.saturating_add(UPX_ID.len())..)?
                .iter()
                .take_while(|byte| byte.is_ascii_digit() || **byte == b'.')
                .take(VERSION_SIZE)
                .map(|byte| char::from(*byte))
                .collect();
            version
                .starts_with(|c: char| c.is_ascii_digit())
                .then(|| (u64::try_from(at).unwrap_or(u64::MAX), version))
        })
}

/// @brief Finds some bytes in the file.
///
/// @param file Contents of the whole file.
///
/// @param bytes What to look for.
///
/// @return The offset of the first match.
fn position(file: &[u8], bytes: &[u8]) -> Option<u64> {
    file.windows(bytes.len())
        .position(|window| window == bytes)
        .map(|at| u64::try_from(at).unwrap_or(u64::MAX))
}
