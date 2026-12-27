/*
 * @file ioctl.rs
 * @brief The system call ioctl.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The system call ioctl.

use super::{Answer, Context, SystemCall};
use crate::errno::Errno;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 16,
    support: "FIOCLEX, FIONCLEX and FIONBIO, which change nothing; any other one is `ENOTTY`, because no descriptor is a terminal",
    run,
};

/// @brief `ioctl(fd, cmd, arg)`.
///
/// No descriptor is a terminal, which is what a C library asks to decide how
/// it writes. It is the same when the output of a real process goes to a pipe
/// or to a file.
///
/// @param context What a system call receives.
///
/// @param arguments The descriptor, the operation and its argument.
///
/// @return Zero, or why it failed.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [number, operation, argument, ..] = *arguments;
    context.process.descriptors.get(number)?;
    match operation & 0xffff_ffff {
        // FIOCLEX and FIONCLEX. There is no execve that could see it.
        0x5451 | 0x5450 => Ok(0),
        // FIONBIO, which reads an int.
        0x5421 => {
            let mut value = [0; 4];
            let read = context.space.read(argument, &mut value);
            read.map_err(|_| Errno::Efault)?;
            Ok(0)
        }
        _ => Err(Errno::Enotty.into()),
    }
}
