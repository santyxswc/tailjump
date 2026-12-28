/*
 * @file rivals.rs
 * @brief The `compare` subcommand: judges what other tools made from the same
 *        samples.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 1.0.0
 * @copyright Apache-2.0
 */

//! @brief Judges what tailjump and other tools made from the same samples.
//!
//! `samples/compare/tools.py` gives each sample to each tool, in an image that
//! has them, and leaves the files that came out. Here all of them are compared
//! with the original in the same way, and the results with the recorded ones.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::process::Command;

use super::kinds::Kind;
use super::native::Native;
use super::{loaded, own, table};
use crate::kernel_diff::runner::WorkDir;
use crate::kernel_diff::{GUARD, permitted};
use crate::samples::packed;
use crate::workspace;

/// @brief The document with the results.
const DOCUMENT: &str = "docs/evaluation.md";
/// @brief The counts of the last recorded run.
const RECORDED: &str = "samples/compare/recorded.tsv";
/// @brief The group of the samples of the packer of this repository.
const OWN: &str = "packed by toypack";
/// @brief The groups, in the order of the tables.
const GROUPS: [&str; 8] = [
    "static, as UPX made them",
    "static, edited afterwards",
    "static, other compilers",
    "packed with another stub",
    "dynamic, as UPX made them",
    "dynamic, edited afterwards",
    "libraries",
    OWN,
];
/// @brief The tools that give a file, with their names in the tables.
const TOOLS: [(&str, &str); 6] = [
    ("tailjump", "tailjump"),
    ("upx", "`upx -d`"),
    ("upx-recovery-tool", "upx-recovery-tool"),
    ("upx-unpacker", "upx-unpacker"),
    ("qiling", "Qiling"),
    ("qiling-complete", "Qiling, completed"),
];
/// @brief The runs to the end, which give no file.
const RUNS: [(&str, &str); 2] = [
    ("qiling-run", "Qiling"),
    ("qiling-complete-run", "Qiling, completed"),
];
/// @brief How many reasons of each tool are in the document.
const REASONS: usize = 6;

/// @brief What came out of one sample with one tool.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Made {
    /// @brief The tool.
    tool: String,
    /// @brief The sample.
    sample: String,
    /// @brief What the script wrote: `identical`, `file`, `nothing`, `same` or
    /// `other`.
    state: String,
    /// @brief How long it took.
    milliseconds: u64,
    /// @brief What the tool said.
    reason: String,
}

/// @brief The counts of a tool in a group.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Tally {
    /// @brief Samples.
    all: usize,
    /// @brief That gave a file.
    file: usize,
    /// @brief Whose file starts where the original does.
    start: usize,
    /// @brief Whose file has the segments of the original.
    segments: usize,
    /// @brief Whose file does the same as the original.
    runs: usize,
    /// @brief With all of it. For a run to the end, that did the same.
    right: usize,
}

/// @brief The counts of every tool in every group.
type Tallies = BTreeMap<(String, String), Tally>;

/// @brief The results that are not right, and why.
type Wrong<'a> = Vec<(&'a Made, String)>;

/// @brief Reads a line of the results.
///
/// @param line Five fields separated by tabs.
///
/// @return The result.
///
/// @retval `Err(String)` It is something else.
fn result(line: &str) -> Result<Made, String> {
    let fields: Vec<&str> = line.split('\t').collect();
    let [tool, sample, state, milliseconds, reason] = fields[..] else {
        return Err(format!("not a result of samples/compare/tools.py: {line}"));
    };
    Ok(Made {
        tool: tool.to_owned(),
        sample: sample.to_owned(),
        state: state.to_owned(),
        milliseconds: milliseconds
            .parse()
            .map_err(|error| format!("{line}: {error}"))?,
        reason: reason.to_owned(),
    })
}

/// @brief Compares the file that a tool made with the original.
///
/// @param made The file.
///
/// @param original The original.
///
/// @param native Where they are executed, or `None` for a library.
///
/// @return Whether it starts in the same place, whether the `PT_LOAD` segments
/// are the same, and whether it does the same.
///
/// @retval `Err(String)` The original is not a program, or does not work.
fn judge(made: &[u8], original: &[u8], native: Option<&Native<'_>>) -> Result<[bool; 3], String> {
    let (header, segments) = loaded(original)?;
    let (start, same) = loaded(made).map_or((false, false), |(found, parts)| {
        (
            found.e_entry == header.e_entry && found.e_type == header.e_type,
            parts == segments,
        )
    });
    let Some(native) = native else {
        // Nobody starts a library.
        return Ok([start, same, start && same]);
    };
    let expected = native.execute(original)?;
    if expected.0 != Some(0) {
        return Err("the original does not work".to_owned());
    }
    let runs = native.execute(made).is_ok_and(|found| found == expected);
    Ok([start, same, runs])
}

/// @brief Writes what `samples/compare/tools.py` needs.
///
/// @param directory Where the samples are.
///
/// @return Nothing.
///
/// @retval `Err(String)` A program cannot be compiled, or a file written.
fn prepare(directory: &Path) -> Result<(), String> {
    let root = workspace::root()?;
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = Command::new(cargo)
        .current_dir(&root)
        .args(["build", "--release", "--quiet", "--locked"])
        .args(["-p", "tailjump-cli"])
        .status()
        .map_err(|error| format!("cannot run cargo: {error}"))?;
    if !status.success() {
        return Err("tailjump cannot be compiled".to_owned());
    }
    let target = std::env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into());
    let program = root.join(target).join("release/tailjump");
    let out = directory.join("compare");
    let explain = |error: std::io::Error| format!("{}: {error}", out.display());
    if out.exists() {
        fs::remove_dir_all(&out).map_err(explain)?;
    }
    fs::create_dir_all(out.join("toypack")).map_err(explain)?;
    fs::copy(&program, out.join("tailjump-program")).map_err(explain)?;
    let mut index = String::new();
    for (name, original, file) in own::packed(directory)? {
        fs::write(out.join("toypack").join(&name), file).map_err(explain)?;
        let _ = writeln!(index, "{name} {original}");
    }
    fs::write(out.join("toypack/INDEX"), index).map_err(explain)
}

/// @brief Finds the group and the original of each sample.
///
/// @param manifest The manifest of the samples.
///
/// @param index The one of the samples of the packer of this repository.
///
/// @return For each sample its group, and the path of its original.
fn catalogue(manifest: &str, index: &str) -> BTreeMap<String, (&'static str, String)> {
    let upx = manifest.lines().filter_map(packed).map(|sample| {
        let original = sample.original.clone();
        // UPX unpacks its own releases, and nobody else has the original.
        let original = original.unwrap_or_else(|| format!("upx-d/{}", sample.name));
        let group = Kind::of(&sample).name();
        (sample.name, (group, original))
    });
    let own = index.lines().filter_map(|line| {
        let (name, original) = line.split_once(' ')?;
        Some((name.to_owned(), (OWN, original.to_owned())))
    });
    upx.chain(own).collect()
}

/// @brief Puts a number in place of each number, so that equal reasons are
/// equal.
///
/// @param reason What a tool said.
///
/// @return The text without the values.
fn class(reason: &str) -> String {
    let mut out = String::new();
    for word in reason.split(' ') {
        let bare = word.trim_matches(|letter: char| !letter.is_alphanumeric());
        let number = bare.starts_with(|letter: char| letter.is_ascii_digit());
        if !out.is_empty() {
            out.push(' ');
        }
        if number {
            // What is around the number stays.
            out.extend(word.starts_with('(').then_some('('));
            out.push('N');
            out.extend(word.chars().last().filter(|last| ",;:".contains(*last)));
        } else if let Some((name, _)) = word.split_once("=0x") {
            out += name;
            out += "=N";
        } else {
            out += word;
        }
    }
    out.replace('|', "/")
        .trim_end_matches([';', ' '])
        .to_owned()
}

/// @brief Writes the table of the right ones, a column for each tool.
///
/// @param\[in,out\] out The document.
///
/// @param tallies The counts.
///
/// @param tools The tools.
fn by_group(out: &mut String, tallies: &Tallies, tools: &[(&str, &str)]) {
    let names: Vec<&str> = tools.iter().map(|(_, name)| *name).collect();
    let _ = writeln!(
        out,
        "| Packed programs | Samples | {} |\n| --- | ---: |{}",
        names.join(" | "),
        " ---: |".repeat(tools.len())
    );
    let mut total = vec![0; tools.len() + 1];
    for group in GROUPS {
        let of = |tool: &str| {
            let key = (tool.to_owned(), group.to_owned());
            tallies.get(&key).copied().unwrap_or_default()
        };
        let mut row = vec![tools.first().map_or(0, |(tool, _)| of(tool).all)];
        row.extend(tools.iter().map(|(tool, _)| of(tool).right));
        if row[0] == 0 {
            continue;
        }
        for (total, count) in total.iter_mut().zip(&row) {
            *total += count;
        }
        let _ = writeln!(out, "| {group} | {} |", join(&row));
    }
    let _ = writeln!(out, "| All | {} |\n", join(&total));
}

/// @brief Writes numbers as the cells of a table.
///
/// @param numbers The numbers.
///
/// @return The text, without the first and the last separator.
fn join(numbers: &[usize]) -> String {
    let texts: Vec<String> = numbers.iter().map(ToString::to_string).collect();
    texts.join(" | ")
}

/// @brief Writes all the tables.
///
/// @param results What came out of every sample.
///
/// @param tallies The counts.
///
/// @param wrong Why each result that is not right is not.
///
/// @return The text, in Markdown.
fn document(results: &[Made], tallies: &Tallies, wrong: &[(&Made, String)]) -> String {
    let mut out = String::from("### Right in everything\n\n");
    by_group(&mut out, tallies, &TOOLS);
    out.push_str(
        "### What each tool gives\n\n\
         | Tool | Samples | A file | Entry point | Segments | Runs | Right in everything | Milliseconds |\n\
         | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n",
    );
    for (tool, name) in TOOLS {
        let mut sum = Tally::default();
        for (_, tally) in tallies.iter().filter(|((of, _), _)| of == tool) {
            sum.all += tally.all;
            sum.file += tally.file;
            sum.start += tally.start;
            sum.segments += tally.segments;
            sum.runs += tally.runs;
            sum.right += tally.right;
        }
        let mut times: Vec<u64> = results
            .iter()
            .filter(|result| result.tool == tool && result.state != "nothing")
            .map(|result| result.milliseconds)
            .collect();
        times.sort_unstable();
        let row = [
            sum.all,
            sum.file,
            sum.start,
            sum.segments,
            sum.runs,
            sum.right,
        ];
        let median = times.get(times.len() / 2).copied().unwrap_or_default();
        let _ = writeln!(out, "| {name} | {} | {median} |", join(&row));
    }
    out.push_str("\n### Run to the end in Qiling, with the result of the original\n\n");
    by_group(&mut out, tallies, &RUNS);
    out.push_str("### Why not\n\n| Tool | What happened | Samples | For example |\n| --- | --- | ---: | --- |\n");
    for (tool, name) in TOOLS.iter().chain(&RUNS) {
        let mut classes: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        for (result, reason) in wrong.iter().filter(|(result, _)| result.tool == *tool) {
            // Where each run ended is only noise here, and so is the name.
            let reason = reason.replace(&format!("{}: ", result.sample), "");
            let reason = reason.split(". The run ended").next().unwrap_or_default();
            let samples = classes.entry(class(reason)).or_default();
            samples.push(&result.sample);
        }
        let mut classes: Vec<_> = classes.into_iter().collect();
        classes.sort_by_key(|(_, samples)| std::cmp::Reverse(samples.len()));
        let name = if RUNS.iter().any(|(run, _)| run == tool) {
            format!("{name}, to the end")
        } else {
            (*name).to_owned()
        };
        for (reason, samples) in classes.iter().take(REASONS) {
            let example = samples.first().copied().unwrap_or_default();
            let count = samples.len();
            let _ = writeln!(out, "| {name} | {reason} | {count} | `{example}` |");
        }
        let rest: usize = classes.iter().skip(REASONS).map(|(_, all)| all.len()).sum();
        if rest > 0 {
            let _ = writeln!(out, "| {name} | other reasons | {rest} | |");
        }
    }
    out
}

/// @brief Writes the table of the rules of YARA.
///
/// @param text Lines with a sample, a rule and whether it matches the original,
/// the packed file and the unpacked one, separated by tabs.
///
/// @return The text, in Markdown.
///
/// @retval `Err(String)` A line is something else, or a rule does not do what it
/// is for.
fn rules(text: &str) -> Result<String, String> {
    let mut out = String::from(
        "### The same rules before and after\n\n\
         | Sample | Rule | Original | Packed | Unpacked |\n| --- | --- | --- | --- | --- |\n",
    );
    let mut counts = [0; 4];
    for line in text.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [sample, rule, original, packed, unpacked] = fields[..] else {
            return Err(format!("not a result of the rules: {line}"));
        };
        let _ = writeln!(
            out,
            "| `{sample}` | `{rule}` | {original} | {packed} | {unpacked} |"
        );
        counts[0] += 1;
        for (count, found) in counts[1..].iter_mut().zip([original, packed, unpacked]) {
            *count += usize::from(found == "yes");
        }
        // The rule about the packer is there to show the opposite.
        if original == "yes" && unpacked != "yes" {
            return Err(format!(
                "{rule} matches the original of {sample} and not the unpacked file"
            ));
        }
    }
    if counts[0] == 0 {
        return Err("there are no results of the rules".to_owned());
    }
    let _ = writeln!(
        out,
        "| All, {} | | {} | {} | {} |",
        counts[0], counts[1], counts[2], counts[3]
    );
    Ok(out)
}

/// @brief Writes the counts as they are recorded.
///
/// @param tallies The counts.
///
/// @return A line for each tool and group.
fn recording(tallies: &Tallies) -> String {
    let mut out = String::from("# tool\tgroup\tsamples\tfile\tentry\tsegments\truns\tright\n");
    for ((tool, group), tally) in tallies {
        let row = [
            tally.all,
            tally.file,
            tally.start,
            tally.segments,
            tally.runs,
            tally.right,
        ];
        let row = join(&row).replace(" | ", "\t");
        let _ = writeln!(out, "{tool}\t{group}\t{row}");
    }
    out
}

/// @brief Compares the counts with the recorded ones.
///
/// @param recorded The file.
///
/// @param found The counts, written in the same way.
///
/// @return What is different, a line of each. The second list has what makes the
/// run fail: tailjump has fewer samples, or fewer that are right.
fn changes(recorded: &str, found: &str) -> (Vec<String>, Vec<String>) {
    let rows = |text: &str| -> BTreeMap<String, Vec<usize>> {
        let lines = text.lines().filter(|line| !line.starts_with('#'));
        lines
            .filter_map(|line| {
                let mut fields = line.split('\t');
                let name = format!("{}, {}", fields.next()?, fields.next()?);
                Some((
                    name,
                    fields.filter_map(|field| field.parse().ok()).collect(),
                ))
            })
            .collect()
    };
    let (recorded, found) = (rows(recorded), rows(found));
    let names: BTreeSet<&String> = recorded.keys().chain(found.keys()).collect();
    let (mut different, mut worse) = (Vec::new(), Vec::new());
    for name in names {
        let of = |rows: &BTreeMap<String, Vec<usize>>| rows.get(name).cloned().unwrap_or_default();
        let (before, now) = (of(&recorded), of(&found));
        if before == now {
            continue;
        }
        different.push(format!(
            "{name}: {before:?} is recorded, and now it is {now:?}"
        ));
        let lost = |place: usize| now.get(place) < before.get(place);
        if name.starts_with("tailjump, ") && (lost(0) || lost(5)) {
            worse.push(name.clone());
        }
    }
    (different, worse)
}

/// @brief Judges every result.
///
/// @param results What the script wrote.
///
/// @param directory Where the samples are.
///
/// @return The counts, and why each one that is not right is not.
///
/// @retval `Err(String)` A file is missing, or a sample is not known.
fn count<'a>(results: &'a [Made], directory: &Path) -> Result<(Tallies, Wrong<'a>), String> {
    let read = |path: &Path| fs::read(path).map_err(|error| format!("{}: {error}", path.display()));
    let text = |name: &str| {
        let bytes = read(&directory.join(name))?;
        Ok::<_, String>(String::from_utf8_lossy(&bytes).into_owned())
    };
    let catalogue = catalogue(&text("MANIFEST")?, &text("compare/toypack/INDEX")?);
    let work = WorkDir::create()?;
    let native = Native {
        work: &work,
        linkers: &directory.join("linkers"),
    };
    let mut tallies = Tallies::new();
    let mut wrong = Vec::new();
    for result in results {
        let sample = &result.sample;
        let known = catalogue.get(sample);
        let (group, original) = known.ok_or_else(|| format!("{sample} is not in the manifest"))?;
        let key = (result.tool.clone(), (*group).to_owned());
        let tally = tallies.entry(key).or_default();
        tally.all += 1;
        let facts = match result.state.as_str() {
            "identical" => [true; 3],
            "same" => {
                tally.right += 1;
                continue;
            }
            "file" => {
                let made = read(&directory.join("compare").join(&result.tool).join(sample))?;
                let original = read(&directory.join(original))?;
                let native = (*group != Kind::Library.name()).then_some(&native);
                judge(&made, &original, native).map_err(|error| format!("{sample}: {error}"))?
            }
            _ => {
                wrong.push((result, result.reason.clone()));
                continue;
            }
        };
        tally.file += 1;
        let counts = [&mut tally.start, &mut tally.segments, &mut tally.runs];
        for (count, fact) in counts.into_iter().zip(facts) {
            *count += usize::from(fact);
        }
        if facts == [true; 3] {
            tally.right += 1;
        } else {
            let names = [
                "another entry point",
                "other segments",
                "it does something else",
            ];
            let missing: Vec<&str> = names
                .iter()
                .zip(facts)
                .filter(|(_, fact)| !fact)
                .map(|(name, _)| *name)
                .collect();
            wrong.push((result, format!("a wrong file: {}", missing.join(", "))));
        }
    }
    Ok((tallies, wrong))
}

/// @brief Runs the subcommand.
///
/// @param args The arguments after its name.
///
/// @return Nothing.
///
/// @retval `Err(String)` The arguments are wrong, it is not allowed to run here,
/// or tailjump is worse than in the recorded run.
pub fn run(args: &[String]) -> Result<(), String> {
    let first = args.iter().filter(|arg| *arg != "--prepare");
    let rest: Vec<String> = first.cloned().collect();
    let (directory, write) = super::options(&rest)?;
    let directory = Path::new(&directory);
    if rest.len() != args.len() {
        return prepare(directory);
    }
    let status = fs::read_to_string("/proc/self/status");
    let status = status.map_err(|error| format!("/proc/self/status: {error}"))?;
    let guard = std::env::var(GUARD).ok();
    permitted(guard.as_deref(), &status, "compare")?;

    let read = |name: &str| {
        let path = directory.join("compare").join(name);
        fs::read_to_string(&path)
            .map_err(|error| format!("{}: {error}: run samples/compare/run.sh", path.display()))
    };
    let results: Vec<Made> = read("RESULTS")?
        .lines()
        .map(result)
        .collect::<Result<_, _>>()?;
    let (tallies, wrong) = count(&results, directory)?;
    let text = document(&results, &tallies, &wrong);
    let rules = rules(&read("RULES")?)?;
    println!("{text}\n{rules}");
    for (result, reason) in wrong.iter().filter(|(result, _)| result.tool == "tailjump") {
        println!("NOT RIGHT {}: {reason}", result.sample);
    }
    let found = recording(&tallies);
    let recorded = fs::read_to_string(RECORDED).unwrap_or_default();
    let (different, worse) = changes(&recorded, &found);
    for line in &different {
        println!("::warning::{line}");
    }
    if write {
        let explain = |error| format!("{DOCUMENT}: {error}");
        let old = fs::read_to_string(DOCUMENT).map_err(explain)?;
        let new = table::replace("compare", &old, &format!("{text}\n{rules}"))?;
        fs::write(DOCUMENT, new).map_err(explain)?;
        return fs::write(RECORDED, found).map_err(|error| format!("{RECORDED}: {error}"));
    }
    if worse.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "tailjump is worse than recorded: {}",
            worse.join("; ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_result_has_five_fields() {
        let found = result("upx\ta.upx-3.96\tnothing\t12\tno").expect("it is one");
        assert_eq!(found.milliseconds, 12);
        assert_eq!((found.tool.as_str(), found.reason.as_str()), ("upx", "no"));
        assert!(result("upx\ta\tnothing\tx\tno").is_err());
        assert!(result("upx\ta").is_err());
    }

    #[test]
    fn reasons_that_only_differ_in_numbers_are_one() {
        assert_eq!(class("bad byte at 0x8b7e"), "bad byte at N");
        assert_eq!(class("(48399 bytes) in a|b"), "(N bytes) in a/b");
        assert_eq!(class("code 1; x = 0x3(3) no"), "code N; x = N no");
        assert_eq!(class("code 1; fp=0x7ffd"), "code N; fp=N");
        assert_eq!(class("repaired; "), "repaired");
    }

    #[test]
    fn every_kind_has_a_group() {
        let manifest = "hello-asm.upx-5.3.1 packed x\nlibrary.upx-5.3.1 packed x\n\
                        hello-static.upx-5.3.1+all restubbed x\nupx-3.96 packed x\n";
        let found = catalogue(manifest, "a.toypack-1 a\n");
        assert_eq!(found.len(), 5);
        assert!(found.values().all(|(group, _)| GROUPS.contains(group)));
        assert_eq!(found["upx-3.96"].1, "upx-d/upx-3.96");
        assert_eq!(found["a.toypack-1"], (OWN, "a".to_owned()));
    }

    #[test]
    fn only_a_worse_tailjump_fails() {
        let row =
            |tool: &str, all, right| format!("{tool}\tlibraries\t{all}\t9\t9\t9\t9\t{right}\n");
        let recorded = row("tailjump", 10, 9) + &row("upx", 10, 9);
        assert_eq!(changes(&recorded, &recorded), (Vec::new(), Vec::new()));
        let (different, worse) =
            changes(&recorded, &(row("tailjump", 10, 10) + &row("upx", 10, 1)));
        assert_eq!((different.len(), worse.len()), (2, 0));
        for found in [row("tailjump", 10, 8), row("tailjump", 9, 9), String::new()] {
            assert_eq!(changes(&recorded, &found).1, ["tailjump, libraries"]);
        }
    }

    #[test]
    fn a_rule_that_misses_the_unpacked_file_is_an_error() {
        let text = rules("a\tr\tyes\tno\tyes\nb\tp\tno\tyes\tno\n").expect("both are right");
        assert!(text.contains("| All, 2 | | 1 | 1 | 1 |"), "{text}");
        assert!(rules("a\tr\tyes\tno\tno\n").is_err());
        assert!(rules("a\tr\n").is_err());
        assert!(rules("").is_err());
    }

    #[test]
    fn the_tables_have_every_tool() {
        let one = result("tailjump\ta\tidentical\t7\t").expect("a result");
        let bad = result("qiling-run\ta\tother\t7\tcode 1; no").expect("a result");
        let mut tallies = Tallies::new();
        let tally = Tally {
            all: 1,
            file: 1,
            start: 1,
            segments: 1,
            runs: 1,
            right: 1,
        };
        tallies.insert(("tailjump".to_owned(), OWN.to_owned()), tally);
        let results = [one, bad];
        let wrong = [(&results[1], results[1].reason.clone())];
        let text = document(&results, &tallies, &wrong);
        assert!(text.contains("| packed by toypack | 1 | 1 | 0 | 0 | 0 | 0 | 0 |"));
        assert!(text.contains("| tailjump | 1 | 1 | 1 | 1 | 1 | 1 | 7 |"));
        assert!(text.contains("| Qiling, to the end | code N; no | 1 | `a` |"));
        assert!(recording(&tallies).ends_with("\t1\t1\t1\t1\t1\t1\n"));
    }
}
