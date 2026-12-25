/*
 * @file inspection.rs
 * @brief Inspects a file and describes it as plain data.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Inspects a file and describes it as plain data.

use std::ops::Range;

use serde::Serialize;
use tailjump_elf::{Elf, FileType, LoadLimits, Segment, SegmentKind, parse};

use crate::finding::{Finding, Hex, segment_kind};
use crate::packing::{Packing, triage};
use crate::rejected::Rejected;
use crate::text::FileText;
use crate::{entropy, indicators};

/// @brief What a file is, whether Linux would load it and what is odd in it.
///
/// It serializes to the report of `tailjump info`. Fields can be added without
/// a new number in [`Inspection::schema`]; removing or changing one needs it.
///
/// @see [`inspect`]
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Inspection {
    /// @brief Name and version of this structure: `tailjump.info/1`.
    pub schema: &'static str,
    /// @brief Executable format. Always `elf64` in this version.
    pub format: &'static str,
    /// @brief Operating system the file is for. Always `linux` in this version.
    pub os: &'static str,
    /// @brief Processor the file is for. Always `x86-64` in this version.
    pub arch: &'static str,
    /// @brief Size of the file in bytes.
    pub file_size: u64,
    /// @brief Summary of the file header.
    pub header: HeaderSummary,
    /// @brief The program headers, in the order of the table.
    pub segments: Vec<SegmentSummary>,
    /// @brief Path of the interpreter that the kernel would start, if any.
    pub interpreter: Option<FileText>,
    /// @brief Whether the kernel would load the file.
    pub verdict: Verdict,
    /// @brief Malformed fields that the kernel ignores.
    pub anomalies: Vec<Finding>,
    /// @brief Evidence that the file may be packed. It is never a conclusion.
    pub indicators: Vec<Finding>,
    /// @brief Whether the file looks packed, by a heuristic, and why. It does not
    /// use the indicators above.
    pub packing: Packing,
}

/// @brief The fields of the file header that matter to an analyst.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct HeaderSummary {
    /// @brief `ET_EXEC` or `ET_DYN`.
    #[serde(rename = "type")]
    pub file_type: &'static str,
    /// @brief Address of the first instruction, before relocation.
    pub entry: Hex,
    /// @brief Number of program headers.
    pub program_headers: u16,
    /// @brief Number of section headers that the file declares.
    pub section_headers: u16,
}

/// @brief One program header.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct SegmentSummary {
    /// @brief Position in the table. Findings refer to it.
    pub index: usize,
    /// @brief Name of the kind, such as `PT_LOAD`, or its number.
    pub kind: String,
    /// @brief Permissions, such as `r-x`.
    pub flags: String,
    /// @brief File offset of the first byte.
    pub offset: Hex,
    /// @brief Address of the first byte, before relocation.
    pub address: Hex,
    /// @brief Number of bytes that the header declares in the file.
    pub file_size: Hex,
    /// @brief Number of bytes in memory.
    pub memory_size: Hex,
    /// @brief Declared alignment.
    pub alignment: Hex,
    /// @brief Shannon entropy in bits per byte, rounded to two decimals, of the
    /// bytes that a `PT_LOAD` really has in the file. `None` for other kinds and
    /// for segments without bytes in the file.
    pub entropy: Option<f64>,
}

/// @brief What the kernel would do with the file.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Verdict {
    /// @brief The headers predict no failure. The program may still not work.
    Runs {
        /// @brief What the verdict covers and what it does not.
        message: &'static str,
    },
    /// @brief The kernel accepts the file and kills the process while mapping it.
    KilledWhileLoading {
        /// @brief The first failure that the kernel would hit.
        reason: Finding,
    },
}

/// @brief The sentence that goes with [`Verdict::Runs`].
const RUNS: &str =
    "the kernel would load the file and start it; whether the program works is not known";

/// @brief Describes an ELF file for Linux on x86-64 without executing it.
///
/// @param file Contents of the whole file.
///
/// @return The description.
///
/// @retval `Err(Rejected)` The kernel would refuse to execute the file.
///
/// @note The time and the memory it takes are bounded by the size of the file,
/// whatever the headers declare.
pub fn inspect(file: &[u8]) -> Result<Inspection, Rejected> {
    let elf = parse(file)?;
    let ranges: Vec<_> = elf.segments().iter().map(|s| loaded(file, s)).collect();
    let entropy = entropy::of_ranges(file, &ranges);
    let header = elf.header();
    Ok(Inspection {
        schema: "tailjump.info/1",
        format: "elf64",
        os: "linux",
        arch: "x86-64",
        file_size: u64::try_from(file.len()).unwrap_or(u64::MAX),
        header: HeaderSummary {
            // The parser refuses every other type.
            file_type: match header.file_type() {
                FileType::Dynamic => "ET_DYN",
                _ => "ET_EXEC",
            },
            entry: Hex(header.e_entry),
            program_headers: header.e_phnum,
            section_headers: header.e_shnum,
        },
        segments: elf
            .segments()
            .iter()
            .zip(&entropy)
            .enumerate()
            .map(|(index, (segment, entropy))| summary(index, segment, *entropy))
            .collect(),
        interpreter: elf.interpreter().map(FileText::new),
        verdict: verdict(&elf),
        anomalies: elf.anomalies().iter().map(Finding::from).collect(),
        indicators: indicators::find(file, &elf, &entropy),
        packing: triage(file, &elf, &ranges),
    })
}

/// @brief Finds the bytes of the file that a segment loads.
///
/// @param file Contents of the whole file.
///
/// @param segment The program header.
///
/// @return The part of the declared range that is in the file. It is empty for
/// kinds that are not loaded.
fn loaded(file: &[u8], segment: &Segment) -> Range<usize> {
    if segment.kind() != SegmentKind::Load {
        return 0..0;
    }
    let position = |value| usize::try_from(value).map_or(file.len(), |at| at.min(file.len()));
    position(segment.p_offset)..position(segment.p_offset.saturating_add(segment.p_filesz))
}

/// @brief Describes one program header.
///
/// @param index Position in the table.
///
/// @param segment The program header.
///
/// @param entropy Entropy of its bytes, if measured.
///
/// @return The description.
fn summary(index: usize, segment: &Segment, entropy: Option<f64>) -> SegmentSummary {
    SegmentSummary {
        index,
        kind: segment_kind(segment.kind()),
        flags: segment.flags().to_string(),
        offset: Hex(segment.p_offset),
        address: Hex(segment.p_vaddr),
        file_size: Hex(segment.p_filesz),
        memory_size: Hex(segment.p_memsz),
        alignment: Hex(segment.p_align),
        entropy,
    }
}

/// @brief Predicts what the kernel does, on a machine with default limits.
///
/// @param elf The parsed headers.
///
/// @return The verdict.
fn verdict(elf: &Elf<'_>) -> Verdict {
    match elf.load_check(&LoadLimits::default()) {
        Ok(()) => Verdict::Runs { message: RUNS },
        Err(failure) => Verdict::KilledWhileLoading {
            reason: Finding::from(&failure),
        },
    }
}
