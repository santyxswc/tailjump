/*
 * @file execveat.rs
 * @brief The system call execveat.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The system call execveat.

use super::{Answer, Context, SystemCall, execve, open, openat, user};
use crate::errno::Errno;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 322,
    support: "as `execve`, also with the descriptor of a file in memory",
    run,
};

/// @brief `AT_EMPTY_PATH`: the file is the one of the descriptor.
const EMPTY_PATH: u64 = 0x1000;

/// @brief The flags that the kernel knows: that one and `AT_SYMLINK_NOFOLLOW`.
const FLAGS: u64 = EMPTY_PATH | 0x100;

/// @brief `execveat(fd, filename, argv, envp, flags)`.
///
/// @param context What a system call receives.
///
/// @param arguments The descriptor, the addresses of the path, of the arguments
/// and of the environment, and the flags.
///
/// @return Why it failed, or the end of the run.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [descriptor, path, list, environment, flags, _] = *arguments;
    let flags = flags & 0xffff_ffff;
    if flags & !FLAGS != 0 {
        return Err(Errno::Einval.into());
    }
    // One byte is enough to see whether it is empty.
    let empty = user::string(context.space, path, 1)?.is_some();
    if empty && flags & EMPTY_PATH != 0 {
        context.process.descriptors.get(descriptor)?;
    } else {
        let path = open::path(context, path)?;
        openat::from_directory(context, descriptor, &path)?;
    }
    execve::replace(context, list, environment)
}
