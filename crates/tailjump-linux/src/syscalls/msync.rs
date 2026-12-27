/*
 * @file msync.rs
 * @brief The system call msync.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief The system call msync.

use tailjump_core::mem::{PAGE_SIZE, PageRange};

use super::{Answer, Context, SystemCall};
use crate::errno::Errno;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 26,
    support: "only checks its arguments: a shared mapping and its file are always equal",
    run,
};

/// @brief `MS_ASYNC`.
const ASYNCHRONOUS: u64 = 1;

/// @brief `MS_INVALIDATE`.
const INVALIDATE: u64 = 2;

/// @brief `MS_SYNC`.
const SYNCHRONOUS: u64 = 4;

/// @brief `msync(start, len, flags)`.
///
/// @param context What a system call receives.
///
/// @param arguments The address, the size and the flags.
///
/// @return Zero, or what is wrong.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [address, size, flags, ..] = *arguments;
    let flags = flags & 0xffff_ffff;
    let both = ASYNCHRONOUS | SYNCHRONOUS;
    if flags & !(both | INVALIDATE) != 0 || address % PAGE_SIZE != 0 || flags & both == both {
        return Err(Errno::Einval.into());
    }
    // The kernel lets the size wrap when it rounds it.
    let size = size.checked_next_multiple_of(PAGE_SIZE).unwrap_or_default();
    if size == 0 {
        return Ok(0);
    }
    let range = PageRange::new(address, size).map_err(|_| Errno::Enomem)?;
    let mut next = range.start();
    while next < range.end() {
        let mapping = context.space.mapping_at(next).ok_or(Errno::Enomem)?;
        next = mapping.range.end();
    }
    Ok(0)
}
