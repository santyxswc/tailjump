/*
 * @file errno.rs
 * @brief The error numbers that system calls return.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The error numbers that system calls return.

use core::fmt;

/// @brief An error number that a system call returns.
///
/// Those that `execve` returns for a file are in [`tailjump_elf::Errno`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Errno {
    /// @brief `EBADF`: the descriptor is not open.
    Ebadf,
    /// @brief `EFAULT`: an address that the program gave cannot be accessed.
    Efault,
    /// @brief `ENOSYS`: there is no such system call.
    Enosys,
}

impl Errno {
    /// @brief Gives the value that Linux uses on x86-64.
    ///
    /// @return The positive error number.
    #[must_use]
    pub const fn code(self) -> u16 {
        match self {
            Self::Ebadf => 9,
            Self::Efault => 14,
            Self::Enosys => 38,
        }
    }

    /// @brief Gives what the program finds in RAX.
    ///
    /// @return The negative error number.
    #[must_use]
    pub fn register(self) -> u64 {
        u64::from(self.code()).wrapping_neg()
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
            Self::Ebadf => "EBADF",
            Self::Efault => "EFAULT",
            Self::Enosys => "ENOSYS",
        })
    }
}
