/*
 * @file getrandom.rs
 * @brief The system call getrandom.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The system call getrandom.

use tailjump_core::mem::Access;

use super::{Answer, Context, Failure, SystemCall, user};
use crate::errno::Errno;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 318,
    support: "bytes that come from the seed of the run",
    run,
};

/// @brief `GRND_NONBLOCK`, `GRND_RANDOM` and `GRND_INSECURE`.
const FLAGS: u64 = 0b111;

/// @brief `GRND_RANDOM` and `GRND_INSECURE`, which exclude each other.
const BOTH: u64 = 0b110;

/// @brief `getrandom(ubuf, len, flags)`.
///
/// @param context What a system call receives.
///
/// @param arguments The address of the buffer, its size and the flags.
///
/// @return The bytes written, or why none was.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [address, count, flags, ..] = *arguments;
    let flags = flags & 0xffff_ffff;
    if flags & !FLAGS != 0 || flags & BOTH == BOTH {
        return Err(Errno::Einval.into());
    }
    let count = user::usable(context.space, address, count, Access::Write)?;
    let end = address.saturating_add(count);
    let mut next = address;
    while next < end {
        let mut block = [0; 256];
        let size = usize::try_from(end.saturating_sub(next)).unwrap_or(usize::MAX);
        let size = size.min(block.len());
        let bytes = block.get_mut(..size).ok_or(Failure::Error(Errno::Efault))?;
        context.process.random.fill(bytes);
        user::store(context.space, &mut context.effects, next, bytes)?;
        next = next.saturating_add(user::wide(size));
    }
    Ok(count)
}
