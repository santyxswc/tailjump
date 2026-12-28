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
//! gives what an independent model of the memory says, the calls about memory
//! change what they say and nothing else, and what the process keeps does not go
//! over its limits.

#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/tailjump-linux/tests/suite/calls.rs"]
mod calls;

/// @brief Reads a number: a kind, and then a byte, two bytes or eight. The kinds
/// give a small number, the address of a page or of a path, a power of two, an
/// address near the memory, and any number.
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
    match next(1) % 8 {
        0..=2 => next(1),
        3 => calls::MEMORY.wrapping_add(4096 * next(1)),
        4 => calls::FIRST_PATH + calls::PATH_ROOM * (next(1) % calls::PATHS.len() as u64),
        5 => 1 << (next(1) % 64),
        6 => calls::MEMORY.wrapping_add(next(2)),
        _ => next(8),
    }
}

fuzz_target!(|data: &[u8]| {
    let mut bytes = data.iter().copied().peekable();
    let strict = bytes.next().is_some_and(|byte| byte % 2 == 1);
    let mut session = calls::Session::new(strict);
    while bytes.peek().is_some() {
        let index = usize::from(bytes.next().unwrap_or_default());
        let call = match calls::NUMBERS.get(index % 64) {
            Some(call) => *call,
            None => number(&mut bytes),
        };
        let arguments = [(); 6].map(|()| number(&mut bytes));
        if session.check(call, arguments).is_break() {
            break;
        }
    }
});
