/*
 * @file readv.rs
 * @brief The system call readv.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The system call readv.

use super::{Answer, Context, SystemCall, read, user};

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 19,
    support: "as `read`",
    run,
};

/// @brief `readv(fd, vec, vlen)`.
///
/// @param context What a system call receives.
///
/// @param arguments The descriptor, the address of the buffers and how many
/// there are.
///
/// @return The bytes read, or why none was.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [number, vector, count, ..] = *arguments;
    user::each_part(context, number, vector, count, read::transfer)
}
