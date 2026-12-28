/*
 * @file readlink.rs
 * @brief The system call readlink.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief The system call readlink.

use super::openat::CURRENT_DIRECTORY;
use super::{Answer, Context, SystemCall, open, user};
use crate::errno::Errno;
use crate::files::PATH_MAX;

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
    let path = check(size).and_then(|()| open::path(context, address))?;
    give(context, &path, buffer, size)
}

/// @brief The entry of `readlinkat`.
pub const AT: SystemCall = SystemCall {
    number: 267,
    support: "as `readlink`; no descriptor is a directory",
    run: readlinkat,
};

/// @brief `readlinkat(dfd, path, buf, bufsiz)`.
///
/// @param context What a system call receives.
///
/// @param arguments The descriptor of a directory, the address of the path, the
/// address of the buffer and its size.
///
/// @return The bytes written, without a NUL, or why none was.
fn readlinkat(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [directory, address, buffer, size, ..] = *arguments;
    check(size)?;
    let path = user::string(context.space, address, PATH_MAX)?;
    let path = path.ok_or(Errno::Enametoolong)?;
    if !path.starts_with(b"/") && directory & 0xffff_ffff != CURRENT_DIRECTORY {
        context.process.descriptors.look(directory)?;
        // An empty path is the descriptor itself, and none is a link.
        return Err(if path.is_empty() {
            Errno::Enoent
        } else {
            Errno::Enotdir
        }
        .into());
    }
    give(context, &path, buffer, size)
}

/// @brief Checks the size of the buffer.
///
/// @param size The argument.
///
/// @return Nothing.
///
/// @retval `Err(Errno::Einval)` It is zero, or negative.
fn check(size: u64) -> Result<(), Errno> {
    // The kernel takes the size as an `int`.
    let size = size & 0xffff_ffff;
    if size == 0 || size > 0x7fff_ffff {
        return Err(Errno::Einval);
    }
    Ok(())
}

/// @brief Writes what a link says.
///
/// @param context What a system call receives.
///
/// @param path Its path.
///
/// @param buffer Where to write.
///
/// @param size The size of the buffer.
///
/// @return The bytes written, or why none was.
fn give(context: &mut Context<'_>, path: &[u8], buffer: u64, size: u64) -> Answer {
    // It is a file and not a link.
    if open::made(context, path).is_some() {
        return Err(Errno::Einval.into());
    }
    let link = context.process.files.look_up(path)?.link;
    let link = link.ok_or(Errno::Einval)?;
    let fits = usize::try_from(size & 0xffff_ffff).unwrap_or(usize::MAX);
    let bytes = link.get(..fits).unwrap_or(&link);
    user::store(context.space, &mut context.effects, buffer, bytes)?;
    Ok(user::wide(bytes.len()))
}
