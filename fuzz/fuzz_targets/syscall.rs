/*
 * @file syscall.rs
 * @brief Fuzzes the simulated kernel with any system call.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Fuzzes the simulated kernel with any system call.
//!
//! The input is a sequence of calls of one process, each with a number and six
//! arguments. The properties are those of the tests: only RAX changes, `write`
//! gives what an independent model of the memory says, and what the process
//! keeps does not go over its limits.

#![no_main]

use libfuzzer_sys::fuzz_target;
use tailjump_linux::process::Process;

#[path = "../../crates/tailjump-linux/tests/suite/calls.rs"]
mod calls;

/// @brief Reads a number: a kind, and then a byte, two bytes or eight. The kinds
/// give a small number, an address near the memory, and any number.
///
/// @param bytes The rest of the input. What it does not say is zero.
///
/// @return The number.
fn number(bytes: &mut impl Iterator<Item = u8>) -> u64 {
    let mut next = |count: u32| {
        (0..count).fold(0, |value, _| {
            (value << 8) | u64::from(bytes.next().unwrap_or_default())
        })
    };
    match next(1) % 4 {
        0 | 1 => next(1),
        2 => calls::MEMORY.wrapping_add(next(2)),
        _ => next(8),
    }
}

fuzz_target!(|data: &[u8]| {
    let mut bytes = data.iter().copied().peekable();
    let strict = bytes.next().is_some_and(|byte| byte % 2 == 1);
    let mut space = calls::memory();
    let mut process = Process::new(calls::OUTPUT_LIMIT).with_strict_calls(strict);
    while bytes.peek().is_some() {
        let call = number(&mut bytes);
        let arguments = [(); 6].map(|()| number(&mut bytes));
        if calls::check(&mut space, &mut process, strict, call, arguments).is_break() {
            break;
        }
    }
});
