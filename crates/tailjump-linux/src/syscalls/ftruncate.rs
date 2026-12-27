/*
 * @file ftruncate.rs
 * @brief The system call ftruncate.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief The system call ftruncate.

use super::write::LARGEST_FILE;
use super::{Answer, Context, SystemCall};
use crate::descriptors::{Descriptor, Mode};
use crate::effects::Effect;
use crate::errno::Errno;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 77,
    support: "memfds",
    run,
};

/// @brief `ftruncate(fd, length)`.
///
/// @param context What a system call receives.
///
/// @param arguments The descriptor and the new size.
///
/// @return Zero, or why the size did not change.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [number, length, ..] = *arguments;
    if length > LARGEST_FILE {
        return Err(Errno::Einval.into());
    }
    match context.process.descriptors.get(number)? {
        Descriptor::File(file) if file.mode == Mode::ReadWrite => {
            let object = file.object;
            let old = context.space.object_size(object)?;
            context.space.resize_object(object, length)?;
            let new = length;
            context.effects.tell(Effect::Resize { object, old, new });
            Ok(0)
        }
        _ => Err(Errno::Einval.into()),
    }
}
