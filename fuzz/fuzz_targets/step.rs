/*
 * @file step.rs
 * @brief Fuzzes the execution of one instruction in an arbitrary state.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Fuzzes the execution of one instruction in an arbitrary state.
//!
//! The first byte of the input is the length of the code and the code follows
//! it. The rest are the registers, the flags and a part of the memory. The
//! properties are those of the tests: nothing panics, an instruction that is
//! not executed changes nothing, and the instruction pointer is where the
//! result says.

#![no_main]

use libfuzzer_sys::fuzz_target;
use tailjump_decode_iced::IcedDecoder;

#[path = "../../crates/tailjump-decode-iced/tests/suite/state.rs"]
mod state;
#[path = "../../crates/tailjump-decode-iced/tests/suite/stepping.rs"]
mod stepping;

/// @brief Largest size of the code: the longest instruction and a few bytes.
const LONGEST: usize = 20;

fuzz_target!(|data: &[u8]| {
    let Some((length, rest)) = data.split_first() else {
        return;
    };
    let length = usize::from(*length).min(LONGEST).min(rest.len());
    let (code, rest) = rest.split_at(length);
    let mut bytes = rest.iter();
    // What the input does not say is zero.
    let mut next = || bytes.next().copied().unwrap_or_default();
    let mut state = state::State::new(&mut next, code);
    // Whether it is executed is not a property: the module checks both cases.
    let _ = stepping::check(&IcedDecoder, &mut state);
});
