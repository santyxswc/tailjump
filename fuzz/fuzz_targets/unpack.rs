/*
 * @file unpack.rs
 * @brief Fuzzes the unpacking engine with arbitrary programs and small limits.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Fuzzes the unpacking engine with arbitrary programs and small limits.
//!
//! The first bytes choose the limits and the rest is a program, in memory that
//! it can write, with the small system of the tests. Nothing panics, no limit
//! is exceeded, and the result is the same without the cache of instructions
//! and in slices of any length. The dump is given to both rebuilders.

#![no_main]

use libfuzzer_sys::fuzz_target;
use tailjump_core::mem::{PAGE_SIZE, PageRange, Permissions};
use tailjump_unpack::{AnalysisLimits, Config, Standing, Verdict};
use tailjump_unpack_elf::{ReuseHeader, SynthesizeHeader, strategies};

#[path = "../../crates/tailjump-unpack/tests/suite/kernel.rs"]
mod kernel;
#[path = "../../crates/tailjump-unpack/tests/suite/machine.rs"]
mod machine;

/// @brief Largest size of the program.
const LONGEST: usize = 512;

/// @brief Instructions that it can execute.
const INSTRUCTIONS: u64 = 3000;

/// @brief Pages of the host that it can use.
const PAGES: usize = 24;

fuzz_target!(|data: &[u8]| {
    let Some(([layers, candidates, snapshots, shadow, slice], code)) = data.split_first_chunk()
    else {
        return;
    };
    let limits = AnalysisLimits {
        shadow_bytes: usize::from(*shadow) << 10,
        layers: layers % 70,
        candidates: usize::from(candidates % 8),
        snapshots: usize::from(snapshots % 4),
        captures: 20,
        lookahead: 1000,
        dump_bytes: 20 * PAGE_SIZE,
    };
    let code = &code[..code.len().min(LONGEST)];
    if code.is_empty() {
        return;
    }
    let run = |cache: usize, slice: u64| {
        let mut machine = machine::machine(code, PAGES);
        machine.set_cache(cache);
        // A program that can write itself makes more layers.
        let range = PageRange::new(machine::CODE, PAGE_SIZE).expect("valid");
        let all = Permissions::READ | Permissions::WRITE | Permissions::EXECUTE;
        machine.space_mut().protect(range, all).expect("mapped");
        let config = Config {
            limits,
            strategies: strategies(),
            ..Config::default()
        };
        machine::analyse(machine, config, INSTRUCTIONS, slice)
    };
    let (report, entry) = run(64, u64::MAX);
    let (other, _) = run(0, u64::from(*slice) + 1);
    assert_eq!(report, other);

    assert!(report.executed <= INSTRUCTIONS);
    assert!(report.candidates.len() <= limits.candidates);
    assert!(report.layers.len() <= usize::from(limits.layers.min(62)) + 1);
    let kept = report.candidates.iter().filter(|found| found.snapshot);
    assert!(kept.count() <= limits.snapshots);
    let confirmed = report
        .candidates
        .iter()
        .filter(|found| found.standing == Standing::Confirmed);
    let expected = usize::from(matches!(report.verdict, Verdict::Confirmed { .. }));
    assert_eq!(confirmed.count(), expected);
    if let Some(Ok(session)) = entry.map(|entry| entry.dump()) {
        for size in [1 << 12, 1 << 20] {
            for file in [
                session.rebuild(&ReuseHeader { limit: size }),
                session.rebuild(&SynthesizeHeader { limit: size }),
            ]
            .into_iter()
            .flatten()
            {
                assert!(file.len() as u64 <= size);
                tailjump_elf::parse(&file).expect("what is written can be read");
            }
        }
    }
});
