/*
 * @file kinds.rs
 * @brief The kinds of packed programs, and how many of each one have to be right.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

//! @brief The kinds of packed programs, how many of each one have to be right,
//! and the tables of those that are not the static ones of C.

use std::collections::BTreeMap;
use std::fmt::Write;

use tailjump::UnpackVerdict;

use super::table::grouped;
use super::{Cell, Upx};
use crate::samples::Sample;

/// @brief A kind of packed program. Each sample is of one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// @brief Static, in C with musl, or UPX itself, as a release of UPX made it.
    Untouched,
    /// @brief The same, edited afterwards.
    Edited,
    /// @brief Static, with another C library or in another language.
    Toolchain,
    /// @brief Packed by a UPX that has another stub.
    Stub,
    /// @brief Dynamic, as a release of UPX made it.
    Dynamic,
    /// @brief The same, edited afterwards.
    DynamicEdited,
    /// @brief A shared library.
    Library,
}

/// @brief What the last recorded run gave for each kind: its name, the fewest
/// samples for the run to mean something, and how many of 1000 were right in
/// everything. A change that makes it worse fails, and one that changes what is
/// measured has to say so in `docs/unpacking.md`. Libraries are not unpacked.
const RECORDED: [(Kind, &str, usize, usize); 6] = [
    (Kind::Untouched, "static, as UPX made them", 150, 1000),
    (Kind::Edited, "static, edited afterwards", 150, 1000),
    (Kind::Toolchain, "static, other compilers", 40, 1000),
    (Kind::Stub, "packed with another stub", 60, 1000),
    (Kind::Dynamic, "dynamic, as UPX made them", 40, 1000),
    (Kind::DynamicEdited, "dynamic, edited afterwards", 40, 1000),
];

impl Cell {
    /// @brief Tells the kind of the sample.
    ///
    /// @return The kind.
    pub fn kind(&self) -> Kind {
        Kind::of(&self.sample)
    }
}

impl Kind {
    /// @brief Tells the kind of a sample.
    ///
    /// @param sample The sample.
    ///
    /// @return The kind.
    pub fn of(sample: &Sample) -> Self {
        let edited = sample.edit.is_some();
        if sample.kind == "library" {
            Self::Library
        } else if sample.stub.is_some() {
            Self::Stub
        } else if !sample.is_static() {
            if edited {
                Self::DynamicEdited
            } else {
                Self::Dynamic
            }
        } else if sample.toolchain() != "C, musl" {
            Self::Toolchain
        } else if edited {
            Self::Edited
        } else {
            Self::Untouched
        }
    }

    /// @brief Describes it for the tables.
    ///
    /// @return A few words.
    pub fn name(self) -> &'static str {
        let known = RECORDED.iter().find(|(kind, ..)| *kind == self);
        known.map_or("libraries", |(_, name, ..)| name)
    }
}

/// @brief Counts the samples of a kind.
///
/// @param cells The results.
///
/// @param kind The kind.
///
/// @return How many are right in everything, how many `upx -d` unpacks, and how
/// many there are.
fn count(cells: &[Cell], kind: Kind) -> [usize; 3] {
    let mut counts = [0; 3];
    for cell in cells.iter().filter(|cell| cell.kind() == kind) {
        counts[0] += usize::from(cell.is_right());
        counts[1] += usize::from(matches!(cell.upx, Upx::Identical | Upx::Unpacked));
        counts[2] += 1;
    }
    counts
}

/// @brief Decides whether a run is as good as the recorded one.
///
/// @param cells The results.
///
/// @return Nothing.
///
/// @retval `Err(String)` There are too few samples, or a result is worse.
pub fn verdict(cells: &[Cell]) -> Result<(), String> {
    let mut worse = Vec::new();
    for (kind, name, least, recorded) in RECORDED {
        let [right, _, all] = count(cells, kind);
        println!("{name}: {right} of {all} are right");
        if all < least {
            return Err(format!("only {all} samples, build them all: {name}"));
        }
        if right * 1000 < recorded * all {
            worse.push(format!(
                "{name}: {right} of {all} are right, and {recorded} of 1000 were"
            ));
        }
    }
    if worse.is_empty() {
        Ok(())
    } else {
        Err(worse.join("; "))
    }
}

/// @brief Writes the table with all the kinds.
///
/// @param\[in,out\] out The document.
///
/// @param cells The results.
pub fn summary(out: &mut String, cells: &[Cell]) {
    out.push_str(
        "| Packed programs | Samples | Right in everything | `upx -d` |\n\
         | --- | ---: | ---: | ---: |\n",
    );
    let mut total = [0; 3];
    for (kind, name, ..) in RECORDED {
        let counts = count(cells, kind);
        for (total, count) in total.iter_mut().zip(counts) {
            *total += count;
        }
        let [right, upx, all] = counts;
        let _ = writeln!(out, "| {name} | {all} | {right} | {upx} |");
    }
    let [right, upx, all] = total;
    let _ = writeln!(out, "| All | {all} | {right} | {upx} |\n");
}

/// @brief Writes the tables of the kinds that are not the static programs in C.
///
/// @param\[in,out\] out The document.
///
/// @param cells The results.
pub fn tables(out: &mut String, cells: &[Cell]) {
    let of = |kinds: &[Kind]| -> Vec<&Cell> {
        let cells = cells.iter();
        cells.filter(|cell| kinds.contains(&cell.kind())).collect()
    };
    out.push_str("### Other compilers\n\n");
    grouped(
        out,
        &of(&[Kind::Toolchain]),
        ["Program", "Kind", "UPX"],
        |cell| {
            let sample = &cell.sample;
            [
                sample.toolchain().to_owned(),
                sample.kind.to_owned(),
                sample.version.clone(),
            ]
        },
    );
    out.push_str("### UPX with another stub\n\n");
    grouped(
        out,
        &of(&[Kind::Stub]),
        ["Change", "Program", "Kind"],
        |cell| {
            let sample = &cell.sample;
            [
                format!("`{}`", sample.stub.as_deref().unwrap_or_default()),
                sample.toolchain().to_owned(),
                sample.kind.to_owned(),
            ]
        },
    );
    out.push_str("### Dynamic programs\n\n");
    grouped(
        out,
        &of(&[Kind::Dynamic]),
        ["UPX", "Program", "Method"],
        |cell| {
            let sample = &cell.sample;
            [
                sample.version.clone(),
                sample.toolchain().to_owned(),
                sample.method.clone(),
            ]
        },
    );
    grouped(out, &of(&[Kind::DynamicEdited]), ["Edit"], |cell| {
        let edit = cell.sample.edit.as_deref().unwrap_or_default();
        [format!("`{edit}`")]
    });
    out.push_str("### Libraries\n\n");
    libraries(out, &of(&[Kind::Library]));
}

/// @brief Writes the table of the libraries.
///
/// @param\[in,out\] out The document.
///
/// @param cells The libraries.
fn libraries(out: &mut String, cells: &[&Cell]) {
    let mut rows: BTreeMap<&str, [usize; 5]> = BTreeMap::new();
    for cell in cells {
        let row = rows.entry(&cell.sample.version).or_default();
        row[0] += 1;
        match cell.found.verdict {
            UnpackVerdict::Confirmed { .. } | UnpackVerdict::HandOff { .. } => row[1] += 1,
            UnpackVerdict::NothingGenerated => row[3] += 1,
            _ => row[2] += 1,
        }
        row[4] += usize::from(cell.upx == Upx::Identical);
    }
    out.push_str(
        "| UPX | Samples | Confirmed | Inconclusive | Nothing generated | `upx -d` |\n\
         | --- | ---: | ---: | ---: | ---: | ---: |\n",
    );
    for (version, counts) in rows {
        let counts = counts.map(|count| count.to_string()).join(" | ");
        let _ = writeln!(out, "| {version} | {counts} |");
    }
    out.push('\n');
}
