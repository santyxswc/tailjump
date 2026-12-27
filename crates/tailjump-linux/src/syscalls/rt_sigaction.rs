/*
 * @file rt_sigaction.rs
 * @brief The system call rt_sigaction.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The system call rt_sigaction.

use super::{Answer, Context, SystemCall, user};
use crate::errno::Errno;
use crate::signal::FIXED;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 13,
    support: "what the program says is kept and given back; no signal is ever delivered",
    run,
};

/// @brief `UAPI_SA_FLAGS`: the flags that exist. The others are cleared.
const FLAGS: u64 = 0xdc00_0807;

/// @brief `rt_sigaction(sig, act, oact, sigsetsize)`.
///
/// @param context What a system call receives.
///
/// @param arguments The signal, the address of the new action, the address for
/// the old one, and the size of a mask.
///
/// @return Zero, or why nothing changed.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [number, new, old, size, ..] = *arguments;
    if size != 8 {
        return Err(Errno::Einval.into());
    }
    let action = if new == 0 {
        None
    } else {
        Some(user::words::<4>(context.space, new)?)
    };
    let current = context.process.signals.action(number);
    let current = current.ok_or(Errno::Einval)?;
    let before = *current;
    if let Some([handler, flags, restorer, mask]) = action {
        let bit = 1_u64.checked_shl(u32::try_from((number & 0xff).saturating_sub(1)).unwrap_or(64));
        if bit.is_some_and(|bit| bit & FIXED != 0) {
            return Err(Errno::Einval.into());
        }
        *current = [handler, flags & FLAGS, restorer, mask & !FIXED];
    }
    if old != 0 {
        user::store_words(context, old, before)?;
    }
    Ok(0)
}
