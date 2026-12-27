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
    /// @brief `EPERM`: the operation is not permitted.
    Eperm,
    /// @brief `ENOENT`: there is no such file.
    Enoent,
    /// @brief `EBADF`: the descriptor is not open, or not for that.
    Ebadf,
    /// @brief `ENOMEM`: there is no memory or no addresses, or nothing is mapped there.
    Enomem,
    /// @brief `EACCES`: the permissions do not allow it.
    Eacces,
    /// @brief `EFAULT`: an address that the program gave cannot be accessed.
    Efault,
    /// @brief `EEXIST`: there is something there already.
    Eexist,
    /// @brief `ENODEV`: that kind of file cannot be mapped.
    Enodev,
    /// @brief `ENOTDIR`: a file is used as a directory.
    Enotdir,
    /// @brief `EINVAL`: an argument is not valid.
    Einval,
    /// @brief `EMFILE`: the process has too many descriptors.
    Emfile,
    /// @brief `ETXTBSY`: the file is being executed, so it cannot be written.
    Etxtbsy,
    /// @brief `EFBIG`: the file would be too large.
    Efbig,
    /// @brief `ESPIPE`: that kind of file has no position.
    Espipe,
    /// @brief `ENAMETOOLONG`: a path is too long.
    Enametoolong,
    /// @brief `ENOSYS`: there is no such system call.
    Enosys,
    /// @brief `ELOOP`: the file is a symbolic link and must not be.
    Eloop,
    /// @brief `EOVERFLOW`: an offset is too large.
    Eoverflow,
    /// @brief `EOPNOTSUPP`: an option is not supported.
    Eopnotsupp,
}

impl Errno {
    /// @brief Gives the value that Linux uses on x86-64.
    ///
    /// @return The positive error number.
    #[must_use]
    pub const fn code(self) -> u16 {
        match self {
            Self::Eperm => 1,
            Self::Enoent => 2,
            Self::Ebadf => 9,
            Self::Enomem => 12,
            Self::Eacces => 13,
            Self::Efault => 14,
            Self::Eexist => 17,
            Self::Enodev => 19,
            Self::Enotdir => 20,
            Self::Einval => 22,
            Self::Emfile => 24,
            Self::Etxtbsy => 26,
            Self::Efbig => 27,
            Self::Espipe => 29,
            Self::Enametoolong => 36,
            Self::Enosys => 38,
            Self::Eloop => 40,
            Self::Eoverflow => 75,
            Self::Eopnotsupp => 95,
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
            Self::Eperm => "EPERM",
            Self::Enoent => "ENOENT",
            Self::Ebadf => "EBADF",
            Self::Enomem => "ENOMEM",
            Self::Eacces => "EACCES",
            Self::Efault => "EFAULT",
            Self::Eexist => "EEXIST",
            Self::Enodev => "ENODEV",
            Self::Enotdir => "ENOTDIR",
            Self::Einval => "EINVAL",
            Self::Emfile => "EMFILE",
            Self::Etxtbsy => "ETXTBSY",
            Self::Efbig => "EFBIG",
            Self::Espipe => "ESPIPE",
            Self::Enametoolong => "ENAMETOOLONG",
            Self::Enosys => "ENOSYS",
            Self::Eloop => "ELOOP",
            Self::Eoverflow => "EOVERFLOW",
            Self::Eopnotsupp => "EOPNOTSUPP",
        })
    }
}
