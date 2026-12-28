/*
 * @file prlimit64.rs
 * @brief The system calls getrlimit and prlimit64.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The system calls getrlimit and prlimit64.

use super::{Answer, Context, SystemCall, user};
use crate::errno::Errno;

/// @brief The entry of `getrlimit`.
pub const OLD: SystemCall = SystemCall {
    number: 97,
    support: "usual limits",
    run: getrlimit,
};

/// @brief The entry of `prlimit64`.
pub const CALL: SystemCall = SystemCall {
    number: 302,
    support: "usual limits; a new one is kept and given back, and limits nothing",
    run: prlimit64,
};

/// @brief `RLIMIT_NOFILE`.
const DESCRIPTORS: u64 = 7;

/// @brief `sysctl_nr_open`: nobody can have more descriptors.
const MOST_DESCRIPTORS: u64 = 1 << 20;

/// @brief `getrlimit(resource, rlim)`.
///
/// @param context What a system call receives.
///
/// @param arguments The resource and the address for its limits.
///
/// @return Zero, or why there are none.
fn getrlimit(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [resource, address, ..] = *arguments;
    let limits = *context.process.limits.get(resource).ok_or(Errno::Einval)?;
    user::store_words(context, address, limits)?;
    Ok(0)
}

/// @brief `prlimit64(pid, resource, new_rlim, old_rlim)`.
///
/// @param context What a system call receives.
///
/// @param arguments The process, the resource, the address of the new limits
/// and the address for the old ones. The addresses can be zero.
///
/// @return Zero, or why it failed.
fn prlimit64(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [process, resource, new, old, ..] = *arguments;
    let wanted = if new == 0 {
        None
    } else {
        Some(user::words::<2>(context.space, new)?)
    };
    let process = process & 0xffff_ffff;
    if process != 0 && process != super::identity::PID.into() {
        return Err(Errno::Esrch.into());
    }
    let current = context.process.limits.get(resource).ok_or(Errno::Einval)?;
    let before = *current;
    if let Some([soft, hard]) = wanted {
        if soft > hard {
            return Err(Errno::Einval.into());
        }
        let descriptors = resource & 0xffff_ffff == DESCRIPTORS && hard > MOST_DESCRIPTORS;
        let [_, most] = before;
        if descriptors || hard > most {
            return Err(Errno::Eperm.into());
        }
        *current = [soft, hard];
    }
    if old != 0 {
        user::store_words(context, old, before)?;
    }
    Ok(0)
}
