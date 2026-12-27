/*
 * @file run.rs
 * @brief Fuzzes the run loop with arbitrary programs and states.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Fuzzes the run loop with arbitrary programs and states.
//!
//! The input is the one of `step`, with room for a longer program, which can
//! change its own code. The property is that of the tests: the final state and
//! the events are the same with a large cache, a small one and none, with hooks
//! and without them, and in slices of any length, and the state is the one that
//! executing one instruction at a time gives.

#![no_main]

use libfuzzer_sys::fuzz_target;
use tailjump_decode_iced::IcedDecoder;

#[path = "../../crates/tailjump-decode-iced/tests/suite/running.rs"]
mod running;
#[path = "../../crates/tailjump-decode-iced/tests/suite/state.rs"]
mod state;

/// @brief Largest size of the code.
const LONGEST: usize = 64;

/// @brief Instructions after which a program is interrupted for good.
const LIMIT: u64 = 80;

fuzz_target!(|data: &[u8]| {
    let Some((length, rest)) = data.split_first() else {
        return;
    };
    let length = usize::from(*length).min(LONGEST).min(rest.len());
    let (code, rest) = rest.split_at(length);
    let start = || {
        let mut bytes = rest.iter();
        // What the input does not say is zero.
        let mut next = || bytes.next().copied().unwrap_or_default();
        state::State::new(&mut next, code)
    };
    // How it ends is not a property.
    let _ = running::check(&IcedDecoder, start, LIMIT);
});
