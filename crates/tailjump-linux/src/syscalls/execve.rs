/*
 * @file execve.rs
 * @brief The system call execve.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The system call execve.

use tailjump_core::mem::AddressSpace;

use super::{Answer, Context, End, Failure, SystemCall, open, user};
use crate::errno::Errno;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 59,
    support: "ends the run: the report has the path and the arguments of the program that \
              was asked for, and nothing is executed",
    run,
};

/// @brief The most strings of a list that are looked at.
const STRINGS: usize = 1024;

/// @brief `MAX_ARG_STRLEN`: the largest string, with its NUL.
const LONGEST: usize = 0x2_0000;

/// @brief `execve(filename, argv, envp)`.
///
/// Whether the file exists is not looked at. The files of the machine where the
/// sample was meant to run are not known, and what matters is what it asked for.
///
/// @param context What a system call receives.
///
/// @param arguments The addresses of the path, of the arguments and of the
/// environment.
///
/// @return Why it failed, or the end of the run.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [path, list, environment, ..] = *arguments;
    open::path(context, path)?;
    replace(context, list, environment)
}

/// @brief Ends the run because another program would take the place of this one.
///
/// @param context What a system call receives.
///
/// @param list Address of the arguments.
///
/// @param environment Address of the environment.
///
/// @return Why it failed, or the end of the run.
pub(super) fn replace(context: &Context<'_>, list: u64, environment: u64) -> Answer {
    readable(context.space, list)?;
    readable(context.space, environment)?;
    Err(Failure::End(End::Executed(context.effects.call)))
}

/// @brief Checks that a list of strings can be read. The kernel does not mind
/// if there is none.
///
/// @param space The memory.
///
/// @param list Its address.
///
/// @return Nothing.
///
/// @retval `Err(Errno)` It cannot, or a string is too long.
///
/// @note The kernel also has a limit for the sum of the sizes, which is not
/// checked.
fn readable(space: &AddressSpace, list: u64) -> Result<(), Errno> {
    if list == 0 {
        return Ok(());
    }
    let mut address = list;
    for _ in 0..STRINGS {
        let mut pointer = [0; 8];
        space
            .read(address, &mut pointer)
            .map_err(|_| Errno::Efault)?;
        let pointer = u64::from_le_bytes(pointer);
        if pointer == 0 {
            break;
        }
        // It is E2BIG in Linux. No program depends on which one it is.
        user::string(space, pointer, LONGEST)?.ok_or(Errno::Efault)?;
        address = address.checked_add(8).ok_or(Errno::Efault)?;
    }
    Ok(())
}
