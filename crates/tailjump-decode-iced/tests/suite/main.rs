/*
 * @file main.rs
 * @brief Integration tests of the decoder.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Integration tests of the decoder.
//!
//! `battery`, `cases` and `properties` know nothing of iced-x86: they are what
//! every implementation of `Decoder` has to pass. The fuzz target uses the last
//! two as well. `execution` runs encodings, which `tailjump-core` cannot do
//! because it does not know any decoder, and `machine` runs the programs of
//! `programs`. `stepping` has what holds for each step and `running` for each
//! run, from the states of `state`. The fuzz targets use these four as well.

mod battery;
mod cases;
mod disassembly;
mod encoded;
mod execution;
mod machine;
mod programs;
mod properties;
mod random;
mod running;
mod state;
mod stepping;

use tailjump_decode_iced::IcedDecoder;

#[test]
fn the_decoder_passes_the_battery() {
    battery::battery(&IcedDecoder);
}
