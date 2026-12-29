/*
 * @file open.rs
 * @brief The system call open.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief The system call open.

use alloc::vec::Vec;

use super::{Answer, Context, SystemCall, user};
use crate::descriptors::{Descriptor, Mode, OpenFile};
use crate::errno::Errno;
use crate::files::PATH_MAX;
use crate::proc;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 2,
    support: "the program, `/proc/self/exe`, `/proc/self/status`, `/proc/self/auxv` and the \
              files that were given, to read; nothing else exists",
    run,
};

/// @brief `O_CREAT`.
const CREATE: u64 = 0o100;

/// @brief `O_EXCL`.
const EXCLUSIVE: u64 = 0o200;

/// @brief `O_TRUNC`.
const TRUNCATE: u64 = 0o1000;

/// @brief `O_DIRECTORY`.
const DIRECTORY: u64 = 0o20_0000;

/// @brief `O_NOFOLLOW`.
const NO_FOLLOW: u64 = 0o40_0000;

/// @brief `O_PATH`.
const PATH: u64 = 0o1000_0000;

/// @brief `open(filename, flags, mode)`.
///
/// @param context What a system call receives.
///
/// @param arguments The address of the path, the flags and the mode, which is
/// not used because no file is created.
///
/// @return The descriptor, or why there is none.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [address, flags, ..] = *arguments;
    let path = path(context, address)?;
    open(context, &path, flags)
}

/// @brief Reads a path that the program gives (`getname`).
///
/// @param context What a system call receives.
///
/// @param address Its address.
///
/// @return The path, which is not empty.
///
/// @retval `Err(Errno)` It cannot be read, or is empty or too long.
pub(super) fn path(context: &Context<'_>, address: u64) -> Result<Vec<u8>, Errno> {
    let path = user::string(context.space, address, PATH_MAX)?;
    let path = path.ok_or(Errno::Enametoolong)?;
    if path.is_empty() {
        return Err(Errno::Enoent);
    }
    Ok(path)
}

/// @brief Opens a file.
///
/// @param context What a system call receives.
///
/// @param path Its path.
///
/// @param flags The flags of `open`.
///
/// @return The descriptor, or why there is none.
pub(super) fn open(context: &mut Context<'_>, path: &[u8], flags: u64) -> Answer {
    let has = |flag| flags & flag != 0;
    context.process.descriptors.next()?;
    let made = made(context, path);
    let node = match &made {
        Some(_) => None,
        None => Some(context.process.files.look_up(path)?),
    };
    let link = node.as_ref().is_some_and(|node| node.link.is_some());
    let running = node.as_ref().is_some_and(|node| node.running);
    if has(PATH) {
        if has(DIRECTORY) {
            return Err(Errno::Enotdir.into());
        }
    } else if has(CREATE) && has(EXCLUSIVE) {
        return Err(Errno::Eexist.into());
    } else if has(NO_FOLLOW) && link {
        return Err(Errno::Eloop.into());
    } else if has(DIRECTORY) {
        return Err(Errno::Enotdir.into());
    } else if flags & 0b11 != 0 || has(TRUNCATE) {
        let error = if running {
            Errno::Etxtbsy
        } else {
            Errno::Eacces
        };
        return Err(error.into());
    }
    let holds = made.is_some();
    let object = match node {
        Some(node) => node.object,
        None => context.space.create_object(&made.unwrap_or_default())?,
    };
    let file = Descriptor::File(OpenFile {
        object,
        position: 0,
        mode: if has(PATH) { Mode::Path } else { Mode::Read },
        holds,
    });
    Ok(context.process.descriptors.open(file)?)
}

/// @brief Makes a file of `/proc`, if the path leads to one and nobody gave
/// another file for it.
///
/// @param context What a system call receives.
///
/// @param path What the program gave.
///
/// @return Its contents now, or `None`.
pub(super) fn made(context: &Context<'_>, path: &[u8]) -> Option<Vec<u8>> {
    let clean = context.process.files.vacant(path)?;
    proc::contents(&clean, context.process)
}
