/*
 * @file user.rs
 * @brief Access to the memory of the program for the system calls.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Access to the memory of the program for the system calls.

use alloc::vec;
use alloc::vec::Vec;

use tailjump_core::mem::{Access, AddressSpace, ObjectId, PageSpan, WriteError};

use super::Failure;
use crate::effects::{Effect, Effects};
use crate::errno::Errno;

/// @brief `MAX_RW_COUNT`: the most that one call reads or writes, `INT_MAX`
/// rounded down to a page.
const MOST: u64 = 0x7fff_f000;

/// @brief Bytes that are copied at once.
const CHUNK: usize = 4096;

/// @brief Turns a length into a number of the program.
///
/// @param length The length.
///
/// @return The same number.
pub fn wide(length: usize) -> u64 {
    u64::try_from(length).unwrap_or(u64::MAX)
}

/// @brief Cuts a size to what is copied at once.
///
/// @param size The size.
///
/// @return The size of the next piece.
fn piece(size: u64) -> usize {
    usize::try_from(size).unwrap_or(CHUNK).min(CHUNK)
}

/// @brief Finds how much of a buffer of the program can be used.
///
/// @param space The memory.
///
/// @param address Address of the buffer.
///
/// @param count Its size.
///
/// @param access What will be done with it.
///
/// @return The size of its first part that is accessible. It is zero only if
/// the buffer is empty.
///
/// @retval `Err(Errno::Efault)` Not even its first byte is, or it does not end
/// below the last address of a program (`access_ok`).
pub fn usable(
    space: &AddressSpace,
    address: u64,
    count: u64,
    access: Access,
) -> Result<u64, Errno> {
    in_bounds(space, address, count)?;
    let count = count.min(MOST);
    let usable = space.accessible_prefix(address, count, access);
    if usable == 0 && count > 0 {
        return Err(Errno::Efault);
    }
    Ok(usable)
}

/// @brief Checks that a buffer is below the last address of a program, mapped or
/// not (`access_ok`).
///
/// @param space The memory.
///
/// @param address Address of the buffer.
///
/// @param count Its size.
///
/// @return Nothing.
///
/// @retval `Err(Errno::Efault)` It is not.
pub fn in_bounds(space: &AddressSpace, address: u64, count: u64) -> Result<(), Errno> {
    let top = space.bounds().usable().end();
    match address.checked_add(count) {
        Some(end) if end <= top => Ok(()),
        _ => Err(Errno::Efault),
    }
}

/// @brief Reads a string that ends in NUL.
///
/// @param space The memory.
///
/// @param address Its address.
///
/// @param most The most bytes that it can have, with the NUL.
///
/// @return The string without the NUL, or `None` if it is longer.
///
/// @retval `Err(Errno::Efault)` There is no NUL before the first byte that
/// cannot be read.
pub fn string(space: &AddressSpace, address: u64, most: usize) -> Result<Option<Vec<u8>>, Errno> {
    let readable = space.accessible_prefix(address, wide(most), Access::Read);
    let readable = usize::try_from(readable).unwrap_or(most);
    let mut bytes = vec![0; readable.min(most)];
    space.read(address, &mut bytes).map_err(|_| Errno::Efault)?;
    match bytes.iter().position(|byte| *byte == 0) {
        Some(end) => {
            bytes.truncate(end);
            Ok(Some(bytes))
        }
        None if bytes.len() < most => Err(Errno::Efault),
        None => Ok(None),
    }
}

/// @brief Copies bytes of the program to somewhere else, a piece at a time.
///
/// @param space The memory.
///
/// @param address Address of the bytes.
///
/// @param count How many. All of them have to be readable.
///
/// @param take Receives how far from the start each piece is, and the piece.
///
/// @return The count.
///
/// @retval `Err(Failure)` What the receiver returned.
pub fn copy_from(
    space: &mut AddressSpace,
    address: u64,
    count: u64,
    mut take: impl FnMut(&mut AddressSpace, u64, &[u8]) -> Result<(), Failure>,
) -> Result<u64, Failure> {
    let mut buffer = [0; CHUNK];
    let mut done: u64 = 0;
    while done < count {
        let size = piece(count.saturating_sub(done));
        let bytes = buffer.get_mut(..size).unwrap_or_default();
        space
            .read(address.saturating_add(done), bytes)
            .map_err(|_| Errno::Efault)?;
        take(space, done, bytes)?;
        done = done.saturating_add(wide(size));
    }
    Ok(count)
}

/// @brief Writes bytes to the memory of the program.
///
/// @param space The memory.
///
/// @param effects Receives what is written.
///
/// @param address Where.
///
/// @param bytes The bytes.
///
/// @return Nothing.
///
/// @retval `Err(Failure)` It cannot be written, or the emulator does not grant
/// the memory.
pub fn store(
    space: &mut AddressSpace,
    effects: &mut Effects<'_>,
    address: u64,
    bytes: &[u8],
) -> Result<(), Failure> {
    let mut next = address;
    let tell = |span: PageSpan| {
        let address = Some(next);
        next = next.saturating_add(wide(span.length));
        effects.tell(Effect::Write { address, span });
    };
    space
        .write_with(address, bytes, tell)
        .map_err(|error| match error {
            WriteError::Limit(limit) => limit.into(),
            WriteError::Fault(_) => Errno::Efault.into(),
        })
}

/// @brief Reads a file into the memory of the program.
///
/// @param space The memory.
///
/// @param effects Receives what is written.
///
/// @param object The bytes of the file.
///
/// @param position Where to start.
///
/// @param address Address of the buffer.
///
/// @param count Its size.
///
/// @return The bytes that were read: fewer than the buffer has if the file ends,
/// or if only the start of the buffer can be written.
///
/// @retval `Err(Failure)` The buffer cannot be written, or the emulator does not
/// grant the memory.
pub fn read_file(
    space: &mut AddressSpace,
    effects: &mut Effects<'_>,
    object: ObjectId,
    position: u64,
    address: u64,
    count: u64,
) -> Result<u64, Failure> {
    in_bounds(space, address, count)?;
    let rest = space.object_size(object)?.saturating_sub(position);
    let count = usable(space, address, count.min(rest), Access::Write)?;
    let mut buffer = [0; CHUNK];
    let mut done: u64 = 0;
    while done < count {
        let size = piece(count.saturating_sub(done));
        let bytes = buffer.get_mut(..size).unwrap_or_default();
        space.read_object(object, position.saturating_add(done), bytes)?;
        store(space, effects, address.saturating_add(done), bytes)?;
        done = done.saturating_add(wide(size));
    }
    Ok(count)
}
