/*
 * @file descriptors.rs
 * @brief The open files of a process.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief The open files of a process.

use alloc::vec::Vec;

use tailjump_core::mem::ObjectId;

use crate::errno::Errno;
use crate::process::Stream;

/// @brief The usual limit of open descriptors (`RLIMIT_NOFILE`).
pub const MOST_DESCRIPTORS: usize = 1024;

/// @brief What the program can do with an open file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// @brief Read it.
    Read,
    /// @brief Read it and write it.
    ReadWrite,
    /// @brief Only close it (`O_PATH`).
    Path,
}

/// @brief A file of the emulator that is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenFile {
    /// @brief Its bytes.
    pub object: ObjectId,
    /// @brief Where the next read or write starts.
    pub position: u64,
    /// @brief What the program can do.
    pub mode: Mode,
    /// @brief Whether the descriptor holds the object, as that of a memfd does.
    /// The other objects are held for as long as the process exists.
    pub holds: bool,
}

/// @brief A socket, which is not connected and never will be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Socket {
    /// @brief `AF_UNIX`, `AF_INET` or `AF_INET6`.
    pub family: u32,
    /// @brief Whether it is of a type that has to be connected.
    pub stream: bool,
}

impl Socket {
    /// @brief Gives the error of sending something without saying where to.
    ///
    /// @return The error.
    pub const fn no_destination(self) -> Errno {
        match self {
            Self { stream: true, .. } => Errno::Epipe,
            Self { family: 1, .. } => Errno::Enotconn,
            Self { .. } => Errno::Edestaddrreq,
        }
    }
}

/// @brief What a descriptor is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Descriptor {
    /// @brief The standard input, which has nothing.
    Input,
    /// @brief One of the outputs.
    Output(Stream),
    /// @brief A file.
    File(OpenFile),
    /// @brief A socket.
    Socket(Socket),
}

/// @brief The descriptors of a process, by number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Descriptors(Vec<Option<Descriptor>>);

/// @brief Turns an argument of a system call into a position of the table.
///
/// @param number The argument. The kernel takes its lower half.
///
/// @return The position.
fn position(number: u64) -> usize {
    usize::try_from(number & 0xffff_ffff).unwrap_or(usize::MAX)
}

impl Descriptors {
    /// @brief The three standard ones.
    ///
    /// @return The table.
    pub fn new() -> Self {
        Self(Vec::from([
            Some(Descriptor::Input),
            Some(Descriptor::Output(Stream::Stdout)),
            Some(Descriptor::Output(Stream::Stderr)),
        ]))
    }

    /// @brief Finds the number that the next descriptor gets.
    ///
    /// @return The lowest one that is free.
    ///
    /// @retval `Err(Errno::Emfile)` There is none.
    pub fn next(&self) -> Result<usize, Errno> {
        let free = self.0.iter().position(Option::is_none);
        let next = free.unwrap_or(self.0.len());
        if next < MOST_DESCRIPTORS {
            Ok(next)
        } else {
            Err(Errno::Emfile)
        }
    }

    /// @brief Opens a descriptor.
    ///
    /// @param descriptor What it is.
    ///
    /// @return Its number.
    ///
    /// @retval `Err(Errno::Emfile)` There are too many.
    pub fn open(&mut self, descriptor: Descriptor) -> Result<u64, Errno> {
        let number = self.next()?;
        let descriptor = Some(descriptor);
        match self.0.get_mut(number) {
            Some(slot) => *slot = descriptor,
            None => self.0.push(descriptor),
        }
        u64::try_from(number).map_err(|_| Errno::Emfile)
    }

    /// @brief Finds a descriptor to know what it is.
    ///
    /// @param number The argument of the system call.
    ///
    /// @return The descriptor.
    ///
    /// @retval `Err(Errno::Ebadf)` It is not open.
    pub fn look(&self, number: u64) -> Result<&Descriptor, Errno> {
        let slot = self.0.get(position(number));
        slot.and_then(Option::as_ref).ok_or(Errno::Ebadf)
    }

    /// @brief Finds a descriptor to work with its content.
    ///
    /// @param number The argument of the system call.
    ///
    /// @return The descriptor.
    ///
    /// @retval `Err(Errno::Ebadf)` It is not open, or only as a path.
    pub fn get(&mut self, number: u64) -> Result<&mut Descriptor, Errno> {
        let slot = self.0.get_mut(position(number));
        match slot.and_then(Option::as_mut) {
            None
            | Some(Descriptor::File(OpenFile {
                mode: Mode::Path, ..
            })) => Err(Errno::Ebadf),
            Some(descriptor) => Ok(descriptor),
        }
    }

    /// @brief Closes a descriptor.
    ///
    /// @param number The argument of the system call.
    ///
    /// @return What it was.
    ///
    /// @retval `Err(Errno::Ebadf)` It is not open.
    pub fn close(&mut self, number: u64) -> Result<Descriptor, Errno> {
        let slot = self.0.get_mut(position(number));
        slot.and_then(Option::take).ok_or(Errno::Ebadf)
    }
}
