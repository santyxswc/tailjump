/*
 * @file anomaly.rs
 * @brief Finds malformed fields that the kernel ignores.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Finds malformed fields that the kernel ignores.

use alloc::vec::Vec;
use core::fmt;

use crate::header::Header;
use crate::segment::{Segment, SegmentFlags, SegmentKind};

/// @brief A field that is malformed or suspicious and that does not stop the
/// kernel.
///
/// Tools that trust these fields fail on files that run, which is why packers
/// and malware damage them.
///
/// @see [`crate::Elf::anomalies`]
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Anomaly {
    /// @brief The file is shorter than the ELF header. The rest reads as zero.
    ShortHeader {
        /// @brief Size of the file in bytes.
        file_size: u64,
    },
    /// @brief `EI_CLASS` is not 2 (64-bit).
    IdentClass {
        /// @brief Value of the byte.
        value: u8,
    },
    /// @brief `EI_DATA` is not 1 (little-endian).
    IdentData {
        /// @brief Value of the byte.
        value: u8,
    },
    /// @brief `EI_VERSION` is not 1.
    IdentVersion {
        /// @brief Value of the byte.
        value: u8,
    },
    /// @brief `e_version` is not 1.
    Version {
        /// @brief Value of the field.
        value: u32,
    },
    /// @brief `e_ehsize` is not 64.
    HeaderSize {
        /// @brief Value of the field.
        value: u16,
    },
    /// @brief The program header table starts inside the ELF header.
    SegmentTableOverlapsHeader {
        /// @brief Value of `e_phoff`.
        offset: u64,
    },
    /// @brief `e_shnum` is zero, so no section is declared.
    NoSectionTable {
        /// @brief Value of `e_shoff`. It is zero in a file that was made without
        /// sections.
        offset: u64,
    },
    /// @brief `e_shentsize` is not 64 although there are sections.
    SectionEntrySize {
        /// @brief Value of the field.
        value: u16,
    },
    /// @brief The section header table is not completely inside the file.
    SectionTableOutsideFile {
        /// @brief Value of `e_shoff`.
        offset: u64,
        /// @brief Size of the table in bytes, as declared.
        size: u64,
        /// @brief Size of the file in bytes.
        file_size: u64,
    },
    /// @brief `e_shstrndx` is not the index of a section.
    SectionNameIndex {
        /// @brief Value of the field.
        index: u16,
        /// @brief Value of `e_shnum`.
        count: u16,
    },
    /// @brief `p_align` is not a power of two. Zero is allowed.
    AlignmentNotPowerOfTwo {
        /// @brief Index of the program header.
        segment: usize,
        /// @brief Value of `p_align`.
        alignment: u64,
    },
    /// @brief The file contents of a segment end past the end of the file.
    SegmentOutsideFile {
        /// @brief Index of the program header.
        segment: usize,
        /// @brief Value of `p_offset`.
        offset: u64,
        /// @brief Value of `p_filesz`.
        size: u64,
        /// @brief Size of the file in bytes.
        file_size: u64,
    },
    /// @brief A segment is both writable and executable.
    WritableAndExecutable {
        /// @brief Index of the program header.
        segment: usize,
        /// @brief Kind of segment. `PT_GNU_STACK` asks for an executable stack.
        kind: SegmentKind,
    },
    /// @brief There is another `PT_INTERP` after the first one.
    ExtraInterpreter {
        /// @brief Index of the program header that the kernel ignores.
        segment: usize,
    },
    /// @brief The interpreter path has a NUL before its last byte, and the
    /// kernel ignores what follows.
    InterpreterTruncated {
        /// @brief Length of the path that the kernel uses.
        used: usize,
        /// @brief Length of the path in the file, without the final NUL.
        declared: usize,
    },
    /// @brief A `PT_LOAD` has a lower address than the one before it.
    LoadOrder {
        /// @brief Index of the program header.
        segment: usize,
        /// @brief Its `p_vaddr`.
        address: u64,
        /// @brief `p_vaddr` of the previous `PT_LOAD`.
        previous: u64,
    },
    /// @brief Two `PT_LOAD`s share addresses. The later one replaces the pages
    /// of the earlier one. Each segment is reported once, with the first one
    /// that it overlaps.
    LoadOverlap {
        /// @brief Index of the later program header.
        segment: usize,
        /// @brief Index of the earlier program header.
        other: usize,
    },
    /// @brief There is no `PT_LOAD`, so nothing of the file is mapped.
    NoLoad,
    /// @brief The entry point is outside every `PT_LOAD`.
    EntryOutsideLoads {
        /// @brief Value of `e_entry`.
        entry: u64,
    },
    /// @brief The entry point is in a `PT_LOAD` that is not executable.
    EntryNotExecutable {
        /// @brief Value of `e_entry`.
        entry: u64,
        /// @brief Index of the program header.
        segment: usize,
    },
    /// @brief No `PT_LOAD` contains the whole program header table, so the
    /// address that the program receives in `AT_PHDR` is wrong.
    SegmentTableNotLoaded {
        /// @brief Value of `e_phoff`.
        offset: u64,
        /// @brief Size of the table in bytes.
        size: u64,
    },
}

impl fmt::Display for Anomaly {
    /// @brief Writes a sentence that describes the anomaly.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ShortHeader { file_size } => {
                write!(
                    f,
                    "the file has {file_size} bytes, fewer than the 64 of an ELF header"
                )
            }
            Self::IdentClass { value } => write!(f, "EI_CLASS is {value} and not 2 (64-bit)"),
            Self::IdentData { value } => write!(f, "EI_DATA is {value} and not 1 (little-endian)"),
            Self::IdentVersion { value } => write!(f, "EI_VERSION is {value} and not 1"),
            Self::Version { value } => write!(f, "e_version is {value} and not 1"),
            Self::HeaderSize { value } => write!(f, "e_ehsize is {value} and not 64"),
            Self::SegmentTableOverlapsHeader { offset } => {
                write!(
                    f,
                    "the program header table at offset {offset} overlaps the ELF header"
                )
            }
            Self::NoSectionTable { offset } => {
                write!(
                    f,
                    "there is no section table (e_shnum is 0, e_shoff is {offset:#x})"
                )
            }
            Self::SectionEntrySize { value } => write!(f, "e_shentsize is {value} and not 64"),
            Self::SectionTableOutsideFile {
                offset,
                size,
                file_size,
            } => write!(
                f,
                "the section table ({size} bytes at offset {offset:#x}) is not inside the file of {file_size} bytes"
            ),
            Self::SectionNameIndex { index, count } => {
                write!(f, "e_shstrndx is {index} and there are {count} sections")
            }
            Self::AlignmentNotPowerOfTwo { segment, alignment } => write!(
                f,
                "program header {segment} has alignment {alignment:#x}, which is not a power of two"
            ),
            Self::SegmentOutsideFile {
                segment,
                offset,
                size,
                file_size,
            } => write!(
                f,
                "program header {segment} ({size:#x} bytes at offset {offset:#x}) ends past the end of the file of {file_size} bytes"
            ),
            Self::WritableAndExecutable { segment, kind } => {
                write!(
                    f,
                    "program header {segment} ({kind:?}) is writable and executable"
                )
            }
            Self::ExtraInterpreter { segment } => {
                write!(
                    f,
                    "program header {segment} is another PT_INTERP, which the kernel ignores"
                )
            }
            Self::InterpreterTruncated { used, declared } => write!(
                f,
                "the interpreter path has {declared} bytes and the kernel uses the first {used}"
            ),
            Self::LoadOrder {
                segment,
                address,
                previous,
            } => write!(
                f,
                "segment {segment} is at address {address:#x}, below the previous one at {previous:#x}"
            ),
            Self::LoadOverlap { segment, other } => {
                write!(f, "segment {segment} overlaps segment {other} in memory")
            }
            Self::NoLoad => f.write_str("there is no loadable segment"),
            Self::EntryOutsideLoads { entry } => {
                write!(
                    f,
                    "the entry point {entry:#x} is outside every loadable segment"
                )
            }
            Self::EntryNotExecutable { entry, segment } => write!(
                f,
                "the entry point {entry:#x} is in segment {segment}, which is not executable"
            ),
            Self::SegmentTableNotLoaded { offset, size } => write!(
                f,
                "no loadable segment contains the program header table ({size} bytes at offset {offset:#x})"
            ),
        }
    }
}

/// @brief Collects the anomalies of a file that the kernel accepts.
///
/// @param header The file header.
///
/// @param segments The program headers.
///
/// @param interpreter Contents of the first `PT_INTERP`, with the final NUL.
///
/// @param file_size Size of the file in bytes.
///
/// @return The anomalies. There are at most a few per program header, so the
/// size is bounded by the limit of 1170 entries.
pub(crate) fn find(
    header: &Header,
    segments: &[Segment],
    interpreter: Option<&[u8]>,
    file_size: u64,
) -> Vec<Anomaly> {
    let mut found = Vec::new();
    check_header(header, file_size, &mut found);
    check_sections(header, file_size, &mut found);
    check_segments(segments, file_size, &mut found);
    check_interpreter(segments, interpreter, &mut found);
    check_loads(header, segments, &mut found);
    found
}

/// @brief Tells whether a range of the file ends past its end.
///
/// @param offset Start of the range.
///
/// @param size Length of the range.
///
/// @param file_size Size of the file in bytes.
///
/// @return `true` if some byte is missing.
fn is_outside(offset: u64, size: u64, file_size: u64) -> bool {
    offset.checked_add(size).is_none_or(|end| end > file_size)
}

/// @brief Checks the fields that identify the file.
///
/// @param header The file header.
///
/// @param file_size Size of the file in bytes.
///
/// @param found Receives the anomalies.
fn check_header(header: &Header, file_size: u64, found: &mut Vec<Anomaly>) {
    if file_size < 64 {
        found.push(Anomaly::ShortHeader { file_size });
    }
    if header.ident_class() != 2 {
        found.push(Anomaly::IdentClass {
            value: header.ident_class(),
        });
    }
    if header.ident_data() != 1 {
        found.push(Anomaly::IdentData {
            value: header.ident_data(),
        });
    }
    if header.ident_version() != 1 {
        found.push(Anomaly::IdentVersion {
            value: header.ident_version(),
        });
    }
    if header.e_version != 1 {
        found.push(Anomaly::Version {
            value: header.e_version,
        });
    }
    if header.e_ehsize != 64 {
        found.push(Anomaly::HeaderSize {
            value: header.e_ehsize,
        });
    }
    if header.e_phoff < 64 {
        found.push(Anomaly::SegmentTableOverlapsHeader {
            offset: header.e_phoff,
        });
    }
}

/// @brief Checks the fields that locate the section table.
///
/// @param header The file header.
///
/// @param file_size Size of the file in bytes.
///
/// @param found Receives the anomalies.
fn check_sections(header: &Header, file_size: u64, found: &mut Vec<Anomaly>) {
    let count = header.e_shnum;
    if count == 0 {
        // The other fields describe a table that does not exist.
        found.push(Anomaly::NoSectionTable {
            offset: header.e_shoff,
        });
        return;
    }
    if header.e_shentsize != 64 {
        found.push(Anomaly::SectionEntrySize {
            value: header.e_shentsize,
        });
    }
    // The product of two 16-bit values cannot saturate.
    let size = u64::from(count).saturating_mul(u64::from(header.e_shentsize));
    if is_outside(header.e_shoff, size, file_size) {
        found.push(Anomaly::SectionTableOutsideFile {
            offset: header.e_shoff,
            size,
            file_size,
        });
    }
    // Index 0 is SHN_UNDEF: the sections have no names.
    if header.e_shstrndx >= count {
        found.push(Anomaly::SectionNameIndex {
            index: header.e_shstrndx,
            count,
        });
    }
}

/// @brief Checks each program header on its own.
///
/// @param segments The program headers.
///
/// @param file_size Size of the file in bytes.
///
/// @param found Receives the anomalies.
fn check_segments(segments: &[Segment], file_size: u64, found: &mut Vec<Anomaly>) {
    for (index, segment) in segments.iter().enumerate() {
        let kind = segment.kind();
        if kind == SegmentKind::Null {
            // The specification leaves the other fields undefined.
            continue;
        }
        if segment.p_align != 0 && !segment.p_align.is_power_of_two() {
            found.push(Anomaly::AlignmentNotPowerOfTwo {
                segment: index,
                alignment: segment.p_align,
            });
        }
        if segment.p_filesz != 0 && is_outside(segment.p_offset, segment.p_filesz, file_size) {
            found.push(Anomaly::SegmentOutsideFile {
                segment: index,
                offset: segment.p_offset,
                size: segment.p_filesz,
                file_size,
            });
        }
        if segment
            .flags()
            .contains(SegmentFlags::WRITE | SegmentFlags::EXECUTE)
        {
            found.push(Anomaly::WritableAndExecutable {
                segment: index,
                kind,
            });
        }
    }
}

/// @brief Checks the interpreter path and looks for more than one.
///
/// @param segments The program headers.
///
/// @param interpreter Contents of the first `PT_INTERP`, with the final NUL.
///
/// @param found Receives the anomalies.
fn check_interpreter(segments: &[Segment], interpreter: Option<&[u8]>, found: &mut Vec<Anomaly>) {
    if let Some((_, path)) = interpreter.and_then(<[u8]>::split_last)
        && let Some(used) = path.iter().position(|byte| *byte == 0)
    {
        found.push(Anomaly::InterpreterTruncated {
            used,
            declared: path.len(),
        });
    }
    let interpreters = segments
        .iter()
        .enumerate()
        .filter(|(_, s)| s.kind() == SegmentKind::Interp);
    found.extend(
        interpreters
            .skip(1)
            .map(|(segment, _)| Anomaly::ExtraInterpreter { segment }),
    );
}

/// @brief Checks the `PT_LOAD`s together, and what should be inside them.
///
/// @param header The file header.
///
/// @param segments The program headers.
///
/// @param found Receives the anomalies.
fn check_loads(header: &Header, segments: &[Segment], found: &mut Vec<Anomaly>) {
    let loads = || segments.iter().enumerate().filter(|(_, s)| s.is_load());
    if loads().next().is_none() {
        // Everything below would only repeat this.
        found.push(Anomaly::NoLoad);
        return;
    }

    let mut previous = 0;
    for (index, segment) in loads() {
        if segment.p_vaddr < previous {
            found.push(Anomaly::LoadOrder {
                segment: index,
                address: segment.p_vaddr,
                previous,
            });
        }
        previous = segment.p_vaddr;
        // Quadratic, with at most 1170 entries: under 700,000 comparisons.
        if let Some((other, _)) = loads()
            .take_while(|(i, _)| *i < index)
            .find(|(_, s)| overlap(s, segment))
        {
            found.push(Anomaly::LoadOverlap {
                segment: index,
                other,
            });
        }
    }

    // The last match wins, because a later mapping replaces an earlier one.
    let entry = header.e_entry;
    match loads().rfind(|(_, s)| s.contains_address(entry)) {
        None => found.push(Anomaly::EntryOutsideLoads { entry }),
        Some((segment, s)) if !s.flags().contains(SegmentFlags::EXECUTE) => {
            found.push(Anomaly::EntryNotExecutable { entry, segment });
        }
        Some(_) => {}
    }

    let (offset, size) = (header.e_phoff, header.segment_table_size());
    let loaded = loads().any(|(_, s)| {
        offset
            .checked_sub(s.p_offset)
            .and_then(|start| start.checked_add(size))
            .is_some_and(|end| end <= s.p_filesz)
    });
    if !loaded {
        found.push(Anomaly::SegmentTableNotLoaded { offset, size });
    }
}

/// @brief Tells whether two segments share an address.
///
/// @param a One segment.
///
/// @param b The other segment.
///
/// @return `true` if some byte belongs to both.
fn overlap(a: &Segment, b: &Segment) -> bool {
    // Two ranges meet if and only if one contains the start of the other.
    (b.p_memsz != 0 && a.contains_address(b.p_vaddr))
        || (a.p_memsz != 0 && b.contains_address(a.p_vaddr))
}
