/*
 * @file redpills.rs
 * @brief The `redpills` subcommand: which techniques find the emulator.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

//! @brief Runs the programs of `samples/redpills` on this processor and in the
//! emulator, and compares what they say with what is recorded.
//!
//! Each one uses a technique with which hostile programs find out that they are
//! analysed. It says `real` or `emulated`. A result that changes fails, also if
//! it is for the better: the table of `docs/anti-emulation.md` has to be true.

use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::process::Command;

use tailjump::{Outcome, Run, RunOptions, run as emulate};

use crate::kernel_diff::{GUARD, permitted};
use crate::matrix::replace;

mod rows;

use rows::{ROWS, Row};

/// @brief The document with the results.
const DOCUMENT: &str = "docs/anti-emulation.md";

/// @brief The program that a virtual machine makes say `emulated`, with reason.
const HYPERVISOR: &str = "hypervisor";

/// @brief What a program found out in the emulator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// @brief It says that the machine is real.
    Unnoticed,
    /// @brief It says that it is emulated.
    Noticed,
    /// @brief It did not get to say anything: a signal ended it, or the
    /// emulator stopped.
    Stopped,
}

/// @brief What was measured of a program.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Measured {
    /// @brief What it says on this processor.
    native: String,
    /// @brief What happened in the emulator.
    emulated: String,
    /// @brief What that means.
    verdict: Verdict,
}

/// @brief Runs a program on this processor.
///
/// @param path Its path.
///
/// @return What it says.
///
/// @retval `Err(String)` It cannot be executed, or could not test anything.
fn native(path: &Path) -> Result<String, String> {
    // The variables that every session has.
    let output = Command::new(path)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", "/tmp")
        .output()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    match output.status.code() {
        Some(0 | 1) if !text.is_empty() => Ok(text),
        _ => Err(format!("{}: {text} {}", path.display(), output.status)),
    }
}

/// @brief Says in a few words how a run ended, and what the program found out.
///
/// @param run The run.
///
/// @return The text and the verdict.
fn judge(run: &Run) -> (String, Verdict) {
    let output: String = run.output.iter().map(|it| it.data.to_string()).collect();
    let said = output.trim_end_matches("\\n").trim_end_matches("\\x0a");
    match &run.outcome {
        Outcome::Exited { code: 0 } if said == "real" => (said.to_owned(), Verdict::Unnoticed),
        Outcome::Exited { code: 1 } => (said.to_owned(), Verdict::Noticed),
        Outcome::Exited { code } => (format!("exit code {code}: {said}"), Verdict::Stopped),
        Outcome::Killed { signal, .. } => (format!("killed by `{signal}`"), Verdict::Stopped),
        Outcome::UnsupportedInstruction { mnemonic, .. } => {
            (format!("the run stops at `{mnemonic}`"), Verdict::Stopped)
        }
        Outcome::Limit { limit } => {
            let limit = format!("{limit:?}").to_lowercase();
            (
                format!("the run stops at the limit of {limit}"),
                Verdict::Stopped,
            )
        }
        other => (format!("{other:?}"), Verdict::Stopped),
    }
}

/// @brief Counts the rows with a verdict.
///
/// @param rows The rows and what was measured.
///
/// @param verdict The verdict.
///
/// @return How many there are.
fn count(rows: &[(&Row, Measured)], verdict: Verdict) -> usize {
    let same = rows.iter().filter(|(_, it)| it.verdict == verdict);
    same.count()
}

/// @brief Writes the table.
///
/// @param rows The rows and what was measured.
///
/// @return The text, in Markdown.
fn document(rows: &[(&Row, Measured)]) -> String {
    let mut out = format!(
        "{} techniques. {} do not find the emulator, {} do, and {} end the run before the program can say anything.\n\n\
         | Program | Technique | ATT&CK | Real processor | Emulator | Result |\n\
         | --- | --- | --- | --- | --- | --- |\n",
        rows.len(),
        count(rows, Verdict::Unnoticed),
        count(rows, Verdict::Noticed),
        count(rows, Verdict::Stopped)
    );
    for (row, measured) in rows {
        let result = match measured.verdict {
            Verdict::Unnoticed => "not detected",
            Verdict::Noticed => "**detected**",
            Verdict::Stopped => "**stops**",
        };
        // What a virtual machine says would change the document.
        let native = if row.name == HYPERVISOR {
            "real, unless it is a virtual machine"
        } else {
            &measured.native
        };
        let _ = writeln!(
            out,
            "| [`{0}`](../samples/redpills/{0}.c) | {1} | {2} | {native} | {3} | {result} |",
            row.name, row.technique, row.attack, measured.emulated
        );
    }
    out.push_str("\n### What closing each gap would cost\n\n| Program | Cost |\n| --- | --- |\n");
    for (row, _) in rows
        .iter()
        .filter(|(_, it)| it.verdict != Verdict::Unnoticed)
    {
        let _ = writeln!(out, "| `{}` | {} |", row.name, row.note);
    }
    out
}

/// @brief Lists what is not as it is recorded.
///
/// @param row The row.
///
/// @param measured What was measured.
///
/// @param virtual_machine Whether this is one.
///
/// @return A sentence for each thing.
fn differences(row: &Row, measured: &Measured, virtual_machine: bool) -> Vec<String> {
    let mut found = Vec::new();
    let excused = row.name == HYPERVISOR && virtual_machine;
    if measured.native != "real" && !excused {
        found.push(format!(
            "{}: a real processor says {}",
            row.name, measured.native
        ));
    }
    if measured.verdict != row.recorded {
        found.push(format!(
            "{}: the recorded result is {:?}, and now it is {:?}: {}",
            row.name, row.recorded, measured.verdict, measured.emulated
        ));
    }
    found
}

/// @brief Runs the subcommand.
///
/// @param args The arguments after its name.
///
/// @return Nothing.
///
/// @retval `Err(String)` The arguments are wrong, it is not allowed to run here,
/// or a result is not the recorded one.
pub fn run(args: &[String]) -> Result<(), String> {
    let write = match args {
        [] => false,
        [option] if option == "--write-doc" => true,
        _ => return Err("redpills only takes --write-doc".to_owned()),
    };
    let read = |path: &str| fs::read_to_string(path).map_err(|error| format!("{path}: {error}"));
    let guard = std::env::var(GUARD).ok();
    permitted(guard.as_deref(), &read("/proc/self/status")?, "redpills")?;
    let processor = read("/proc/cpuinfo")?;
    let virtual_machine = processor.contains(" hypervisor");
    let name = processor
        .lines()
        .find(|line| line.starts_with("model name"));
    let kind = if virtual_machine {
        "a virtual machine"
    } else {
        "no virtual machine"
    };
    println!("{}, {kind}\n", name.unwrap_or("model name: unknown"));

    let directory = Path::new("samples/out/redpills");
    let mut rows = Vec::new();
    let mut wrong = Vec::new();
    for row in &ROWS {
        let path = directory.join(row.name);
        let file = fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        let result = emulate(&file, &RunOptions::default());
        let result = result.map_err(|error| format!("{}: {error}", row.name))?;
        let (emulated, verdict) = judge(&result);
        let measured = Measured {
            native: native(&path)?,
            emulated,
            verdict,
        };
        wrong.extend(differences(row, &measured, virtual_machine));
        rows.push((row, measured));
    }
    let built = fs::read_dir(directory).map_err(|error| format!("{error}"))?;
    if built.count() != ROWS.len() {
        wrong.push("a program of samples/redpills has no row".to_owned());
    }
    let text = document(&rows);
    println!("{text}");
    if write {
        let new = replace("redpills", &read(DOCUMENT)?, &text)?;
        fs::write(DOCUMENT, new).map_err(|error| format!("{DOCUMENT}: {error}"))?;
    }
    if wrong.is_empty() {
        Ok(())
    } else {
        Err(wrong.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// @brief What a row could give.
    fn measured(native: &str, verdict: Verdict) -> Measured {
        Measured {
            native: native.to_owned(),
            emulated: "real".to_owned(),
            verdict,
        }
    }

    #[test]
    fn every_change_of_a_result_is_seen() {
        let row = ROWS.iter().find(|row| row.recorded == Verdict::Unnoticed);
        let row = row.expect("there is one");
        let found = |native, verdict| differences(row, &measured(native, verdict), true).len();
        assert_eq!(found("real", Verdict::Unnoticed), 0);
        assert_eq!(found("real", Verdict::Noticed), 1);
        assert_eq!(found("emulated: x", Verdict::Stopped), 2);
        let row = ROWS.iter().find(|row| row.name == HYPERVISOR);
        let row = row.expect("it is there");
        let said = measured("emulated: x", row.recorded);
        assert_eq!(differences(row, &said, true).len(), 0);
        assert_eq!(differences(row, &said, false).len(), 1);
    }

    #[test]
    fn the_table_has_a_line_for_each_row_and_the_cost_of_each_gap() {
        let rows: Vec<_> = ROWS
            .iter()
            .map(|row| (row, measured("real", row.recorded)))
            .collect();
        let text = document(&rows);
        let gaps = ROWS.len() - count(&rows, Verdict::Unnoticed);
        assert_eq!(text.matches("\n| ").count(), ROWS.len() + gaps + 4);
    }

    #[test]
    fn a_gap_says_what_it_costs() {
        assert!(ROWS.len() >= 15);
        for row in &ROWS {
            let gap = row.recorded != Verdict::Unnoticed;
            assert_eq!(row.note.is_empty(), !gap, "{}", row.name);
        }
    }

    #[test]
    fn a_run_is_judged_by_what_the_program_says() {
        let judged = |code: &[u8]| {
            let raw = Some(tailjump::RawCode::default());
            let options = RunOptions {
                raw,
                ..RunOptions::default()
            };
            judge(&emulate(code, &options).expect("it starts")).1
        };
        // exit(1), exit(2) and int3.
        assert_eq!(
            judged(b"\x6a\x3c\x58\x6a\x01\x5f\x0f\x05"),
            Verdict::Noticed
        );
        assert_eq!(
            judged(b"\x6a\x3c\x58\x6a\x02\x5f\x0f\x05"),
            Verdict::Stopped
        );
        assert_eq!(judged(b"\xcc"), Verdict::Stopped);
    }
}
