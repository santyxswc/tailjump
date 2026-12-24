/*
 * @file refusal.rs
 * @brief Reasons for which execve returns an error.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Reasons for which `execve` returns an error.

use core::error::Error;
use core::fmt;

use crate::header::Header;

/// @brief Error number that `execve` returns for a refused file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Errno {
    /// @brief `ENOEXEC`: not an executable format the kernel knows.
    Enoexec,
    /// @brief `EIO`: a read reached the end of the file too early.
    Eio,
    /// @brief `EINVAL`: a read was asked for at an impossible offset.
    Einval,
}

impl Errno {
    /// @brief Gives the value that Linux uses on x86-64.
    ///
    /// @return The positive error number.
    #[must_use]
    pub const fn code(self) -> i32 {
        match self {
            Self::Eio => 5,
            Self::Enoexec => 8,
            Self::Einval => 22,
        }
    }
}

impl fmt::Display for Errno {
    /// @brief Writes the symbolic name.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Enoexec => "ENOEXEC",
            Self::Eio => "EIO",
            Self::Einval => "EINVAL",
        })
    }
}

/// @brief Why the kernel refuses to execute the file.
///
/// All of these are found before `begin_new_exec`, the point of no return, so
/// the calling process survives and sees an error number.
///
/// @see [`crate::parse`]
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refusal {
    /// @brief The first four bytes are not the ELF magic.
    BadMagic {
        /// @brief The bytes found, zero-padded if the file is shorter.
        found: [u8; 4],
    },
    /// @brief `e_type` is neither `ET_EXEC` nor `ET_DYN`.
    UnsupportedType {
        /// @brief Value of `e_type`.
        value: u16,
    },
    /// @brief `e_machine` is not `EM_X86_64`.
    UnsupportedMachine {
        /// @brief Value of `e_machine`.
        value: u16,
    },
    /// @brief `e_phentsize` is not 56.
    SegmentEntrySize {
        /// @brief Value of `e_phentsize`.
        value: u16,
    },
    /// @brief `e_phnum` is zero, or the table is larger than 64 KiB.
    SegmentCount {
        /// @brief Value of `e_phnum`.
        value: u16,
    },
    /// @brief The program header table is not completely inside the file.
    SegmentTableOutsideFile {
        /// @brief Value of `e_phoff`.
        offset: u64,
        /// @brief Size of the table in bytes.
        size: u64,
        /// @brief Size of the file in bytes.
        file_size: u64,
    },
    /// @brief The size of the interpreter path is outside 2..=4096.
    InterpreterSize {
        /// @brief Index of the program header.
        segment: usize,
        /// @brief Value of `p_filesz`.
        size: u64,
    },
    /// @brief The interpreter path ends at an offset that a signed 64-bit file
    /// position cannot express.
    InterpreterOffset {
        /// @brief Index of the program header.
        segment: usize,
        /// @brief Value of `p_offset`.
        offset: u64,
        /// @brief Value of `p_filesz`.
        size: u64,
    },
    /// @brief The interpreter path extends past the end of the file.
    InterpreterOutsideFile {
        /// @brief Index of the program header.
        segment: usize,
        /// @brief Value of `p_offset`.
        offset: u64,
        /// @brief Value of `p_filesz`.
        size: u64,
        /// @brief Size of the file in bytes.
        file_size: u64,
    },
    /// @brief The last byte of the interpreter path is not NUL.
    InterpreterNotTerminated {
        /// @brief Index of the program header.
        segment: usize,
        /// @brief The last byte.
        last: u8,
    },
}

impl Refusal {
    /// @brief Gives the error that `execve` returns.
    ///
    /// @return The error number.
    ///
    /// @note After `ENOEXEC` the kernel offers the file to its other binary
    /// formats, and a shell may try to run it as a script.
    #[must_use]
    pub const fn errno(&self) -> Errno {
        match self {
            // elf_read() returns EIO for a short read and passes on the EINVAL
            // of rw_verify_area().
            Self::InterpreterOutsideFile { .. } => Errno::Eio,
            Self::InterpreterOffset { .. } => Errno::Einval,
            // load_elf_phdrs() returns NULL on every failure, so a table cut
            // short is ENOEXEC too.
            Self::BadMagic { .. }
            | Self::UnsupportedType { .. }
            | Self::UnsupportedMachine { .. }
            | Self::SegmentEntrySize { .. }
            | Self::SegmentCount { .. }
            | Self::SegmentTableOutsideFile { .. }
            | Self::InterpreterSize { .. }
            | Self::InterpreterNotTerminated { .. } => Errno::Enoexec,
        }
    }
}

impl fmt::Display for Refusal {
    /// @brief Writes a sentence that explains the refusal.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadMagic { found } => write!(
                f,
                "the file starts with {found:02x?} and not with the ELF magic {:02x?}",
                Header::MAGIC
            ),
            Self::UnsupportedType { value } => {
                write!(
                    f,
                    "e_type is {value}, and only 2 (ET_EXEC) and 3 (ET_DYN) can be executed"
                )
            }
            Self::UnsupportedMachine { value } => {
                write!(f, "e_machine is {value} and not 62 (x86-64)")
            }
            Self::SegmentEntrySize { value } => {
                write!(f, "e_phentsize is {value} and not 56")
            }
            Self::SegmentCount { value } => {
                write!(f, "e_phnum is {value}, outside the range from 1 to 1170")
            }
            Self::SegmentTableOutsideFile {
                offset,
                size,
                file_size,
            } => write!(
                f,
                "the program header table ({size} bytes at offset {offset:#x}) is not inside the file of {file_size} bytes"
            ),
            Self::InterpreterSize { segment, size } => write!(
                f,
                "the interpreter path in program header {segment} has {size} bytes, outside the range from 2 to 4096"
            ),
            Self::InterpreterOffset {
                segment,
                offset,
                size,
            } => write!(
                f,
                "the interpreter path in program header {segment} ({size} bytes at offset {offset:#x}) is beyond the largest file offset"
            ),
            Self::InterpreterOutsideFile {
                segment,
                offset,
                size,
                file_size,
            } => write!(
                f,
                "the interpreter path in program header {segment} ({size} bytes at offset {offset:#x}) is not inside the file of {file_size} bytes"
            ),
            Self::InterpreterNotTerminated { segment, last } => write!(
                f,
                "the interpreter path in program header {segment} ends with byte {last:#04x} and not with NUL"
            ),
        }
    }
}

impl Error for Refusal {}
