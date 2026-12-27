/*
 * @file brk.rs
 * @brief The system call brk.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief The system call brk.

use tailjump_core::mem::{Backing, MapError, Overlap, PAGE_SIZE, PageRange, Permissions};

use super::mmap::TOTAL_MEMORY;
use super::{Answer, Context, Failure, SystemCall};
use crate::effects::Effect;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 12,
    support: "complete",
    run,
};

/// @brief `brk(brk)`. It has no errors: what it returns is the program break,
/// changed or not.
///
/// @param context What a system call receives.
///
/// @param arguments The new program break.
///
/// @return The program break.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [wanted, ..] = *arguments;
    let addresses = context.process.addresses;
    let current = addresses.program_break;
    if wanted < addresses.first_break {
        return Ok(current);
    }
    // Both are the ends of the last page.
    let Some(new) = wanted.checked_next_multiple_of(PAGE_SIZE) else {
        return Ok(current);
    };
    let old = current.next_multiple_of(PAGE_SIZE);
    if let Some(size) = old.checked_sub(new) {
        if let Ok(range) = PageRange::new(new, size) {
            context.space.unmap(range)?;
            context.effects.tell(Effect::Unmap { range });
        }
    } else if !grow(context, old, new.saturating_sub(old))? {
        return Ok(current);
    }
    context.process.addresses.program_break = wanted;
    Ok(wanted)
}

/// @brief Makes the heap larger.
///
/// @param context What a system call receives.
///
/// @param end Its end.
///
/// @param size How much to add, in whole pages.
///
/// @return Whether it was done. It is not if there is something in the way.
///
/// @retval `Err(Failure)` The emulator does not grant it.
fn grow(context: &mut Context<'_>, end: u64, size: u64) -> Result<bool, Failure> {
    let Ok(range) = PageRange::new(end, size) else {
        return Ok(false);
    };
    // The kernel wants a free page after the heap.
    let after = context.space.mapping_at(range.end()).is_some();
    if after || size > TOTAL_MEMORY {
        return Ok(false);
    }
    let permissions = Permissions::READ.union(Permissions::WRITE);
    let backing = Backing::Anonymous;
    let result = context
        .space
        .map(range, permissions, backing, Overlap::Refuse);
    match result {
        Ok(()) => {
            context.effects.tell(Effect::Map {
                range,
                permissions,
                backing,
            });
            Ok(true)
        }
        Err(MapError::Limit(limit)) => Err(limit.into()),
        Err(_) => Ok(false),
    }
}
