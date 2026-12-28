/*
 * @file table.rs
 * @brief Writes the results of the matrix as tables.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Writes the results of the matrix as tables.

use std::collections::BTreeMap;
use std::fmt::Write;

use super::evidence::{Worth, again, signals};
use super::{Cell, Upx};
use tailjump::UnpackVerdict;

/// @brief The groups of evidence, and what they need.
const ABLATIONS: [(&str, &[&str]); 6] = [
    ("nothing", &[]),
    (
        "declared: what the ELF header and `AT_ENTRY` say",
        &["declared"],
    ),
    ("start: the stack", &["start"]),
    ("memory", &["memory"]),
    ("code", &["code"]),
    ("declared and start", &["declared", "start"]),
];

/// @brief The counts of a row.
#[derive(Debug, Clone, Copy, Default)]
struct Row {
    /// @brief Samples.
    all: usize,
    /// @brief With the right entry point, and confirmed.
    start: usize,
    /// @brief With the segments of the original.
    segments: usize,
    /// @brief Whose rebuilt file does the same as the original.
    runs: usize,
    /// @brief That UPX unpacks.
    upx: usize,
}

impl Row {
    /// @brief Adds a sample.
    ///
    /// @param cell Its results.
    fn add(&mut self, cell: &Cell) {
        self.all += 1;
        self.start += usize::from(cell.start && cell.is_confirmed());
        self.segments += usize::from(cell.segments);
        self.runs += usize::from(cell.runs);
        self.upx += usize::from(matches!(cell.upx, Upx::Identical | Upx::Unpacked));
    }

    /// @brief The cells of the table, after those of the key.
    ///
    /// @return The text.
    fn text(&self) -> String {
        format!(
            "{} | {} | {} | {} | {} |",
            self.all, self.start, self.segments, self.runs, self.upx
        )
    }
}

/// @brief Groups the samples and writes a table.
///
/// @param\[in,out\] out The document.
///
/// @param cells The samples.
///
/// @param names The names of the columns of the key.
///
/// @param key The key of a sample, one text for each column.
fn grouped<const N: usize>(
    out: &mut String,
    cells: &[&Cell],
    names: [&str; N],
    key: impl Fn(&Cell) -> [String; N],
) {
    let mut rows: BTreeMap<[String; N], Row> = BTreeMap::new();
    let mut total = Row::default();
    for cell in cells {
        rows.entry(key(cell)).or_default().add(cell);
        total.add(cell);
    }
    let _ = writeln!(
        out,
        "| {} | Samples | Entry point | Segments | Runs | `upx -d` |\n|{} ---: | ---: | ---: | ---: | ---: |",
        names.join(" | "),
        " --- |".repeat(N)
    );
    for (key, row) in &rows {
        let _ = writeln!(out, "| {} | {}", key.join(" | "), row.text());
    }
    let _ = writeln!(out, "| All |{} {}\n", " |".repeat(N - 1), total.text());
}

/// @brief Writes the table of the programs that need an interpreter.
///
/// @param\[in,out\] out The document.
///
/// @param cells All the samples.
fn others(out: &mut String, cells: &[Cell]) {
    let mut rows: BTreeMap<[&str; 2], [usize; 5]> = BTreeMap::new();
    for cell in cells.iter().filter(|cell| !cell.sample.is_static()) {
        let row = rows
            .entry([cell.sample.kind, &cell.sample.version])
            .or_default();
        row[0] += 1;
        match cell.found.verdict {
            UnpackVerdict::Confirmed { .. } => row[1] += 1,
            UnpackVerdict::NothingGenerated => row[3] += 1,
            _ => row[2] += 1,
        }
        row[4] += usize::from(cell.upx == Upx::Identical);
    }
    out.push_str(
        "| Kind | UPX | Samples | Confirmed | Inconclusive | Nothing generated | `upx -d` |\n\
         | --- | --- | ---: | ---: | ---: | ---: | ---: |\n",
    );
    for ([kind, version], counts) in rows {
        let counts = counts.map(|count| count.to_string()).join(" | ");
        let _ = writeln!(out, "| {kind} | {version} | {counts} |");
    }
    out.push('\n');
}

/// @brief Writes the two tables about the evidence.
///
/// @param\[in,out\] out The document.
///
/// @param cells The static samples.
fn about_evidence(out: &mut String, cells: &[&Cell]) {
    let (all, found) = signals(cells);
    let _ = writeln!(
        out,
        "| Signal | Group | Steps of the packer, {} | Entry points, {} | Code of the program, {} |\n\
         | --- | --- | ---: | ---: | ---: |",
        all.before, all.start, all.after
    );
    for (name, (group, found)) in found {
        let _ = writeln!(
            out,
            "| `{name}` | {group} | {} | {} | {} |",
            found.before, found.start, found.after
        );
    }
    out.push_str("\n| Without | Right | Inconclusive | Wrong |\n| --- | ---: | ---: | ---: |\n");
    for (name, without) in ABLATIONS {
        let mut counts: BTreeMap<Worth, usize> = BTreeMap::new();
        for cell in cells.iter().filter(|cell| cell.start) {
            if let UnpackVerdict::Confirmed { candidate, .. } = cell.found.verdict {
                let worth = again(&cell.found.candidates, candidate, without);
                *counts.entry(worth).or_default() += 1;
            }
        }
        let count = |worth| counts.get(&worth).copied().unwrap_or_default();
        let _ = writeln!(
            out,
            "| {name} | {} | {} | {} |",
            count(Worth::Right),
            count(Worth::Unknown),
            count(Worth::Wrong)
        );
    }
    out.push('\n');
}

/// @brief Writes the table of the types of packer.
///
/// @param\[in,out\] out The document.
///
/// @param cells The static samples.
fn types(out: &mut String, cells: &[&Cell]) {
    let mut rows: BTreeMap<(&str, &str), (usize, u8)> = BTreeMap::new();
    for cell in cells {
        let kind = cell.found.packer_type.as_deref().unwrap_or("none");
        let row = rows.entry((&cell.sample.version, kind)).or_default();
        row.0 += 1;
        let layers = cell.found.layers.iter().map(|layer| layer.layer).max();
        row.1 = row.1.max(layers.unwrap_or_default());
    }
    out.push_str("| UPX | Type | Samples | Deepest layer |\n| --- | --- | ---: | ---: |\n");
    for ((version, kind), (count, deepest)) in rows {
        let _ = writeln!(out, "| {version} | {kind} | {count} | {deepest} |");
    }
}

/// @brief Writes all the tables.
///
/// @param cells The results.
///
/// @param manifest The manifest, for the samples that are not there.
///
/// @return The text, in Markdown.
pub fn document(cells: &[Cell], manifest: &str) -> String {
    let mut out = String::new();
    let state = |wanted: &str| {
        let states = manifest
            .lines()
            .filter_map(|line| line.split_whitespace().nth(1));
        states.filter(|state| *state == wanted).count()
    };
    let _ = writeln!(
        out,
        "UPX refused {} combinations of program, release and method. {} files were equal to another one, and {} libraries did not work after it packed them. None of them is here.\n",
        state("refused"),
        state("same"),
        state("broken")
    );
    let fixed: Vec<&Cell> = cells
        .iter()
        .filter(|cell| cell.sample.is_static())
        .collect();
    let (edited, untouched): (Vec<&Cell>, Vec<&Cell>) =
        fixed.iter().partition(|cell| cell.sample.edit.is_some());
    out.push_str("### As UPX made them\n\n");
    grouped(&mut out, &untouched, ["UPX", "Kind", "Method"], |cell| {
        let sample = &cell.sample;
        [
            sample.version.clone(),
            sample.kind.to_owned(),
            sample.method.clone(),
        ]
    });
    out.push_str("### Edited afterwards\n\n");
    grouped(&mut out, &edited, ["Edit"], |cell| {
        let edit = cell.sample.edit.as_deref().unwrap_or_default();
        [format!("`{edit}`")]
    });
    grouped(&mut out, &edited, ["UPX", "Kind"], |cell| {
        [cell.sample.version.clone(), cell.sample.kind.to_owned()]
    });
    out.push_str("### Dynamic programs and libraries\n\n");
    others(&mut out, cells);
    out.push_str("### What the evidence is worth\n\n");
    about_evidence(&mut out, &fixed);
    out.push_str("### The types that were reported\n\n");
    types(&mut out, &fixed);
    out
}

/// @brief Says how fast it was.
///
/// @param cells The results.
///
/// @return A line for each release and method.
pub fn speed(cells: &[Cell]) -> String {
    let mut rows: BTreeMap<(&str, &str), (u64, f64)> = BTreeMap::new();
    for cell in cells {
        let instructions = cell.found.instructions.unwrap_or_default();
        // In a short run the rest weighs more.
        if instructions > 1_000_000 {
            let key = (cell.sample.version.as_str(), cell.sample.method.as_str());
            let row = rows.entry(key).or_default();
            row.0 += instructions;
            row.1 += cell.elapsed.as_secs_f64();
        }
    }
    let mut out = String::from("version  method    instructions  millions per second\n");
    for ((version, method), (instructions, seconds)) in rows {
        #[expect(
            clippy::cast_precision_loss,
            clippy::as_conversions,
            reason = "it is far below 2^52"
        )]
        let rate = instructions as f64 / seconds / 1e6;
        let _ = writeln!(
            out,
            "{version:<8} {method:<9} {instructions:>12}  {rate:>6.1}"
        );
    }
    out
}

/// @brief Puts the tables in the document, between two comments that say which
/// command wrote them.
///
/// @param command The subcommand.
///
/// @param old The document.
///
/// @param text The tables.
///
/// @return The new document.
///
/// @retval `Err(String)` It has no place for them.
pub fn replace(command: &str, old: &str, text: &str) -> Result<String, String> {
    let mark = |place| format!("<!-- generated by cargo xtask {command} --write-doc: {place} -->");
    let (begin, end) = (mark("begin"), mark("end"));
    let (before, rest) = old
        .split_once(&begin)
        .ok_or_else(|| format!("the document has no line {begin}"))?;
    let (_, after) = rest
        .split_once(&end)
        .ok_or_else(|| format!("the document has no line {end}"))?;
    Ok(format!(
        "{before}{begin}\n\n{}\n\n{end}{after}",
        text.trim_end()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_generated_part_is_replaced() {
        let begin = "<!-- generated by cargo xtask x --write-doc: begin -->";
        let end = "<!-- generated by cargo xtask x --write-doc: end -->";
        let old = format!("before\n{begin}\nold\n{end}\nafter\n");
        let new = replace("x", &old, "new\n").expect("it has both lines");
        assert_eq!(new, format!("before\n{begin}\n\nnew\n\n{end}\nafter\n"));
        assert_eq!(replace("x", &new, "new").as_deref(), Ok(new.as_str()));
        assert!(replace("y", &new, "").is_err());
        assert!(replace("x", begin, "").is_err());
    }

    #[test]
    fn a_run_without_samples_has_all_the_tables() {
        let text = document(&[], "a.upx-3.96 refused reason\nb same x\n");
        assert!(text.starts_with("UPX refused 1 combinations"));
        assert_eq!(text.matches("\n### ").count(), 5);
    }
}
