/*
 * @file exit.rs
 * @brief The system call exit.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The system call exit.

use super::{Answer, Context, End, Failure, SystemCall};

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 60,
    support: "ends the program, which has one thread",
    run,
};

/// @brief `exit(error_code)`.
///
/// @param _context Not used.
///
/// @param arguments The code is the first one.
///
/// @return The end.
pub(super) fn run(_context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [status, ..] = arguments;
    let [code, ..] = status.to_le_bytes();
    Err(Failure::End(End::Exit { code }))
}
