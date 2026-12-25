/*
 * @file input.rs
 * @brief Reads the input file within a limit.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Reads the input file within a limit.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use tailjump::escape_data;

use crate::exit::Exit;
use crate::output;

/// @brief Why the input was not read.
#[derive(Debug)]
enum InputError {
    /// @brief The operating system reported an error.
    Io(io::Error),
    /// @brief The file has more bytes than the limit.
    TooLarge,
}

impl From<io::Error> for InputError {
    /// @brief Wraps an error of the operating system.
    ///
    /// @param error The error.
    ///
    /// @return The reason.
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// @brief Reads a whole file, and gives up as soon as it exceeds the limit.
///
/// The limit applies to the bytes that are read and not to the size that the
/// file system reports, which is zero for `/dev/zero` and out of date for a file
/// that grows.
///
/// @param path The file.
///
/// @param limit Largest number of bytes accepted.
///
/// @return The contents.
///
/// @retval `Err(InputError::Io)` The file cannot be opened or read.
///
/// @retval `Err(InputError::TooLarge)` There are more bytes than the limit.
fn read(path: &Path, limit: u64) -> Result<Vec<u8>, InputError> {
    let mut contents = Vec::new();
    // One byte more than the limit tells a file of that size from a larger one.
    let read = File::open(path)?
        .take(limit.saturating_add(1))
        .read_to_end(&mut contents)?;
    if u64::try_from(read).is_ok_and(|read| read <= limit) {
        Ok(contents)
    } else {
        Err(InputError::TooLarge)
    }
}

/// @brief Reads the file of a command, and reports why if it cannot.
///
/// @param path The file.
///
/// @param limit Largest number of bytes accepted, from `--max-size`.
///
/// @return The name of the file, escaped, and its contents.
///
/// @retval `Err(Exit)` It was not read. The error has been reported.
pub fn open(path: &Path, limit: u64) -> Result<(String, Vec<u8>), Exit> {
    // The analyst typed the path, but the author of the sample may have chosen
    // the name.
    let name = escape_data(path.as_os_str().as_encoded_bytes());
    match read(path, limit) {
        Ok(file) => Ok((name, file)),
        Err(InputError::Io(error)) => {
            output::complain(&format!("cannot read {name}: {error}"));
            Err(Exit::Failure)
        }
        Err(InputError::TooLarge) => {
            output::complain(&format!(
                "{name} has more than {limit} bytes, the limit set by --max-size"
            ));
            Err(Exit::LimitExceeded)
        }
    }
}
