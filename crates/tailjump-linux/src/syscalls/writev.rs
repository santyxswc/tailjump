/*
 * @file writev.rs
 * @brief The system call writev.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The system call writev.

use super::{Answer, Context, SystemCall, user, write};

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 20,
    support: "as `write`",
    run,
};

/// @brief `writev(fd, vec, vlen)`.
///
/// @param context What a system call receives.
///
/// @param arguments The descriptor, the address of the buffers and how many
/// there are.
///
/// @return The bytes written, or why none was.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [number, vector, count, ..] = *arguments;
    user::each_part(context, number, vector, count, write::transfer)
}
