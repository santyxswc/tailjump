/*
 * @file finding.rs
 * @brief One fact of the report: a stable name, its values and a sentence.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief One fact of the report: a stable name, its values and a sentence.

use std::fmt;

use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};
use tailjump_elf::{Anomaly, LoadFailure, SegmentKind};

/// @brief A 64-bit value of the file, displayed and serialized as `0x…`.
///
/// Many JSON readers store numbers as floating point and silently round those
/// above 2^53. A hostile file can hold any value, so it goes in a string.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Hex(pub u64);

impl fmt::Display for Hex {
    /// @brief Writes the value in hexadecimal.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#x}", self.0)
    }
}

impl Serialize for Hex {
    /// @brief Serializes the value as a string.
    ///
    /// @param serializer Destination.
    ///
    /// @return What the serializer returns.
    ///
    /// @retval `Err(S::Error)` The serializer failed.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// @brief A value that belongs to a finding.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
#[non_exhaustive]
pub enum Value {
    /// @brief A count, an index, a small field or the size of the file.
    Number(u64),
    /// @brief A 64-bit field of the file, or an offset.
    Hex(Hex),
    /// @brief A measurement.
    Decimal(f64),
    /// @brief A name chosen by tailjump. It never holds text of the file.
    Name(String),
}

impl Value {
    /// @brief Makes a number of an index or a length.
    ///
    /// @param value The index or length.
    ///
    /// @return The value.
    pub(crate) fn index(value: usize) -> Self {
        // usize has at most 64 bits on every target of Rust.
        Self::Number(u64::try_from(value).unwrap_or(u64::MAX))
    }

    /// @brief Makes a number of a small field.
    ///
    /// @param value The field.
    ///
    /// @return The value.
    fn number(value: impl Into<u64>) -> Self {
        Self::Number(value.into())
    }

    /// @brief Makes a hexadecimal value.
    ///
    /// @param value The field.
    ///
    /// @return The value.
    pub(crate) const fn hex(value: u64) -> Self {
        Self::Hex(Hex(value))
    }
}

/// @brief One anomaly, indicator or reason.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Finding {
    /// @brief Name in `snake_case`. It is stable, so programs can compare it.
    pub kind: &'static str,
    /// @brief The values by name, in a fixed order.
    #[serde(serialize_with = "as_map")]
    pub values: Vec<(&'static str, Value)>,
    /// @brief A sentence for people. It can change between versions.
    pub message: String,
}

/// @brief Serializes pairs as an object.
///
/// @param values The pairs.
///
/// @param serializer Destination.
///
/// @return What the serializer returns.
///
/// @retval `Err(S::Error)` The serializer failed.
fn as_map<S: Serializer>(
    values: &[(&'static str, Value)],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let mut map = serializer.serialize_map(Some(values.len()))?;
    for (name, value) in values {
        map.serialize_entry(name, value)?;
    }
    map.end()
}

/// @brief Name of a segment kind in the ELF specification.
///
/// @param kind The kind.
///
/// @return The name, or the number for a kind without one.
pub(crate) fn segment_kind(kind: SegmentKind) -> String {
    let name = match kind {
        SegmentKind::Null => "PT_NULL",
        SegmentKind::Load => "PT_LOAD",
        SegmentKind::Dynamic => "PT_DYNAMIC",
        SegmentKind::Interp => "PT_INTERP",
        SegmentKind::Note => "PT_NOTE",
        SegmentKind::Phdr => "PT_PHDR",
        SegmentKind::Tls => "PT_TLS",
        SegmentKind::GnuEhFrame => "PT_GNU_EH_FRAME",
        SegmentKind::GnuStack => "PT_GNU_STACK",
        SegmentKind::GnuRelro => "PT_GNU_RELRO",
        SegmentKind::GnuProperty => "PT_GNU_PROPERTY",
        other => return format!("{:#x}", other.to_raw()),
    };
    name.to_owned()
}

impl From<&Anomaly> for Finding {
    /// @brief Describes an anomaly of the parser.
    ///
    /// @param anomaly The anomaly.
    ///
    /// @return The finding, with the message of the parser.
    #[expect(clippy::too_many_lines, reason = "one arm for each variant")]
    fn from(anomaly: &Anomaly) -> Self {
        let (kind, values) = match *anomaly {
            Anomaly::ShortHeader { file_size } => (
                "short_header",
                vec![("file_size", Value::Number(file_size))],
            ),
            Anomaly::IdentClass { value } => ("ident_class", vec![("value", Value::number(value))]),
            Anomaly::IdentData { value } => ("ident_data", vec![("value", Value::number(value))]),
            Anomaly::IdentVersion { value } => {
                ("ident_version", vec![("value", Value::number(value))])
            }
            Anomaly::Version { value } => ("version", vec![("value", Value::number(value))]),
            Anomaly::HeaderSize { value } => ("header_size", vec![("value", Value::number(value))]),
            Anomaly::SegmentTableOverlapsHeader { offset } => (
                "segment_table_overlaps_header",
                vec![("offset", Value::hex(offset))],
            ),
            Anomaly::NoSectionTable { offset } => {
                ("no_section_table", vec![("offset", Value::hex(offset))])
            }
            Anomaly::SectionEntrySize { value } => {
                ("section_entry_size", vec![("value", Value::number(value))])
            }
            Anomaly::SectionTableOutsideFile {
                offset,
                size,
                file_size,
            } => (
                "section_table_outside_file",
                vec![
                    ("offset", Value::hex(offset)),
                    ("size", Value::Number(size)),
                    ("file_size", Value::Number(file_size)),
                ],
            ),
            Anomaly::SectionNameIndex { index, count } => (
                "section_name_index",
                vec![
                    ("index", Value::number(index)),
                    ("count", Value::number(count)),
                ],
            ),
            Anomaly::AlignmentNotPowerOfTwo { segment, alignment } => (
                "alignment_not_power_of_two",
                vec![
                    ("segment", Value::index(segment)),
                    ("alignment", Value::hex(alignment)),
                ],
            ),
            Anomaly::SegmentOutsideFile {
                segment,
                offset,
                size,
                file_size,
            } => (
                "segment_outside_file",
                vec![
                    ("segment", Value::index(segment)),
                    ("offset", Value::hex(offset)),
                    ("size", Value::hex(size)),
                    ("file_size", Value::Number(file_size)),
                ],
            ),
            Anomaly::WritableAndExecutable { segment, kind } => (
                "writable_and_executable",
                vec![
                    ("segment", Value::index(segment)),
                    ("segment_kind", Value::Name(segment_kind(kind))),
                ],
            ),
            Anomaly::ExtraInterpreter { segment } => (
                "extra_interpreter",
                vec![("segment", Value::index(segment))],
            ),
            Anomaly::InterpreterTruncated { used, declared } => (
                "interpreter_truncated",
                vec![
                    ("used", Value::index(used)),
                    ("declared", Value::index(declared)),
                ],
            ),
            Anomaly::LoadOrder {
                segment,
                address,
                previous,
            } => (
                "load_order",
                vec![
                    ("segment", Value::index(segment)),
                    ("address", Value::hex(address)),
                    ("previous", Value::hex(previous)),
                ],
            ),
            Anomaly::LoadOverlap { segment, other } => (
                "load_overlap",
                vec![
                    ("segment", Value::index(segment)),
                    ("other", Value::index(other)),
                ],
            ),
            Anomaly::NoLoad => ("no_load", vec![]),
            Anomaly::EntryOutsideLoads { entry } => {
                ("entry_outside_loads", vec![("entry", Value::hex(entry))])
            }
            Anomaly::EntryNotExecutable { entry, segment } => (
                "entry_not_executable",
                vec![
                    ("entry", Value::hex(entry)),
                    ("segment", Value::index(segment)),
                ],
            ),
            Anomaly::SegmentTableNotLoaded { offset, size } => (
                "segment_table_not_loaded",
                vec![
                    ("offset", Value::hex(offset)),
                    ("size", Value::Number(size)),
                ],
            ),
            // The enum is open. A variant without a name here still reaches the
            // report through its message, and the tests fail on this name.
            _ => ("unnamed", vec![]),
        };
        Self {
            kind,
            values,
            message: anomaly.to_string(),
        }
    }
}

impl From<&LoadFailure> for Finding {
    /// @brief Describes why the kernel would kill the process.
    ///
    /// @param failure The failure that the parser predicts.
    ///
    /// @return The finding, with the message of the parser.
    fn from(failure: &LoadFailure) -> Self {
        let (kind, values) = match *failure {
            LoadFailure::EmptyImage => ("empty_image", vec![]),
            LoadFailure::ImageTooLarge { size } => {
                ("image_too_large", vec![("size", Value::hex(size))])
            }
            LoadFailure::Misaligned {
                segment,
                offset,
                address,
            } => (
                "misaligned",
                vec![
                    ("segment", Value::index(segment)),
                    ("offset", Value::hex(offset)),
                    ("address", Value::hex(address)),
                ],
            ),
            LoadFailure::OffsetTooLarge { segment, offset } => (
                "offset_too_large",
                vec![
                    ("segment", Value::index(segment)),
                    ("offset", Value::hex(offset)),
                ],
            ),
            LoadFailure::BelowMinimumAddress { segment, address } => (
                "below_minimum_address",
                vec![
                    ("segment", Value::index(segment)),
                    ("address", Value::hex(address)),
                ],
            ),
            LoadFailure::AddressAboveTaskSize { segment, address } => (
                "address_above_task_size",
                vec![
                    ("segment", Value::index(segment)),
                    ("address", Value::hex(address)),
                ],
            ),
            LoadFailure::EndAboveTaskSize {
                segment,
                address,
                size,
            } => (
                "end_above_task_size",
                vec![
                    ("segment", Value::index(segment)),
                    ("address", Value::hex(address)),
                    ("size", Value::hex(size)),
                ],
            ),
            LoadFailure::ZeroFillOutsideFile {
                segment,
                offset,
                file_size,
            } => (
                "zero_fill_outside_file",
                vec![
                    ("segment", Value::index(segment)),
                    ("offset", Value::hex(offset)),
                    ("file_size", Value::Number(file_size)),
                ],
            ),
            LoadFailure::FileSizeAboveMemorySize {
                segment,
                file_size,
                memory_size,
            } => (
                "file_size_above_memory_size",
                vec![
                    ("segment", Value::index(segment)),
                    ("segment_file_size", Value::hex(file_size)),
                    ("segment_memory_size", Value::hex(memory_size)),
                ],
            ),
            LoadFailure::EntryAboveTaskSize { entry } => {
                ("entry_above_task_size", vec![("entry", Value::hex(entry))])
            }
            // See the same arm for anomalies.
            _ => ("unnamed", vec![]),
        };
        Self {
            kind,
            values,
            message: failure.to_string(),
        }
    }
}
