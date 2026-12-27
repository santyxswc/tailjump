/*
 * @file lseek.rs
 * @brief The system call lseek.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief The system call lseek.

use super::write::LARGEST_FILE;
use super::{Answer, Context, SystemCall};
use crate::descriptors::Descriptor;
use crate::errno::Errno;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 8,
    support: "files, from the start, the position and the end; not SEEK_DATA and SEEK_HOLE",
    run,
};

/// @brief `lseek(fd, offset, whence)`.
///
/// @param context What a system call receives.
///
/// @param arguments The descriptor, the offset and what it is relative to.
///
/// @return The new position, or why it did not change.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [number, offset, whence, ..] = *arguments;
    let Descriptor::File(file) = context.process.descriptors.get(number)? else {
        return Err(Errno::Espipe.into());
    };
    // SEEK_SET, SEEK_CUR and SEEK_END
    let base = match whence & 0xffff_ffff {
        0 => 0,
        1 => file.position,
        2 => context.space.object_size(file.object)?,
        _ => return Err(Errno::Einval.into()),
    };
    let position = base
        .checked_add_signed(offset.cast_signed())
        .filter(|position| *position <= LARGEST_FILE)
        .ok_or(Errno::Einval)?;
    file.position = position;
    Ok(position)
}
