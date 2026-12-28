/*
 * @file triage_table.rs
 * @brief Prints the measurements of docs/triage.md from the samples.
 * @details Run it after samples/build.sh, from the root of the repository:
 *          ./dev.sh cargo run --release --locked -p tailjump --example triage_table
 *          Besides what the library reports, it measures the candidates that
 *          were not used, so that the reasons can be checked again.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Prints the measurements of `docs/triage.md` from the samples.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::Write as _;
use std::path::Path;

use tailjump::{Inspection, PackingVerdict, SegmentSummary, inspect};

/// @brief Directory of the samples, from the root of the repository.
const SAMPLES: &str = "samples/out";

/// @brief The groups, in the order of the tables.
const GROUPS: [&str; 10] = [
    "packed, UPX 3.96",
    "packed, UPX 4.2.4",
    "packed, UPX 5.0.0",
    "packed, UPX 5.3.1",
    "restubbed",
    "tampered",
    "evasive",
    "plain",
    "lookalike",
    "mistaken",
];

/// @brief Something that is true or false of a file.
type Test = (&'static str, fn(&Inspection) -> bool);

/// @brief Something that is measured in a file.
type Measure = (&'static str, fn(&Inspection) -> f64);

/// @brief The signs, and then the candidates that were not used.
const TESTS: [Test; 9] = [
    ("`compressed_code`", |i| {
        has(&i.packing.evidence, "compressed_code")
    }),
    ("`reserved_memory`", |i| {
        has(&i.packing.evidence, "reserved_memory")
    }),
    ("`address_gap`", |i| has(&i.packing.evidence, "address_gap")),
    ("`no_section_table`", |i| {
        has(&i.indicators, "no_section_table")
    }),
    ("`high_entropy`", |i| has(&i.indicators, "high_entropy")),
    ("`upx_magic`", |i| has(&i.indicators, "upx_magic")),
    ("`entry_in_last_segment`", |i| {
        has(&i.indicators, "entry_in_last_segment")
    }),
    ("`writable_and_executable`", |i| {
        has(&i.indicators, "writable_and_executable")
    }),
    ("memory over twice the contents", |i| growth(i) > 2.0),
];

/// @brief The measurements behind the signs, and then those not used.
const MEASURES: [Measure; 7] = [
    ("longest compressed run (bytes)", |i| {
        real(i.packing.measured.compressed_run as u64)
    }),
    ("highest window entropy", |i| {
        i.packing.measured.code_entropy.unwrap_or_default()
    }),
    ("reserved memory (bytes)", |i| {
        real(i.packing.measured.reserved_memory.0)
    }),
    ("address gap (bytes)", |i| {
        real(i.packing.measured.address_gap.0)
    }),
    ("highest segment entropy", |i| {
        loads(i).filter_map(|s| s.entropy).fold(0.0, f64::max)
    }),
    ("memory / contents", growth),
    ("bytes outside segments", |i| {
        let end = loads(i).map(|s| s.offset.0 + s.file_size.0).max();
        real(i.file_size.saturating_sub(end.unwrap_or_default()))
    }),
];

/// @brief Tells whether a finding is in a list.
///
/// @param findings The list.
///
/// @param kind Name of the finding.
///
/// @return `true` if it is there.
fn has(findings: &[tailjump::Finding], kind: &str) -> bool {
    findings.iter().any(|finding| finding.kind == kind)
}

/// @brief The loadable segments of a file.
///
/// @param inspection The description of the file.
///
/// @return The segments.
fn loads(inspection: &Inspection) -> impl Iterator<Item = &SegmentSummary> {
    inspection.segments.iter().filter(|s| s.kind == "PT_LOAD")
}

/// @brief How many times larger the segments are in memory than in the file.
///
/// @param inspection The description of the file.
///
/// @return The ratio of the sums.
fn growth(inspection: &Inspection) -> f64 {
    let memory: u64 = loads(inspection).map(|s| s.memory_size.0).sum();
    let contents: u64 = loads(inspection).map(|s| s.file_size.0).sum();
    real(memory) / real(contents.max(1))
}

/// @brief Converts a count.
///
/// @param value The count.
///
/// @return The same value. The samples are small, so it is exact.
#[expect(clippy::cast_precision_loss, reason = "the samples are small")]
const fn real(value: u64) -> f64 {
    value as f64
}

/// @brief Gives the group of a sample.
///
/// @param name Name of the sample.
///
/// @param state Its state in the manifest.
///
/// @return One of [`GROUPS`], or `None` if there is no file.
fn group(name: &str, state: &str) -> Option<&'static str> {
    GROUPS.into_iter().find(|group| {
        *group == state
            || group.split_once(", UPX ").is_some_and(|(kind, release)| {
                kind == state && name.contains(&format!("upx-{release}"))
            })
    })
}

/// @brief Writes a table with a row for each group.
///
/// @param out Receives the table.
///
/// @param titles Titles of the columns after the group.
///
/// @param groups The descriptions of the files, by group.
///
/// @param cells Gives the cells of a group.
fn table(
    out: &mut String,
    titles: &[&str],
    groups: &BTreeMap<&str, Vec<Inspection>>,
    cells: impl Fn(&[Inspection]) -> Vec<String>,
) {
    // Writing to a String cannot fail.
    let _ = writeln!(out, "| Group | {} |", titles.join(" | "));
    let _ = writeln!(out, "| --- |{}", " ---: |".repeat(titles.len()));
    for name in GROUPS {
        if let Some(files) = groups.get(name) {
            let _ = writeln!(out, "| {name} | {} |", cells(files).join(" | "));
        }
    }
    out.push('\n');
}

/// @brief Reads the samples and prints the tables in Markdown.
///
/// @return Nothing.
///
/// @retval `Err(_)` The samples are missing or one of them is refused.
fn main() -> Result<(), Box<dyn Error>> {
    let mut groups: BTreeMap<&str, Vec<Inspection>> = BTreeMap::new();
    for line in std::fs::read_to_string(Path::new(SAMPLES).join("MANIFEST"))?.lines() {
        let mut words = line.split_whitespace();
        let (Some(name), Some(state)) = (words.next(), words.next()) else {
            continue;
        };
        if let Some(group) = group(name, state) {
            let file = std::fs::read(Path::new(SAMPLES).join(name))?;
            groups.entry(group).or_default().push(inspect(&file)?);
        }
    }

    let mut out = String::new();
    let verdicts = [
        PackingVerdict::Packed,
        PackingVerdict::Inconclusive,
        PackingVerdict::NotPacked,
    ];
    table(
        &mut out,
        &["files", "`packed`", "`inconclusive`", "`not_packed`"],
        &groups,
        |files| {
            let count = |verdict| {
                files
                    .iter()
                    .filter(|i| i.packing.verdict == verdict)
                    .count()
            };
            std::iter::once(files.len())
                .chain(verdicts.map(count))
                .map(|count| count.to_string())
                .collect()
        },
    );
    table(&mut out, &TESTS.map(|(title, _)| title), &groups, |files| {
        TESTS
            .iter()
            .map(|(_, test)| {
                format!(
                    "{}/{}",
                    files.iter().filter(|i| test(i)).count(),
                    files.len()
                )
            })
            .collect()
    });
    table(
        &mut out,
        &MEASURES.map(|(title, _)| title),
        &groups,
        |files| {
            MEASURES
                .iter()
                .map(|(_, measure)| {
                    let values: Vec<f64> = files.iter().map(measure).collect();
                    let low = values.iter().copied().fold(f64::INFINITY, f64::min);
                    let high = values.iter().copied().fold(0.0, f64::max);
                    let digits = if low.fract() == 0.0 && high.fract() == 0.0 {
                        0
                    } else {
                        2
                    };
                    format!("{low:.digits$} – {high:.digits$}")
                })
                .collect()
        },
    );
    print!("{}", out.trim_end_matches('\n'));
    println!();
    Ok(())
}
