/*
 * @file trace_seeds.rs
 * @brief Writes the seed corpus of the fuzz target `trace`.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief Writes the seed corpus of the fuzz target `trace`: every kind of record,
//! and small programs.
//!
//! Usage: `trace_seeds DIRECTORY`.

use std::process::ExitCode;

use tailjump_fuzz::seeds_main;

/// @brief A trace with every kind of record, from the tests.
const RECORDS: &str = include_str!("../../../crates/tailjump-trace/tests/suite/every_record.jsonl");

/// @brief Programs that end, loop, copy, write themselves and make calls.
const PROGRAMS: [(&str, &[u8]); 4] = [
    ("exit", b"\xb8\x3c\0\0\0\x31\xff\x0f\x05"),
    ("loop", b"\xb9\x09\0\0\0\xff\xc9\x75\xfc\xf4"),
    (
        "copy",
        b"\x48\x8d\x35\0\0\0\0\x48\x89\xe7\xb9\x10\0\0\0\xf3\xa4\xff\xe4",
    ),
    (
        "write",
        b"\xb8\x01\0\0\0\xbf\x01\0\0\0\x48\x89\xe6\xba\x40\0\0\0\x0f\x05\xeb\xe8",
    ),
];

/// @brief Writes the seeds into the directory given as the only argument.
///
/// @return Failure without that argument or if a file cannot be written.
fn main() -> ExitCode {
    let mut seeds: Vec<(String, Vec<u8>)> = PROGRAMS
        .iter()
        .map(|(name, code)| ((*name).to_owned(), code.to_vec()))
        .collect();
    seeds.push(("trace".to_owned(), RECORDS.as_bytes().to_vec()));
    // Without the first record, each other one is still a line to read.
    let first = RECORDS.lines().next().unwrap_or_default();
    for (index, line) in RECORDS.lines().enumerate().skip(1) {
        let text = format!("{first}\n{line}\n");
        seeds.push((format!("record-{index:02}"), text.into_bytes()));
    }
    seeds_main(&seeds)
}
