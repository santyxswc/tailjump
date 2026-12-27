/*
 * @file unpack_seeds.rs
 * @brief Writes the seed corpus of the fuzz target `unpack`: the programs of its tests.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Writes the seed corpus of the fuzz target `unpack`: the programs of its tests.
//!
//! Usage: `unpack_seeds DIRECTORY`.

use std::process::ExitCode;

use tailjump_fuzz::seeds_main;

#[allow(dead_code, reason = "the programs only need the numbers of the calls")]
#[path = "../../../crates/tailjump-unpack/tests/suite/kernel.rs"]
mod kernel;
#[allow(dead_code, reason = "the programs only need an address")]
#[path = "../../../crates/tailjump-unpack/tests/suite/machine.rs"]
mod machine;
#[path = "../../../crates/tailjump-unpack/tests/suite/programs.rs"]
mod programs;

/// @brief Writes the seeds into the directory given as the only argument.
///
/// @return Failure without that argument or if a file cannot be written.
fn main() -> ExitCode {
    // The limits that the target reads first: large ones, and small ones.
    let limits = [("large", [60, 7, 3, 255, 100]), ("small", [2, 2, 1, 30, 0])];
    let seeds: Vec<(String, Vec<u8>)> = programs::all()
        .into_iter()
        .enumerate()
        .flat_map(|(number, code)| {
            limits.map(|(name, limits)| {
                let seed = [&limits[..], &code[..]].concat();
                (format!("{number:02}-{name}"), seed)
            })
        })
        .collect();
    seeds_main(&seeds)
}
