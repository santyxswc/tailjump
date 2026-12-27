/*
 * @file rt_sigprocmask.rs
 * @brief The system call rt_sigprocmask.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The system call rt_sigprocmask.

use super::{Answer, Context, SystemCall, user};
use crate::errno::Errno;
use crate::signal::FIXED;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 14,
    support: "the mask is kept and given back; no signal is ever delivered",
    run,
};

/// @brief `rt_sigprocmask(how, nset, oset, sigsetsize)`.
///
/// @param context What a system call receives.
///
/// @param arguments What to do, the address of the signals, the address for the
/// ones that were blocked, and the size of a mask.
///
/// @return Zero, or why it failed.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [how, new, old, size, ..] = *arguments;
    if size != 8 {
        return Err(Errno::Einval.into());
    }
    let before = context.process.signals.blocked;
    if new != 0 {
        let [set] = user::words(context.space, new)?;
        let set = set & !FIXED;
        // SIG_BLOCK, SIG_UNBLOCK and SIG_SETMASK
        context.process.signals.blocked = match how & 0xffff_ffff {
            0 => before | set,
            1 => before & !set,
            2 => set,
            _ => return Err(Errno::Einval.into()),
        };
    }
    if old != 0 {
        user::store_words(context, old, [before])?;
    }
    Ok(0)
}
