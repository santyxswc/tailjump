/*
 * @file trace.rs
 * @brief Fuzzes the reader of traces, and the traces of arbitrary programs.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief Fuzzes the reader of traces, and the traces of arbitrary programs.
//!
//! An input that starts with `{` is read as a trace. Nothing panics, and a record
//! that is accepted is the same after writing it and reading it again. Any other
//! input is a program: the trace of each level is accepted by the reader, with
//! the same hash, and does not go over its limit.

#![no_main]

use libfuzzer_sys::fuzz_target;
use tailjump::{Detail, Observation, RawCode, RunOptions, TraceOptions, run_with};
use tailjump_trace::{Reader, decode, encode};

/// @brief The largest trace of a program.
const LIMIT: u64 = 1 << 16;

/// @brief Reads a trace.
///
/// @param text The trace.
///
/// @return Its hash.
fn read(text: &str) -> String {
    let mut reader = Reader::default();
    for line in text.lines() {
        // A line that is wrong does not count.
        if let Ok(record) = reader.line(line) {
            let mut again = String::new();
            encode(&record, &mut again);
            let again = decode(&again).expect("it is a record");
            assert_eq!(again, record);
        }
    }
    reader.finish().hash.to_string()
}

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    if text.starts_with('{') {
        read(&text);
        return;
    }
    let options = RunOptions {
        raw: Some(RawCode::default()),
        max_instructions: 1000,
        max_memory: 1 << 20,
        ..RunOptions::default()
    };
    for detail in [Detail::Calls, Detail::Blocks, Detail::Instructions] {
        let mut output = Vec::new();
        let observation = Observation {
            trace: Some(TraceOptions {
                output: &mut output,
                detail,
                max_bytes: LIMIT,
            }),
            coverage: true,
            ..Observation::default()
        };
        let Ok(result) = run_with(data, &options, observation) else {
            return;
        };
        let trace = String::from_utf8(output).expect("it is text");
        let summary = result.trace.expect("it was written");
        assert!(trace.len() as u64 <= LIMIT);
        assert_eq!(read(&trace), summary.sha256);
        assert!(!trace.contains(|one: char| one != '\n' && !(' '..='~').contains(&one)));
    }
});
