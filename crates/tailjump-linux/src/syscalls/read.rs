/*
 * @file read.rs
 * @brief The system call read.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief The system call read.

use super::{Answer, Context, SystemCall, user};
use crate::descriptors::Descriptor;
use crate::errno::Errno;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 0,
    support: "files; the standard input is empty",
    run,
};

/// @brief `read(fd, buf, count)`.
///
/// @param context What a system call receives.
///
/// @param arguments The descriptor, the address and the count.
///
/// @return The bytes read, zero at the end of the file, or why none was.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [number, address, count, ..] = *arguments;
    transfer(context, number, address, count)
}

/// @brief Reads into one buffer.
///
/// @param context What a system call receives.
///
/// @param number The descriptor.
///
/// @param address Address of the buffer.
///
/// @param count Its size.
///
/// @return The bytes read, or why none was.
pub(super) fn transfer(context: &mut Context<'_>, number: u64, address: u64, count: u64) -> Answer {
    match context.process.descriptors.get(number)? {
        Descriptor::Input => {
            user::in_bounds(context.space, address, count)?;
            Ok(0)
        }
        Descriptor::Output(_) => Err(Errno::Ebadf.into()),
        Descriptor::Socket(socket) => {
            user::in_bounds(context.space, address, count)?;
            // Nothing ever arrives. Linux would wait for a datagram for ever.
            Err(if count == 0 {
                return Ok(0);
            } else if socket.stream {
                Errno::Enotconn
            } else {
                Errno::Eagain
            }
            .into())
        }
        Descriptor::File(file) => {
            let (object, start) = (file.object, file.position);
            let read = user::read_file(
                context.space,
                &mut context.effects,
                object,
                start,
                address,
                count,
            )?;
            file.position = start.saturating_add(read);
            Ok(read)
        }
    }
}
