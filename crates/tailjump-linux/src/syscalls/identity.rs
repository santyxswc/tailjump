/*
 * @file identity.rs
 * @brief The system calls about who the process is.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The system calls about who the process is.

use super::{Answer, Context, SystemCall};
use crate::binfmt;
use crate::errno::Errno;

/// @brief The number of the process and of its only thread.
pub(crate) const PID: u32 = 4242;

/// @brief The number of the process that started it.
pub(crate) const PARENT_PID: u32 = 4200;

/// @brief The entry of `getpid`.
pub const PROCESS: SystemCall = SystemCall {
    number: 39,
    support: "the process is always 4242",
    run: |_, _| Ok(PID.into()),
};

/// @brief The entry of `getuid`.
pub const USER_ID: SystemCall = SystemCall {
    number: 102,
    support: "always 1000",
    run: |_, _| Ok(binfmt::USER.into()),
};

/// @brief The entry of `getgid`.
pub const GROUP_ID: SystemCall = SystemCall {
    number: 104,
    support: "always 1000",
    run: |_, _| Ok(binfmt::USER.into()),
};

/// @brief The entry of `geteuid`.
pub const EFFECTIVE_USER_ID: SystemCall = SystemCall {
    number: 107,
    support: "always 1000",
    run: |_, _| Ok(binfmt::USER.into()),
};

/// @brief The entry of `getegid`.
pub const EFFECTIVE_GROUP_ID: SystemCall = SystemCall {
    number: 108,
    support: "always 1000",
    run: |_, _| Ok(binfmt::USER.into()),
};

/// @brief The entry of `getppid`.
pub const PARENT: SystemCall = SystemCall {
    number: 110,
    support: "always 4200",
    run: |_, _| Ok(PARENT_PID.into()),
};

/// @brief The entry of `gettid`.
pub const THREAD: SystemCall = SystemCall {
    number: 186,
    support: "the same as `getpid`: there is one thread",
    run: |_, _| Ok(PID.into()),
};

/// @brief The entry of `set_tid_address`. The address is where the kernel would
/// write when the thread ends, for the others of the process.
pub const ADDRESS: SystemCall = SystemCall {
    number: 218,
    support: "complete: no thread waits for the address",
    run: |_, _| Ok(PID.into()),
};

/// @brief The entry of `set_robust_list`.
pub const ROBUST: SystemCall = SystemCall {
    number: 273,
    support: "complete: there is no thread that could need the list",
    run: set_robust_list,
};

/// @brief Size of a `struct robust_list_head`.
const HEAD: u64 = 24;

/// @brief `set_robust_list(head, len)`.
///
/// @param _context What a system call receives.
///
/// @param arguments The address of the list, which nothing uses, and the size
/// of its head.
///
/// @return Zero, or that the size is another one.
fn set_robust_list(_context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [_, size, ..] = *arguments;
    if size != HEAD {
        return Err(Errno::Einval.into());
    }
    Ok(0)
}
