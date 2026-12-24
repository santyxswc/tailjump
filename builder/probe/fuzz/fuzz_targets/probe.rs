/*
 * @file probe.rs
 * @brief Trivial fuzz target used by the smoke test of the builder images.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Fuzz target that adds two numbers taken from the input.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|input: (u64, u64)| {
    let _ = probe::add(input.0, input.1);
});
