/*
 * @file write.rs
 * @brief The system call write.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The system call write.

use tailjump_core::mem::Access;

use super::{Answer, Context, End, SystemCall};
use crate::errno::Errno;
use crate::process::Stream;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 1,
    support: "descriptors 1 and 2, whose output is captured; the others are not open",
    run,
};

/// @brief `MAX_RW_COUNT`: the most that one call writes, `INT_MAX` rounded down
/// to a page.
const MOST: u64 = 0x7fff_f000;

/// @brief Bytes that are copied at once.
const CHUNK: usize = 4096;

/// @brief `write(fd, buf, count)`, as if both descriptors were ordinary files:
/// if only the start of the buffer can be read, that part is written.
///
/// @param context What a system call receives.
///
/// @param arguments The descriptor, the address and the count.
///
/// @return The bytes written, or why none was.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [descriptor, address, count, ..] = *arguments;
    // The kernel takes the lower half of the descriptor.
    let stream = match descriptor & 0xffff_ffff {
        1 => Stream::Stdout,
        2 => Stream::Stderr,
        _ => return Answer::Error(Errno::Ebadf),
    };
    // `access_ok`: the whole buffer has to be below the end of the addresses of
    // a program, mapped or not.
    let top = context.space.bounds().usable().end();
    if address.checked_add(count).is_none_or(|end| end > top) {
        return Answer::Error(Errno::Efault);
    }
    let count = count.min(MOST);
    let readable = context
        .space
        .accessible_prefix(address, count, Access::Read);
    if readable == 0 && count > 0 {
        return Answer::Error(Errno::Efault);
    }

    let output = &mut context.process.output;
    let mut done: u64 = 0;
    let mut buffer = [0; CHUNK];
    while done < readable {
        if output.room() == 0 {
            return Answer::End(End::OutputLimit);
        }
        let size = readable.saturating_sub(done);
        let size = usize::try_from(size).unwrap_or(CHUNK).min(CHUNK);
        let size = size.min(output.room());
        let piece = buffer.get_mut(..size).unwrap_or_default();
        let from = address.saturating_add(done);
        if context.space.read(from, piece).is_err() {
            // The check above rules this out.
            return Answer::Error(Errno::Efault);
        }
        output.push(stream, piece);
        done = done.saturating_add(u64::try_from(size).unwrap_or(u64::MAX));
    }
    Answer::Value(readable)
}
