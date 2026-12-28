/*
 * @file stat.rs
 * @brief The system calls stat, fstat and lstat.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The system calls stat, fstat and lstat.

use tailjump_core::mem::ObjectId;

use super::{Answer, Context, SystemCall, open, user};
use crate::binfmt::USER;
use crate::clock::BOOT_DATE;
use crate::descriptors::{Descriptor, Mode, OpenFile};
use crate::process::Stream;

/// @brief The entry of `stat`.
pub const STAT: SystemCall = SystemCall {
    number: 4,
    support: "the files that `open` finds",
    run: stat,
};

/// @brief The entry of `lstat`.
pub const LINK: SystemCall = SystemCall {
    number: 6,
    support: "as `stat`, and `/proc/self/exe` is a link",
    run: lstat,
};

/// @brief The entry of `fstat`.
pub const CALL: SystemCall = SystemCall {
    number: 5,
    support: "the standard streams are pipes; the dates of a file are always the same",
    run: fstat,
};

/// @brief Size of a block of a file.
const BLOCK: u64 = 4096;

/// @brief `stat(filename, statbuf)`.
///
/// @param context What a system call receives.
///
/// @param arguments The address of the path and that of a `struct stat`.
///
/// @return Zero, or why it was not written.
fn stat(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [path, address, ..] = *arguments;
    let path = open::path(context, path)?;
    if open::made(context, &path).is_some() {
        return write(context, address, &Status::MADE);
    }
    let object = context.process.files.look_up(&path)?.object;
    let size = context.space.object_size(object)?;
    write(context, address, &Status::file(object, size))
}

/// @brief `lstat(filename, statbuf)`.
///
/// @param context What a system call receives.
///
/// @param arguments The address of the path and that of a `struct stat`.
///
/// @return Zero, or why it was not written.
fn lstat(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [name, address, ..] = *arguments;
    let path = open::path(context, name)?;
    if open::made(context, &path).is_some() {
        return write(context, address, &Status::MADE);
    }
    if context.process.files.look_up(&path)?.link.is_none() {
        return stat(context, arguments);
    }
    let link = Status {
        device: PROC,
        inode: 1005,
        mode: 0o120_777,
        links: 1,
        size: 0,
    };
    write(context, address, &link)
}

/// @brief `fstat(fd, statbuf)`.
///
/// @param context What a system call receives.
///
/// @param arguments The descriptor and the address of a `struct stat`.
///
/// @return Zero, or why it was not written.
fn fstat(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [number, address, ..] = *arguments;
    let pipe = |inode| Status {
        device: PIPES,
        inode,
        mode: 0o010_600,
        links: 1,
        size: 0,
    };
    let status = match context.process.descriptors.look(number)? {
        Descriptor::Input => pipe(1001),
        Descriptor::Output(Stream::Stdout) => pipe(1002),
        Descriptor::Output(Stream::Stderr) => pipe(1003),
        Descriptor::Socket(_) => Status {
            device: SOCKETS,
            mode: 0o140_777,
            ..pipe(1004)
        },
        Descriptor::File(OpenFile {
            object,
            mode,
            holds,
            ..
        }) => {
            let file = Status::file(*object, context.space.object_size(*object)?);
            if *mode == Mode::ReadWrite {
                Status {
                    device: MEMORY,
                    mode: 0o100_777,
                    links: 0,
                    ..file
                }
            } else if *holds {
                Status::MADE
            } else {
                file
            }
        }
    };
    write(context, address, &status)
}

/// @brief What changes from one file to another in a `struct stat`.
struct Status {
    /// @brief The device.
    device: u64,
    /// @brief The number in the device.
    inode: u64,
    /// @brief The type and the permissions.
    mode: u64,
    /// @brief How many names it has.
    links: u64,
    /// @brief The size.
    size: u64,
}

impl Status {
    /// @brief A file of `/proc`, which has no size.
    const MADE: Self = Self {
        device: PROC,
        inode: 1006,
        mode: 0o100_444,
        links: 1,
        size: 0,
    };

    /// @brief Describes a file that was given to the process.
    ///
    /// @param object Its bytes.
    ///
    /// @param size How many there are.
    ///
    /// @return The description.
    const fn file(object: ObjectId, size: u64) -> Self {
        Self {
            device: DISK,
            inode: object.number().saturating_add(2000),
            mode: 0o100_755,
            links: 1,
            size,
        }
    }
}

/// @brief Writes a `struct stat`.
///
/// @param context What a system call receives.
///
/// @param address Where.
///
/// @param status What it says.
///
/// @return Zero, or that it cannot be written.
fn write(context: &mut Context<'_>, address: u64, status: &Status) -> Answer {
    let user = u64::from(USER);
    let date = BOOT_DATE;
    let words = [
        status.device,
        status.inode,
        status.links,
        // st_mode and st_uid, and then st_gid.
        status.mode | (user << 32),
        user,
        // st_rdev
        0,
        status.size,
        BLOCK,
        // In units of 512 bytes.
        status.size.div_ceil(BLOCK).saturating_mul(BLOCK / 512),
        // When it was read, written and changed, with their nanoseconds.
        date,
        0,
        date,
        0,
        date,
        0,
        0,
        0,
        0,
    ];
    user::store_words(context, address, words)?;
    Ok(0)
}

/// @brief The device of the files.
const DISK: u64 = 0x801;

/// @brief The device of the pipes.
const PIPES: u64 = 14;

/// @brief The device of the sockets.
const SOCKETS: u64 = 8;

/// @brief The device of the memfds.
const MEMORY: u64 = 1;

/// @brief The device of what is in `/proc`.
const PROC: u64 = 22;
