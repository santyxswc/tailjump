/*
 * @file error.rs
 * @brief Why a file was not loaded.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Why a file was not loaded.

use core::error::Error;
use core::fmt;

use tailjump_core::mem::{Limit, MapError, WriteError};
use tailjump_elf::LoadFailure;

/// @brief Why a file was not loaded.
///
/// All but [`LoadError::Limit`] are what happens on Linux: the kernel has
/// already replaced the process and kills it with `SIGSEGV`. An error number
/// that `execve` returns is a [`tailjump_elf::Refusal`] and comes from
/// [`tailjump_elf::parse`], before this.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LoadError {
    /// @brief The headers alone say that the kernel kills the process.
    Failure(LoadFailure),
    /// @brief There is no free range for a position-independent image
    /// (`ENOMEM` inside the kernel).
    NoFreeRange {
        /// @brief Size of the image in bytes, in whole pages.
        size: u64,
    },
    /// @brief The first segment goes to a fixed address and something is mapped
    /// there, such as the stack (`EEXIST` inside the kernel).
    Occupied {
        /// @brief Index of the program header.
        segment: usize,
        /// @brief Address of the segment.
        address: u64,
    },
    /// @brief At the base address that was chosen, a segment falls outside the
    /// usable addresses (`ENOMEM`, `EPERM` or `EINVAL` inside the kernel).
    Unmappable {
        /// @brief Index of the program header.
        segment: usize,
        /// @brief Address of the segment, with the bias.
        address: u64,
    },
    /// @brief At the base address that was chosen, the entry point is outside
    /// the address space, and there is no interpreter (`EINVAL` inside the
    /// kernel).
    EntryOutside {
        /// @brief The entry point, with the bias.
        entry: u64,
    },
    /// @brief The file asks for more than the emulator grants. It says nothing
    /// about what Linux would do.
    Limit(Limit),
}

impl LoadError {
    /// @brief Tells what the error is about.
    ///
    /// @return `true` if Linux kills the process, `false` if a limit of the
    /// emulator was exceeded.
    #[must_use]
    pub const fn is_kill(&self) -> bool {
        !matches!(self, Self::Limit(_))
    }

    /// @brief Translates a mapping that was not made.
    ///
    /// @param segment Index of the program header.
    ///
    /// @param address Address of the segment.
    ///
    /// @param error What the address space said.
    ///
    /// @return The error.
    pub(super) const fn from_map(segment: usize, address: u64, error: &MapError) -> Self {
        match error {
            MapError::Limit(limit) => Self::Limit(*limit),
            // Every mapping replaces what is there, the offsets were checked
            // before and the object exists, so what is left is the range.
            _ => Self::Unmappable { segment, address },
        }
    }

    /// @brief Translates a page that was not cleared.
    ///
    /// @param segment Index of the program header.
    ///
    /// @param address Address of the segment.
    ///
    /// @param error What the address space said.
    ///
    /// @return The error.
    pub(super) const fn from_write(segment: usize, address: u64, error: &WriteError) -> Self {
        match error {
            WriteError::Limit(limit) => Self::Limit(*limit),
            WriteError::Fault(_) => Self::Unmappable { segment, address },
        }
    }
}

impl fmt::Display for LoadError {
    /// @brief Writes a sentence that explains the error.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Failure(failure) => failure.fmt(f),
            Self::NoFreeRange { size } => {
                write!(f, "there is no free range for an image of {size:#x} bytes")
            }
            Self::Occupied { segment, address } => write!(
                f,
                "segment {segment} goes to address {address:#x}, where something is mapped"
            ),
            Self::Unmappable { segment, address } => write!(
                f,
                "segment {segment} falls at address {address:#x}, and it cannot be mapped there"
            ),
            Self::EntryOutside { entry } => write!(
                f,
                "the entry point falls at {entry:#x}, outside the address space"
            ),
            Self::Limit(limit) => limit.fmt(f),
        }
    }
}

impl Error for LoadError {}

impl From<LoadFailure> for LoadError {
    /// @brief Wraps a failure that the headers predict.
    ///
    /// @param failure The failure.
    ///
    /// @return The error.
    fn from(failure: LoadFailure) -> Self {
        Self::Failure(failure)
    }
}

impl From<Limit> for LoadError {
    /// @brief Wraps a limit.
    ///
    /// @param limit The limit.
    ///
    /// @return The error.
    fn from(limit: Limit) -> Self {
        Self::Limit(limit)
    }
}
