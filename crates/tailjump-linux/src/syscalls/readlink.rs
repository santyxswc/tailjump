/*
 * @file readlink.rs
 * @brief The system call readlink.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief The system call readlink.

use super::{Answer, Context, SystemCall, open, user};
use crate::errno::Errno;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 89,
    support: "`/proc/self/exe`, which gives the path of the program",
    run,
};

/// @brief `readlink(path, buf, bufsiz)`.
///
/// @param context What a system call receives.
///
/// @param arguments The address of the path, the address of the buffer and its
/// size.
///
/// @return The bytes written, without a NUL, or why none was.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [address, buffer, size, ..] = *arguments;
    // The kernel takes the size as an `int`.
    let size = size & 0xffff_ffff;
    if size == 0 || size > 0x7fff_ffff {
        return Err(Errno::Einval.into());
    }
    let path = open::path(context, address)?;
    let link = context.process.files.look_up(&path)?.link;
    let link = link.ok_or(Errno::Einval)?;
    let fits = usize::try_from(size).unwrap_or(usize::MAX);
    let bytes = link.get(..fits).unwrap_or(&link);
    user::store(context.space, &mut context.effects, buffer, bytes)?;
    Ok(user::wide(bytes.len()))
}
