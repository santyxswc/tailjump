/*
 * @file write.rs
 * @brief The system call write.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The system call write.

use tailjump_core::mem::Access;

use super::{Answer, Context, End, Failure, SystemCall, user};
use crate::descriptors::{Descriptor, Mode};
use crate::effects::Effect;
use crate::errno::Errno;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 1,
    support: "the two outputs, which are captured, and memfds",
    run,
};

/// @brief The largest size of a file, `MAX_LFS_FILESIZE`.
pub(super) const LARGEST_FILE: u64 = i64::MAX.cast_unsigned();

/// @brief `write(fd, buf, count)`, as if every descriptor were an ordinary file:
/// if only the start of the buffer can be read, that part is written.
///
/// @param context What a system call receives.
///
/// @param arguments The descriptor, the address and the count.
///
/// @return The bytes written, or why none was.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [number, address, count, ..] = *arguments;
    transfer(context, number, address, count)
}

/// @brief Writes one buffer.
///
/// @param context What a system call receives.
///
/// @param number The descriptor.
///
/// @param address Address of the buffer.
///
/// @param count Its size.
///
/// @return The bytes written, or why none was.
pub(super) fn transfer(context: &mut Context<'_>, number: u64, address: u64, count: u64) -> Answer {
    let process = &mut *context.process;
    let space = &mut *context.space;
    let effects = &mut context.effects;
    match process.descriptors.get(number)? {
        Descriptor::Output(stream) => {
            let count = user::usable(space, address, count, Access::Read)?;
            let output = &mut process.output;
            user::copy_from(space, address, count, |_, _, bytes| {
                let fits = bytes.len() <= output.room();
                output.push(*stream, bytes);
                fits.then_some(()).ok_or(Failure::End(End::OutputLimit))
            })
        }
        Descriptor::File(file) if file.mode == Mode::ReadWrite => {
            let count = user::usable(space, address, count, Access::Read)?;
            let start = file.position;
            let room = LARGEST_FILE.saturating_sub(start);
            if room == 0 && count > 0 {
                return Err(Errno::Efbig.into());
            }
            let object = file.object;
            let written =
                user::copy_from(space, address, count.min(room), |space, done, bytes| {
                    let old = space.object_size(object)?;
                    let offset = start.saturating_add(done);
                    let new = old.max(offset.saturating_add(user::wide(bytes.len())));
                    // It grows first, so that whoever follows the effects in
                    // order does not take the bytes for zeros.
                    if new > old {
                        space.resize_object(object, new)?;
                        effects.tell(Effect::Resize { object, old, new });
                    }
                    space.write_object_with(object, offset, bytes, |span| {
                        let address = None;
                        effects.tell(Effect::Write { address, span });
                    })?;
                    Ok(())
                })?;
            file.position = start.saturating_add(written);
            Ok(written)
        }
        Descriptor::Socket(socket) => {
            user::in_bounds(space, address, count)?;
            Err(socket.no_destination().into())
        }
        Descriptor::Input | Descriptor::File(_) => Err(Errno::Ebadf.into()),
    }
}
