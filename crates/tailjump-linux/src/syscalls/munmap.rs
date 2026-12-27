/*
 * @file munmap.rs
 * @brief The system call munmap.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief The system call munmap.

use tailjump_core::mem::{PAGE_SIZE, PageRange};

use super::{Answer, Context, SystemCall};
use crate::effects::Effect;
use crate::errno::Errno;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 11,
    support: "complete",
    run,
};

/// @brief `munmap(addr, len)`. It is not an error if nothing is mapped there.
///
/// @param context What a system call receives.
///
/// @param arguments The address and the size.
///
/// @return Zero, or why nothing changed.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [address, size, ..] = *arguments;
    let top = context.space.bounds().usable().end();
    let room = top.checked_sub(address).ok_or(Errno::Einval)?;
    if address % PAGE_SIZE != 0 || size > room {
        return Err(Errno::Einval.into());
    }
    let size = size.next_multiple_of(PAGE_SIZE);
    let range = PageRange::new(address, size).map_err(|_| Errno::Einval)?;
    context.space.unmap(range)?;
    context.effects.tell(Effect::Unmap { range });
    Ok(0)
}
