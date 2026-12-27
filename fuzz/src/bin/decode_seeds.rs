/*
 * @file decode_seeds.rs
 * @brief Writes the seed corpus of the decoder fuzz target.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Writes the seed corpus of the decoder fuzz target: the encodings that
//! its tests list, each after an address.
//!
//! Usage: `decode_seeds DIRECTORY`.

use std::process::ExitCode;

use tailjump_fuzz::seeds_main;

#[path = "../../../crates/tailjump-decode-iced/tests/suite/cases.rs"]
mod cases;

/// @brief Writes the seeds into the directory given as the only argument.
///
/// @return Failure without that argument or if a file cannot be written.
fn main() -> ExitCode {
    let supported = cases::supported().into_iter().map(|(bytes, _)| bytes);
    let unsupported = cases::unsupported().into_iter().map(|(bytes, _)| bytes);
    let absent = cases::absent().into_iter().map(|(bytes, _)| bytes);
    let seeds: Vec<(String, Vec<u8>)> = supported
        .chain(unsupported)
        .chain(absent)
        .chain(cases::invalid())
        .chain(cases::incomplete())
        .enumerate()
        .map(|(number, bytes)| {
            let seed = [&cases::IP.to_le_bytes(), &bytes[..]].concat();
            (format!("{number:04}"), seed)
        })
        .collect();
    seeds_main(&seeds)
}
