/*
 * @file close.rs
 * @brief The system call close.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief The system call close.

use super::{Answer, Context, SystemCall};
use crate::descriptors::{Descriptor, OpenFile};

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 3,
    support: "any descriptor",
    run,
};

/// @brief `close(fd)`. What is mapped stays mapped.
///
/// @param context What a system call receives.
///
/// @param arguments The descriptor.
///
/// @return Zero, or that it was not open.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [number, ..] = *arguments;
    if let Descriptor::File(OpenFile {
        object,
        holds: true,
        ..
    }) = context.process.descriptors.close(number)?
    {
        context.space.release_object(object)?;
    }
    Ok(0)
}
