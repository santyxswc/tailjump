/*
 * @file step_seeds.rs
 * @brief Writes the seed corpus of the fuzz targets that execute.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Writes the seed corpus of the fuzz targets that execute, `step` and
//! `run`: the encodings that the tests of the decoder list and the programs of
//! its tests, each with registers that point to memory and with small numbers.
//! The vector registers are never zero.
//!
//! Usage: `step_seeds DIRECTORY`.

use std::process::ExitCode;

use tailjump_fuzz::seeds_main;

#[path = "../../../crates/tailjump-decode-iced/tests/suite/cases.rs"]
mod cases;
#[path = "../../../crates/tailjump-decode-iced/tests/suite/programs.rs"]
mod programs;

/// @brief Writes the seeds into the directory given as the only argument.
///
/// @return Failure without that argument or if a file cannot be written.
fn main() -> ExitCode {
    // How `State::new` reads a register: a kind, and a number of 16 bits. The
    // kind 7 is an address of the data, and 1 a number of one byte.
    let states = [("data", [7, 0, 8]), ("small", [1, 3, 0])];
    // The flags, the bases of FS and GS, the place of the code, 16 bytes of
    // memory, the vector registers, whose bytes are all different, and what
    // changes in MXCSR.
    let rest: Vec<u8> = [2, 0, 1, 0, 0, 1, 0, 0, 0]
        .into_iter()
        .chain(
            (0..=u8::MAX)
                .map(|n| n.wrapping_mul(37))
                .cycle()
                .take(16 + 256 + 2),
        )
        .collect();
    let supported = cases::supported().into_iter().map(|(bytes, _)| bytes);
    let unsupported = cases::unsupported().into_iter().map(|(bytes, _)| bytes);
    let absent = cases::absent().into_iter().map(|(bytes, _)| bytes);
    let seeds: Vec<(String, Vec<u8>)> = supported
        .chain(unsupported)
        .chain(absent)
        .chain(cases::invalid())
        .chain(cases::incomplete())
        .chain(programs::all().map(|(_, code)| code))
        .enumerate()
        .flat_map(|(number, bytes)| {
            states.map(|(name, register)| {
                let length = u8::try_from(bytes.len()).expect("short");
                let seed = [&[length], &bytes[..], &register.repeat(16), &rest].concat();
                (format!("{number:04}-{name}"), seed)
            })
        })
        .collect();
    seeds_main(&seeds)
}
