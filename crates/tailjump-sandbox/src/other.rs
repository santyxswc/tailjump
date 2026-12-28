/*
 * @file other.rs
 * @brief The systems without confinement.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 0.7.0
 * @copyright Apache-2.0
 */

//! @brief The systems without confinement.

use std::convert::Infallible;
use std::io::{self, Write};
use std::path::Path;

use crate::{Landlock, Unavailable};

/// @brief A file without a name, which this system does not have.
#[derive(Debug)]
pub struct UnnamedFile(Infallible);

impl UnnamedFile {
    /// @brief Fails.
    ///
    /// @param _path The name that it would have.
    ///
    /// @return Never.
    ///
    /// @retval `Err(io::Error)` Always.
    pub fn create(_path: &Path) -> io::Result<Self> {
        Err(io::ErrorKind::Unsupported.into())
    }

    /// @brief There is no file to give a name to.
    ///
    /// @return Never.
    ///
    /// @retval `Err(io::Error)` Never.
    pub fn publish(self) -> io::Result<()> {
        match self.0 {}
    }
}

impl Write for UnnamedFile {
    /// @brief There is no file to write to.
    ///
    /// @param _buf The bytes.
    ///
    /// @return Never.
    ///
    /// @retval `Err(io::Error)` Never.
    fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
        match self.0 {}
    }

    /// @brief There is no file to write to.
    ///
    /// @return Never.
    ///
    /// @retval `Err(io::Error)` Never.
    fn flush(&mut self) -> io::Result<()> {
        match self.0 {}
    }
}

/// @brief Says which kernel this is.
///
/// @return Nothing.
#[must_use]
pub const fn kernel_release() -> Option<String> {
    None
}

/// @brief Says whether the process can never gain privileges.
///
/// @return False, because this system has no such thing.
#[must_use]
pub const fn no_new_privs() -> bool {
    false
}

/// @brief Fails.
///
/// @param _files The files.
///
/// @return Never.
///
/// @retval `Err(Unavailable)` Always.
pub fn restrict_files<'a>(
    _files: impl IntoIterator<Item = &'a UnnamedFile>,
) -> Result<Landlock, Unavailable> {
    Err(Unavailable::System)
}

/// @brief Fails.
///
/// @param _publish Whether a file can get its name.
///
/// @return Never.
///
/// @retval `Err(Unavailable)` Always.
pub const fn restrict_calls(_publish: bool) -> Result<(), Unavailable> {
    Err(Unavailable::System)
}
