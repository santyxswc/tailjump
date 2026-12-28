/*
 * @file openat.rs
 * @brief The system call openat.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief The system call openat.

use super::{Answer, Context, SystemCall, open};
use crate::errno::Errno;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 257,
    support: "as `open`; no descriptor is a directory",
    run,
};

/// @brief `AT_FDCWD`, as the 32-bit number that it is.
pub(super) const CURRENT_DIRECTORY: u64 = 0xffff_ff9c;

/// @brief `openat(dfd, filename, flags, mode)`.
///
/// @param context What a system call receives.
///
/// @param arguments The descriptor of a directory, the address of the path, the
/// flags and the mode.
///
/// @return The descriptor, or why there is none.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [directory, address, flags, ..] = *arguments;
    let path = open::path(context, address)?;
    if !path.starts_with(b"/") && directory & 0xffff_ffff != CURRENT_DIRECTORY {
        context.process.descriptors.get(directory)?;
        return Err(Errno::Enotdir.into());
    }
    open::open(context, &path, flags)
}
