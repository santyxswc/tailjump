/*
 * @file disassemble.rs
 * @brief Fuzzes the listing of arbitrary files, with a limit of instructions.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Fuzzes the listing of arbitrary files, with a limit of instructions.

#![no_main]

use libfuzzer_sys::fuzz_target;
use tailjump::{Line, NoListing, Program, Stop, SweepOptions};
use tailjump_fuzz::check_text;

/// @brief Instructions and undecodable bytes of each listing.
const LIMIT: u64 = 500;

/// @brief Lists a program and asserts that the lines cover each mapping without
/// holes, that nothing overlaps and that the totals are those of the lines.
///
/// @param program The program.
///
/// @param options What to disassemble.
///
/// @return Number of instructions and undecodable bytes.
fn check(program: &Program, options: &SweepOptions) -> u64 {
    let mut sweep = program.sweep(options);
    // Where the next line has to start, and where the mapping ends.
    let mut next = 0;
    let mut last = 0;
    let mut counts = [0_u64; 4];
    for line in &mut sweep {
        let (address, size) = match &line {
            Line::Mapping {
                start,
                end,
                file_size,
                ..
            } => {
                assert_eq!(next, last, "the mapping before it is not complete");
                assert!(last <= start.0 && start.0 < end.0);
                assert!(*file_size <= end.0 - start.0);
                (next, last) = (start.0, end.0);
                continue;
            }
            Line::Instruction {
                address,
                bytes,
                text,
                supported,
            } => {
                check_text(text);
                counts[0] += 1;
                counts[1] += u64::from(!supported);
                assert!((1..=15).contains(&bytes.as_bytes().len()));
                (address.0, bytes.as_bytes().len() as u64)
            }
            Line::Data { address, bytes } => {
                assert_eq!(bytes.as_bytes().len(), 1);
                counts[2] += 1;
                (address.0, 1)
            }
            Line::Skipped { address, size, .. } => {
                counts[3] += size;
                (address.0, *size)
            }
            other => panic!("a line that the target does not know: {other:?}"),
        };
        assert_eq!(address, next, "there is a hole or an overlap");
        assert!(size > 0);
        next += size;
        assert!(next <= last);
    }
    let summary = sweep.summary();
    let expected = [
        summary.instructions,
        summary.unsupported,
        summary.undecodable,
        summary.skipped,
    ];
    assert_eq!(counts, expected);
    let named: u64 = summary.unsupported_mnemonics.values().sum();
    assert_eq!(named, summary.unsupported);
    let used = summary.instructions + summary.undecodable;
    assert!(used <= options.max_instructions);
    match summary.stopped_by {
        None => assert_eq!(next, last, "the last mapping is not complete"),
        Some(Stop::MaxInstructions) => assert_eq!(used, options.max_instructions),
        // The longest input has 18 pages, and at most 1170 segments map them.
        Some(other) => panic!("no input reaches this limit: {other:?}"),
    }
    used
}

fuzz_target!(|data: &[u8]| {
    let program = match Program::load(data) {
        Ok(program) => program,
        Err(error) => {
            if let NoListing::Failed(error) = &error {
                assert!(error.is_kill(), "no input exceeds the limits: {error}");
            }
            check_text(&error);
            return;
        }
    };
    let all = SweepOptions {
        max_instructions: LIMIT,
        ..SweepOptions::default()
    };
    check(&program, &all);
    // From the entry point, as `--entry` does.
    if let Ok(entry) = program.executable_entry() {
        let from = SweepOptions {
            start: Some(entry),
            ..all
        };
        assert!(check(&program, &from) > 0 || entry_is_skipped(&program, &from));
    }
});

/// @brief Tells whether the listing starts with bytes that are skipped.
///
/// @param program The program.
///
/// @param options What to disassemble.
///
/// @return Whether it does.
fn entry_is_skipped(program: &Program, options: &SweepOptions) -> bool {
    matches!(program.sweep(options).nth(1), Some(Line::Skipped { .. }))
}
