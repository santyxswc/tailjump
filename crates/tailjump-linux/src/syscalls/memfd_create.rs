/*
 * @file memfd_create.rs
 * @brief The system call memfd_create.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief The system call memfd_create.

use super::{Answer, Context, SystemCall, user};
use crate::descriptors::{Descriptor, Mode, OpenFile};
use crate::errno::Errno;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 319,
    support: "without huge pages; the seals are accepted and there is no call to use them",
    run,
};

/// @brief `MFD_CLOEXEC`, `MFD_ALLOW_SEALING`, `MFD_NOEXEC_SEAL` and `MFD_EXEC`.
const FLAGS: u64 = 0b1_1011;

/// @brief `MFD_NOEXEC_SEAL` and `MFD_EXEC`, which exclude each other.
const BOTH: u64 = 0b1_1000;

/// @brief `MFD_NAME_MAX_LEN` and the NUL.
const LONGEST_NAME: usize = 250;

/// @brief `memfd_create(uname, flags)`.
///
/// @param context What a system call receives.
///
/// @param arguments The address of the name, which nothing uses, and the flags.
///
/// @return The descriptor, or why there is none.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [name, flags, ..] = *arguments;
    let flags = flags & 0xffff_ffff;
    if flags & !FLAGS != 0 || flags & BOTH == BOTH {
        return Err(Errno::Einval.into());
    }
    user::string(context.space, name, LONGEST_NAME)?.ok_or(Errno::Einval)?;
    let descriptors = &mut context.process.descriptors;
    descriptors.next()?;
    let object = context.space.create_object(&[])?;
    let number = descriptors.open(Descriptor::File(OpenFile {
        object,
        position: 0,
        mode: Mode::ReadWrite,
        holds: true,
    }))?;
    Ok(number)
}
