/*
 * @file pread64.rs
 * @brief The system call pread64.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief The system call pread64.

use super::{Answer, Context, SystemCall, user};
use crate::descriptors::Descriptor;
use crate::errno::Errno;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 17,
    support: "files",
    run,
};

/// @brief `pread64(fd, buf, count, pos)`. The position of the descriptor does
/// not change.
///
/// @param context What a system call receives.
///
/// @param arguments The descriptor, the address, the count and the position.
///
/// @return The bytes read, zero at the end of the file, or why none was.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [number, address, count, start, ..] = *arguments;
    if start.cast_signed() < 0 {
        return Err(Errno::Einval.into());
    }
    match context.process.descriptors.get(number)? {
        Descriptor::Input | Descriptor::Output(_) | Descriptor::Socket(_) => {
            Err(Errno::Espipe.into())
        }
        Descriptor::File(file) => user::read_file(
            context.space,
            &mut context.effects,
            file.object,
            start,
            address,
            count,
        ),
    }
}
