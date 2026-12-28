/*
 * @file report.rs
 * @brief Compares and writes the measurements.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 0.7.0
 * @copyright Apache-2.0
 */

//! @brief Compares and writes the measurements.

use std::fmt::Write;

use serde::{Deserialize, Serialize};

use crate::measure::{Speed, Way};
use crate::program::Counts;

/// @brief How much slower than before is worth a warning, at least. Two runs of
/// one binary on a machine with other work differed by less than this.
const NOISE: f64 = 0.10;

/// @brief What each program costs. The files of the samples can change a little
/// with the compiler that makes them, and the loop is made here.
const RECORDED: [(&str, Counts); 4] = [
    ("loop", counts(30_000_004, 7, 2)),
    ("nrv2b", counts(4_916_568, 3_220, 263)),
    ("lzma", counts(11_438_616, 6_451, 293)),
    ("static-c", counts(7_968_605, 70_320, 5_050)),
];

/// @brief How much more work than recorded is an error, as a divisor of it: a
/// quarter more.
const TOLERANCE: u64 = 4;

/// @brief Writes counts in one line.
///
/// @param instructions Instructions executed.
///
/// @param decoded Instructions decoded.
///
/// @param searched Accesses that searched for their page.
///
/// @return The counts.
const fn counts(instructions: u64, decoded: u64, searched: u64) -> Counts {
    Counts {
        instructions,
        decoded,
        searched,
    }
}

/// @brief The results for one program.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Row {
    /// @brief Name of the program.
    pub load: String,
    /// @brief What it is.
    pub about: String,
    /// @brief What it costs.
    pub counts: Counts,
    /// @brief The speed of each way.
    pub speeds: Vec<(Way, Speed)>,
    /// @brief The speed of each other emulator, if they were measured.
    pub others: Vec<(String, Speed)>,
}

/// @brief All the results.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    /// @brief Name and version of this format.
    pub schema: String,
    /// @brief Name of the processor.
    pub processor: String,
    /// @brief How many times each thing was measured.
    pub rounds: usize,
    /// @brief The results.
    pub rows: Vec<Row>,
}

impl Report {
    /// @brief The value of [`Report::schema`].
    pub const SCHEMA: &'static str = "tailjump.bench/1";

    /// @brief Writes the tables.
    ///
    /// @return Markdown.
    pub fn text(&self) -> String {
        let mut text = format!(
            "Millions of instructions per second of processor time: the median of {} runs, and \
             between which values the middle half of them is. The processor is {}.\n\n\
             | Program | Emulator | Median | Middle half | Fastest |\n\
             | --- | --- | ---: | ---: | ---: |\n",
            self.rounds, self.processor
        );
        for row in &self.rows {
            let ours = row.speeds.iter();
            let ours = ours.map(|(way, speed)| (format!("`tailjump {}`", way.name()), speed));
            let others = row.others.iter().map(|(name, speed)| (name.clone(), speed));
            for (name, speed) in ours.chain(others) {
                let Speed {
                    median,
                    low,
                    high,
                    max,
                    ..
                } = speed;
                let _ = writeln!(
                    text,
                    "| `{}` | {name} | {median:.1} | {low:.1} to {high:.1} | {max:.1} |",
                    row.load
                );
            }
        }
        text.push_str(
            "\nWhat each one executes. These numbers are the same on every computer:\n\n\
             | Program | What it is | Instructions | Decoded | Searches for a page |\n\
             | --- | --- | ---: | ---: | ---: |\n",
        );
        for row in &self.rows {
            let counts = row.counts;
            let [all, decoded, searched] =
                [counts.instructions, counts.decoded, counts.searched].map(thousands);
            let (load, about) = (&row.load, &row.about);
            let _ = writeln!(
                text,
                "| `{load}` | {about} | {all} | {decoded} | {searched} |"
            );
        }
        text
    }

    /// @brief Compares the counts with the recorded ones.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(_)` A program costs more work than it did, or is not in the
    /// record. It is the same on every computer, so it is not noise.
    pub fn check(&self) -> Result<(), String> {
        let mut wrong = Vec::new();
        for row in &self.rows {
            let recorded = RECORDED.iter().find(|(name, _)| *name == row.load);
            let Some((name, recorded)) = recorded else {
                wrong.push(format!("{} is not in the record", row.load));
                continue;
            };
            let most = |count: u64| count + count / TOLERANCE;
            let found = row.counts;
            if found.decoded > most(recorded.decoded) || found.searched > most(recorded.searched) {
                wrong.push(format!("{name} costs {found:?}, and it was {recorded:?}"));
            }
        }
        if wrong.is_empty() {
            Ok(())
        } else {
            Err(wrong.join("\n"))
        }
    }

    /// @brief Finds what is slower than in another report of the same computer.
    ///
    /// @param before The other report.
    ///
    /// @return A line for each thing that is slower by more than the noise.
    pub fn slower_than(&self, before: &Self) -> Vec<String> {
        let mut lines = Vec::new();
        for row in &self.rows {
            let Some(old) = before.rows.iter().find(|old| old.load == row.load) else {
                continue;
            };
            for (way, new) in &row.speeds {
                let Some((_, old)) = old.speeds.iter().find(|(other, _)| other == way) else {
                    continue;
                };
                let noise = NOISE.max(old.spread() + new.spread());
                let lost = 1.0 - new.median / old.median;
                if lost > noise {
                    lines.push(format!(
                        "{} {}: {:.1} million instructions per second, and it was {:.1}: {:.0}% \
                         less, with a noise of {:.0}%",
                        row.load,
                        way.name(),
                        new.median,
                        old.median,
                        lost * 100.0,
                        noise * 100.0
                    ));
                }
            }
        }
        lines
    }
}

/// @brief Writes a number with a comma every three digits.
///
/// @param number The number.
///
/// @return The text.
fn thousands(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (index, digit) in digits.char_indices() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::{Report, Row, counts, thousands};
    use crate::measure::{Speed, Way};

    /// @brief Makes a report with one program.
    ///
    /// @param load Its name.
    ///
    /// @param searched Its searches.
    ///
    /// @param values The measurements of `run`.
    ///
    /// @return The report.
    fn report(load: &str, searched: u64, values: &[f64]) -> Report {
        let speed = Speed::of(values.to_vec()).expect("there are some");
        Report {
            schema: Report::SCHEMA.to_owned(),
            processor: "P".to_owned(),
            rounds: values.len(),
            rows: vec![Row {
                load: load.to_owned(),
                about: "a program".to_owned(),
                counts: counts(30_000_004, 7, searched),
                speeds: vec![(Way::Run, speed.clone())],
                others: vec![("another".to_owned(), speed)],
            }],
        }
    }

    #[test]
    fn numbers_have_commas() {
        let found = [0, 999, 1000, 1_234_567].map(thousands);
        assert_eq!(found, ["0", "999", "1,000", "1,234,567"]);
    }

    #[test]
    fn the_tables_have_every_result() {
        let text = report("loop", 3, &[10.0]).text();
        assert!(text.contains("| `loop` | `tailjump run` | 10.0 | 10.0 to 10.0 | 10.0 |"));
        assert!(text.contains("| `loop` | another | 10.0 |"), "{text}");
        assert!(text.contains("| 30,000,004 | 7 | 3 |"), "{text}");
    }

    #[test]
    fn more_work_is_an_error_and_less_is_not() {
        assert_eq!(report("loop", 0, &[1.0]).check(), Ok(()));
        let error = report("loop", 1000, &[1.0]).check();
        assert!(error.is_err_and(|error| error.starts_with("loop costs")));
        assert!(report("other", 0, &[1.0]).check().is_err());
    }

    #[test]
    fn only_what_is_slower_than_the_noise_is_told() {
        let before = report("loop", 0, &[100.0]);
        let told = |values: &[f64]| report("loop", 0, values).slower_than(&before).len();
        assert_eq!(told(&[95.0]), 0);
        assert_eq!(told(&[200.0]), 0);
        assert_eq!(told(&[80.0]), 1);
        // The runs differ too much to say it.
        assert_eq!(told(&[60.0, 80.0, 100.0]), 0);
        assert_eq!(report("x", 0, &[1.0]).slower_than(&before).len(), 0);
    }

    #[test]
    fn a_report_survives_its_file() {
        let report = report("loop", 3, &[1.5, 2.5]);
        let text = serde_json::to_string(&report).expect("it can be written");
        assert_eq!(serde_json::from_str::<Report>(&text).ok(), Some(report));
    }
}
