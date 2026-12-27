/*
 * @file uname.rs
 * @brief The system call uname.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The system call uname.

use super::{Answer, Context, SystemCall, user};

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 63,
    support: "always the same names: Linux 6.18.0 on a machine called `localhost`",
    run,
};

/// @brief Size of each name, with its NUL.
const ROOM: usize = 65;

/// @brief The names, in the order of `struct new_utsname`: the system, the
/// machine in the network, the release, the version, the hardware and the
/// domain.
const NAMES: [&[u8]; 6] = [
    b"Linux",
    b"localhost",
    b"6.18.0",
    b"#1 SMP PREEMPT_DYNAMIC",
    b"x86_64",
    b"(none)",
];

/// @brief `uname(name)`.
///
/// @param context What a system call receives.
///
/// @param arguments The address for the names.
///
/// @return Zero, or that they cannot be written.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [address, ..] = *arguments;
    let mut bytes = [[0; ROOM]; NAMES.len()];
    for (room, name) in bytes.iter_mut().zip(NAMES) {
        for (to, from) in room.iter_mut().zip(name) {
            *to = *from;
        }
    }
    user::store(
        context.space,
        &mut context.effects,
        address,
        bytes.as_flattened(),
    )?;
    Ok(0)
}
