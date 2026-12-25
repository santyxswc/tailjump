/*
 * @file indicators.rs
 * @brief Looks for evidence that a file may be packed.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Looks for evidence that a file may be packed.
//!
//! None of these is a conclusion. Ordinary programs show some of them, and a
//! packer can avoid all of them.

use tailjump_elf::{Elf, Segment, SegmentFlags, SegmentKind};

use crate::finding::{Finding, Value};

/// @brief Entropy from which a loadable segment is reported, in bits per byte.
///
/// Compressed and encrypted data comes close to 8, and compiled x86-64 code is
/// usually between 5 and 6.5. A short segment can stay below the threshold
/// whatever it holds: `n` bytes cannot have more than `log2(n)` bits per byte.
///
/// It is compared with the value rounded to two decimals, the one in the report.
pub const HIGH_ENTROPY: f64 = 7.2;

/// @brief The mark that UPX leaves in the files it packs.
///
/// Changing these bytes in a packed file does not stop it from running, so
/// their absence says nothing.
pub const UPX_MAGIC: [u8; 4] = *b"UPX!";

/// @brief Collects the indicators of a file.
///
/// @param file Contents of the whole file.
///
/// @param elf The parsed headers.
///
/// @param entropy Entropy of each program header, or `None` where it was not
/// measured.
///
/// @return The indicators, in a fixed order.
pub(crate) fn find(file: &[u8], elf: &Elf<'_>, entropy: &[Option<f64>]) -> Vec<Finding> {
    let mut found = Vec::new();
    let loads = || {
        elf.segments()
            .iter()
            .enumerate()
            .filter(|(_, segment)| segment.kind() == SegmentKind::Load)
    };

    if elf.header().e_shnum == 0 {
        found.push(Finding {
            kind: "no_section_table",
            values: vec![],
            message: "the file declares no sections, as packed files usually do".to_owned(),
        });
    }
    for (index, _) in loads() {
        if let Some(bits) = entropy.get(index).copied().flatten()
            && bits >= HIGH_ENTROPY
        {
            found.push(Finding {
                kind: "high_entropy",
                values: vec![
                    ("segment", Value::index(index)),
                    ("entropy", Value::Decimal(bits)),
                    ("threshold", Value::Decimal(HIGH_ENTROPY)),
                ],
                message: format!(
                    "segment {index} has {bits:.2} bits of entropy per byte, as compressed or encrypted data does"
                ),
            });
        }
    }
    for (index, segment) in loads() {
        if segment
            .flags()
            .contains(SegmentFlags::WRITE | SegmentFlags::EXECUTE)
        {
            found.push(Finding {
                kind: "writable_and_executable",
                values: vec![("segment", Value::index(index))],
                message: format!(
                    "segment {index} is writable and executable, so the program can write code there and run it"
                ),
            });
        }
    }
    if let Some(offset) = file
        .windows(UPX_MAGIC.len())
        .position(|bytes| bytes == UPX_MAGIC)
    {
        found.push(Finding {
            kind: "upx_magic",
            values: vec![(
                "offset",
                Value::hex(u64::try_from(offset).unwrap_or(u64::MAX)),
            )],
            message: format!("the bytes UPX! are in the file, first at offset {offset:#x}"),
        });
    }
    let entry = elf.header().e_entry;
    // On equal addresses this takes the later one, which is what gets mapped.
    let last = loads().max_by_key(|(_, segment)| segment.p_vaddr);
    if loads().nth(1).is_some()
        && let Some((index, _)) =
            last.filter(|(_, s): &(usize, &Segment)| s.contains_address(entry))
    {
        found.push(Finding {
            kind: "entry_in_last_segment",
            values: vec![
                ("entry", Value::hex(entry)),
                ("segment", Value::index(index)),
            ],
            message: format!(
                "the entry point {entry:#x} is in segment {index}, the loadable one with the highest address, where packers put their code"
            ),
        });
    }
    found
}
