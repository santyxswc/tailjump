/*
 * @file own.rs
 * @brief Measures the unpacker with the packer of this repository.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

//! @brief Measures the unpacker with the packer of this repository.
//!
//! The packed files are made here, in memory. Each one is executed on this
//! processor before it is unpacked: a sample that does not work says nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::fs;
use std::path::Path;

use tailjump::{UnpackOptions, UnpackVerdict, Unpacking, unpack};
use tailjump_elf::{FileType, parse};
use toypack::{Lies, MOST_LAYERS, Options, Stubs, pack, steps};

use super::compare;
use super::evidence::Worth;
use super::native::Native;

/// @brief The programs that are packed.
const PROGRAMS: [&str; 11] = [
    "hello-asm",
    "hello-static",
    "hello-static-pie",
    "table-static",
    "table-static-pie",
    "freestanding",
    "freestanding-pie",
    "bss-static",
    "blob-static",
    "conformance/generates",
    "conformance/generates-pie",
];

/// @brief The ones that are packed with lies: with and without a C library, at a
/// fixed address and not, and one that generates code.
const DECEIVED: [&str; 5] = [
    "hello-asm",
    "hello-static",
    "hello-static-pie",
    "freestanding-pie",
    "conformance/generates",
];

/// @brief How many samples there have to be: those without lies, and those with
/// them.
const SAMPLES: (usize, usize) = (132, 800);

/// @brief What the last recorded run gave for the samples with lies: the fewest
/// that are right, and the most that are confirmed and wrong. As in the rest of
/// the matrix, a change that makes it worse fails.
const RECORDED: (usize, usize) = (548, 60);

/// @brief How the program is left when it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Truth {
    /// @brief As UPX leaves it: its header and `AT_ENTRY` say where it starts.
    Complete,
    /// @brief Neither of them does.
    Unsigned,
    /// @brief The same, and two layers write the program.
    Split,
    /// @brief As [`Truth::Unsigned`], and the stack lacks `AT_PAGESZ`.
    Mute,
    /// @brief As [`Truth::Mute`], and the stack is a copy, somewhere else.
    Moved,
}

impl Truth {
    /// @brief All of them.
    const ALL: [Self; 5] = [
        Self::Complete,
        Self::Unsigned,
        Self::Split,
        Self::Mute,
        Self::Moved,
    ];

    /// @brief Describes it for the table.
    ///
    /// @return A few words.
    const fn name(self) -> &'static str {
        match self {
            Self::Complete => "as UPX leaves it",
            Self::Unsigned => "without header and `AT_ENTRY`",
            Self::Split => "the same, written by two layers",
            Self::Mute => "without header, `AT_ENTRY` and `AT_PAGESZ`",
            Self::Moved => "the same, with its stack moved",
        }
    }
}

/// @brief The results of a program packed in one way.
#[derive(Debug)]
pub struct OwnCell {
    /// @brief Name of the program.
    pub program: &'static str,
    /// @brief `static` or `static-pie`.
    pub kind: &'static str,
    /// @brief How it was packed.
    pub options: Options,
    /// @brief What the verdict is worth.
    pub worth: Worth,
    /// @brief The `PT_LOAD` segments of the rebuilt file are those of the
    /// original.
    pub segments: bool,
    /// @brief The rebuilt file does the same as the original.
    pub runs: bool,
    /// @brief What was found.
    pub found: Unpacking,
}

impl OwnCell {
    /// @brief Tells how the program was left.
    ///
    /// @return The way.
    pub const fn truth(&self) -> Truth {
        let options = &self.options;
        if options.move_stack {
            return Truth::Moved;
        }
        match (options.wipe_header, options.split, options.no_page_size) {
            (false, ..) => Truth::Complete,
            (true, true, _) => Truth::Split,
            (true, _, true) => Truth::Mute,
            (true, ..) => Truth::Unsigned,
        }
    }

    /// @brief Tells whether everything is right.
    ///
    /// @return `true` if it is.
    pub fn is_right(&self) -> bool {
        self.worth == Worth::Right && self.segments && self.runs
    }

    /// @brief Explains the result.
    ///
    /// @return One line.
    pub fn text(&self) -> String {
        format!(
            "{} {:?}: {:?}, segments {}, runs {}. {:?}, {:?}, {}",
            self.program,
            self.options,
            self.worth,
            self.segments,
            self.runs,
            self.found.verdict,
            self.found.outcome,
            self.found.no_file.as_deref().unwrap_or("there is a file")
        )
    }
}

/// @brief Lists the ways to pack without telling lies.
///
/// @return The options.
fn honest() -> Vec<Options> {
    let mut all = Vec::new();
    for layers in 1..=MOST_LAYERS {
        for decoy in [false, true] {
            for separate in [false, true] {
                all.push(Options {
                    layers,
                    decoy,
                    separate,
                    ..Options::default()
                });
            }
        }
    }
    all
}

/// @brief A name for a packed file, the name of the original, and the file.
pub type Packed = (String, &'static str, Vec<u8>);

/// @brief Packs the programs without telling lies.
///
/// @param directory Where the samples are.
///
/// @return The packed files.
///
/// @retval `Err(String)` A file is missing, or it cannot be packed.
pub fn packed(directory: &Path) -> Result<Vec<Packed>, String> {
    let read = |name: &str| {
        let path = directory.join(name);
        fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))
    };
    let stubs = Stubs {
        layer: read("toypack/layer.bin")?,
        loader: read("toypack/loader.bin")?,
    };
    let mut files = Vec::new();
    for program in PROGRAMS {
        let original = read(program)?;
        for options in honest() {
            let file = pack(&stubs, &original, &options)
                .map_err(|error| format!("{program} {options:?}: {error}"))?;
            let name = format!(
                "{}.toypack-{}{}{}",
                program.replace('/', "-"),
                options.layers,
                if options.decoy { "-decoy" } else { "" },
                if options.separate { "-separate" } else { "" }
            );
            files.push((name, program, file));
        }
    }
    Ok(files)
}

/// @brief Lists every combination of lies, with what can be done to the signs of
/// the real start.
///
/// @return The options.
fn lying() -> Vec<Options> {
    let mut all = Vec::new();
    for truth in Truth::ALL {
        for bits in 0..32_u8 {
            let lies = Lies {
                header: bits & 1 != 0,
                auxv: bits & 2 != 0,
                stack: bits & 4 != 0,
                code: bits & 8 != 0,
            };
            all.push(Options {
                layers: 2,
                lies,
                farewell: bits & 16 != 0,
                wipe_header: truth != Truth::Complete,
                keep_auxv: truth != Truth::Complete,
                split: truth == Truth::Split,
                no_page_size: matches!(truth, Truth::Mute | Truth::Moved),
                move_stack: truth == Truth::Moved,
                ..Options::default()
            });
        }
    }
    all
}

/// @brief Decides what a verdict is worth.
///
/// @param found What was found.
///
/// @param entry `e_entry` of the program.
///
/// @param fixed Whether the program has a fixed address.
///
/// @return The worth. A position-independent program is somewhere, a whole
/// number of pages away from its addresses.
fn worth(found: &Unpacking, entry: u64, fixed: bool) -> Worth {
    let UnpackVerdict::Confirmed { address, .. } = found.verdict else {
        return Worth::Unknown;
    };
    let right = if fixed {
        address.0 == entry
    } else {
        address.0 & 0xfff == entry & 0xfff
    };
    if right { Worth::Right } else { Worth::Wrong }
}

/// @brief Counts what the verdicts are worth.
///
/// @param cells The results.
///
/// @return How many are right, not confirmed and wrong.
pub fn worths<'a>(cells: impl Iterator<Item = &'a OwnCell>) -> [usize; 3] {
    let mut counts = [0; 3];
    for cell in cells {
        match cell.worth {
            Worth::Right => counts[0] += 1,
            Worth::Unknown => counts[1] += 1,
            Worth::Wrong => counts[2] += 1,
        }
    }
    counts
}

/// @brief Writes the table of the programs packed without lies.
///
/// @param cells The results.
///
/// @return The text, in Markdown.
fn plain(cells: &[OwnCell]) -> String {
    let mut rows: BTreeMap<_, (Vec<&OwnCell>, u8, BTreeSet<&str>)> = BTreeMap::new();
    for cell in cells {
        let options = &cell.options;
        let row = rows
            .entry((options.layers, options.decoy, options.separate, cell.kind))
            .or_default();
        row.0.push(cell);
        let deepest = cell.found.layers.iter().map(|layer| layer.layer).max();
        row.1 = row.1.max(deepest.unwrap_or_default());
        row.2.extend(cell.found.packer_type.as_deref());
    }
    let mut out = String::from(
        "| Layers | Decoy | Pages | Kind | Samples | Entry point | Segments | Runs | Deepest layer | Type |\n\
         | ---: | --- | --- | --- | ---: | ---: | ---: | ---: | ---: | --- |\n",
    );
    let count = |cells: &[&OwnCell], right: fn(&OwnCell) -> bool| {
        cells.iter().filter(|cell| right(cell)).count()
    };
    let line = |cells: &[&OwnCell]| {
        format!(
            "{} | {} | {} | {}",
            cells.len(),
            count(cells, |cell| cell.worth == Worth::Right),
            count(cells, |cell| cell.segments),
            count(cells, |cell| cell.runs)
        )
    };
    for ((layers, decoy, separate, kind), (cells, deepest, types)) in &rows {
        let types: Vec<&str> = types.iter().copied().collect();
        let _ = writeln!(
            out,
            "| {layers} | {} | {} | {kind} | {} | {deepest} | {} |",
            if *decoy { "yes" } else { "no" },
            if *separate { "separate" } else { "shared" },
            line(cells),
            types.join(", ")
        );
    }
    let all: Vec<&OwnCell> = cells.iter().collect();
    let _ = writeln!(out, "| All | | | | {} | | |", line(&all));
    out
}

/// @brief Writes the table of the lies.
///
/// @param cells The results.
///
/// @return The text, in Markdown.
fn deceived(cells: &[OwnCell]) -> String {
    let mut out = String::from(
        "| The step that lies | How the program starts | Samples | Right | Inconclusive | Wrong |\n\
         | --- | --- | ---: | ---: | ---: | ---: |\n",
    );
    for late in [false, true] {
        for truth in Truth::ALL {
            let group = || {
                cells
                    .iter()
                    .filter(move |cell| cell.options.farewell == late && cell.truth() == truth)
            };
            let [right, unknown, wrong] = worths(group());
            let _ = writeln!(
                out,
                "| {} | {} | {} | {right} | {unknown} | {wrong} |",
                if late {
                    "after it is complete"
                } else {
                    "before it is written"
                },
                truth.name(),
                group().count()
            );
        }
    }
    let [right, unknown, wrong] = worths(cells.iter());
    let _ = writeln!(
        out,
        "| All | | {} | {right} | {unknown} | {wrong} |",
        cells.len()
    );
    out.push_str(
        "\n| Lies | Samples | Right | Inconclusive | Wrong |\n\
         | --- | ---: | ---: | ---: | ---: |\n",
    );
    let mut rows: BTreeMap<(usize, String), Vec<&OwnCell>> = BTreeMap::new();
    for cell in cells {
        let lies = cell.options.lies;
        let told = [
            (lies.header, "header"),
            (lies.auxv, "`AT_ENTRY`"),
            (lies.stack, "stack"),
            (lies.code, "code"),
        ];
        let told: Vec<&str> = told.iter().filter(|it| it.0).map(|it| it.1).collect();
        let name = if told.is_empty() {
            "none".to_owned()
        } else {
            told.join(", ")
        };
        rows.entry((told.len(), name)).or_default().push(cell);
    }
    for ((_, name), cells) in &rows {
        let [right, unknown, wrong] = worths(cells.iter().copied());
        let count = cells.len();
        let _ = writeln!(out, "| {name} | {count} | {right} | {unknown} | {wrong} |");
    }
    out
}

/// @brief Writes the tables about this packer.
///
/// @param honest The programs packed without lies.
///
/// @param lying The others.
///
/// @return The text, in Markdown.
pub fn document(honest: &[OwnCell], lying: &[OwnCell]) -> String {
    format!(
        "### Packed by toypack\n\n{}\n### Packed by toypack, with lies\n\n{}",
        plain(honest),
        deceived(lying)
    )
}

/// @brief Compares the results with the recorded ones.
///
/// @param honest The programs packed without lies.
///
/// @param lying The others.
///
/// @return Nothing.
///
/// @retval `Err(String)` They are worse, or there are not as many.
pub fn check(honest: &[OwnCell], lying: &[OwnCell]) -> Result<(), String> {
    let found = (honest.len(), lying.len());
    if found != SAMPLES {
        return Err(format!("{found:?} samples of toypack, and not {SAMPLES:?}"));
    }
    let lost = honest.iter().filter(|cell| !cell.is_right()).count();
    if lost != 0 {
        return Err(format!("{lost} samples of toypack are not right"));
    }
    let [right, _, wrong] = worths(lying.iter());
    let (least, most) = RECORDED;
    if right < least || wrong > most {
        return Err(format!(
            "with lies, {right} are right and {wrong} are wrong, and {least} and {most} are recorded"
        ));
    }
    let other = lying
        .iter()
        .find(|cell| cell.worth == Worth::Wrong && cell.truth() != Truth::Moved);
    if let Some(cell) = other {
        return Err(format!(
            "only a stack that was moved is known to deceive, and not {}",
            cell.text()
        ));
    }
    Ok(())
}

/// @brief Packs the programs, and unpacks them.
///
/// @param directory Where the samples are.
///
/// @param native Where they are executed.
///
/// @return The results of the packed programs without lies, and those of the
/// others.
///
/// @retval `Err(String)` A file is missing, or a packed program does not work.
pub fn measure(
    directory: &Path,
    native: &Native<'_>,
) -> Result<(Vec<OwnCell>, Vec<OwnCell>), String> {
    let read = |name: &str| {
        let path = directory.join(name);
        fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))
    };
    let stubs = Stubs {
        layer: read("toypack/layer.bin")?,
        loader: read("toypack/loader.bin")?,
    };
    let mut results = Vec::new();
    for (programs, ways) in [(&PROGRAMS[..], honest()), (&DECEIVED, lying())] {
        let mut cells = Vec::new();
        for program in programs {
            let original = read(program)?;
            let elf = parse(&original).map_err(|error| format!("{program}: {error}"))?;
            let entry = elf.header().e_entry;
            let fixed = elf.header().file_type() == FileType::Executable;
            let expected = native.execute(&original)?;
            for options in &ways {
                let failed = |error: String| format!("{program} {options:?}: {error}");
                let packed = pack(&stubs, &original, options);
                let packed = packed.map_err(|error| failed(error.to_string()))?;
                if expected.0 != Some(0) || native.execute(&packed)? != expected {
                    return Err(failed("the packed program does something else".to_owned()));
                }
                let steps = steps(&stubs, options);
                if !fixed && steps.iter().any(|step| step & 0xfff == entry & 0xfff) {
                    return Err(failed("a layer cannot be told from the program".to_owned()));
                }
                let found = unpack(&packed, &UnpackOptions::default());
                let found = found.map_err(|error| failed(error.to_string()))?;
                let (_, segments) = compare(&found, &original)?;
                let runs = found.file.as_ref().is_some_and(|rebuilt| {
                    native
                        .execute(&rebuilt.contents)
                        .is_ok_and(|result| result == expected)
                });
                cells.push(OwnCell {
                    program,
                    kind: if fixed { "static" } else { "static-pie" },
                    options: *options,
                    worth: worth(&found, entry, fixed),
                    segments,
                    runs,
                    found,
                });
            }
        }
        results.push(cells);
    }
    let lying = results.pop().unwrap_or_default();
    Ok((results.pop().unwrap_or_default(), lying))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_way_to_pack_is_there_once() {
        assert_eq!(honest().len(), 12);
        let lying = lying();
        assert_eq!(lying.len(), 160);
        for (index, options) in lying.iter().enumerate() {
            assert!(!lying[..index].contains(options));
        }
    }

    #[test]
    fn a_run_without_samples_has_its_tables() {
        let text = document(&[], &[]);
        assert_eq!(text.matches("### ").count(), 2);
        assert!(text.contains("| All | | 0 | 0 | 0 | 0 |"));
        assert!(check(&[], &[]).is_err());
    }
}
