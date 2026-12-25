/*
 * @file rejected.rs
 * @brief The result for a file that the kernel refuses to execute.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief The result for a file that the kernel refuses to execute.

use std::error::Error;
use std::fmt;

use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};
use tailjump_elf::{Errno, Refusal};

/// @brief The file is not a program that Linux would execute on x86-64.
///
/// It serializes to a report of its own, with the schema `tailjump.error/1`.
///
/// @see [`crate::inspect`]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejected(Refusal);

impl Rejected {
    /// @brief Gives the check that failed.
    ///
    /// @return The refusal of the parser.
    #[must_use]
    pub const fn refusal(&self) -> &Refusal {
        &self.0
    }

    /// @brief Gives the error that `execve` would return.
    ///
    /// @return The error number.
    #[must_use]
    pub const fn errno(&self) -> Errno {
        self.0.errno()
    }
}

impl From<Refusal> for Rejected {
    /// @brief Wraps a refusal of the parser.
    ///
    /// @param refusal The check that failed.
    ///
    /// @return The result for the user of this crate.
    fn from(refusal: Refusal) -> Self {
        Self(refusal)
    }
}

impl fmt::Display for Rejected {
    /// @brief Writes the message of the refusal.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl Error for Rejected {}

impl Serialize for Rejected {
    /// @brief Serializes the error report.
    ///
    /// @param serializer Destination.
    ///
    /// @return What the serializer returns.
    ///
    /// @retval `Err(S::Error)` The serializer failed.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut report = serializer.serialize_struct("Rejected", 4)?;
        report.serialize_field("schema", "tailjump.error/1")?;
        report.serialize_field("kind", "refused")?;
        report.serialize_field("errno", &self.errno().to_string())?;
        report.serialize_field("message", &self.0.to_string())?;
        report.end()
    }
}
