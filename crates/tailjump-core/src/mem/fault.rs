/*
 * @file fault.rs
 * @brief Why an access fails.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Why an access fails.

use core::error::Error;
use core::fmt;

use super::limit::Limit;

/// @brief What an access does with the bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Access {
    /// @brief Reads them as data.
    Read,
    /// @brief Writes them.
    Write,
    /// @brief Fetches them as instructions.
    Execute,
}

impl fmt::Display for Access {
    /// @brief Writes the access as a verb.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Execute => "execute",
        })
    }
}

/// @brief An access that the emulated machine does not allow.
///
/// It is something that happened to the sample, not to the emulator. An
/// exhausted limit is not a fault: see [`WriteError`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fault {
    /// @brief Address of the first byte that cannot be accessed.
    pub address: u64,
    /// @brief What is wrong with it.
    pub kind: FaultKind,
}

/// @brief What is wrong with the address of a [`Fault`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FaultKind {
    /// @brief The address is not canonical. The processor raises a general
    /// protection exception and not a page fault.
    NonCanonical,
    /// @brief Nothing is mapped there.
    Unmapped,
    /// @brief The mapping does not have the permission.
    Protection {
        /// @brief The access that was attempted.
        access: Access,
    },
    /// @brief The mapping goes on, and the object behind it has ended before
    /// this page. Linux sends `SIGBUS` for it.
    BeyondObject,
}

impl fmt::Display for Fault {
    /// @brief Writes a sentence that explains the fault.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let address = self.address;
        match self.kind {
            FaultKind::NonCanonical => write!(f, "address {address:#x} is not canonical"),
            FaultKind::Unmapped => write!(f, "nothing is mapped at {address:#x}"),
            FaultKind::Protection { access } => {
                write!(f, "no permission to {access} at {address:#x}")
            }
            FaultKind::BeyondObject => {
                write!(f, "the mapped object ends before the page of {address:#x}")
            }
        }
    }
}

impl Error for Fault {}

/// @brief Why a write to memory was not done.
///
/// The two cases are apart because they end in different places: the sample may
/// handle a fault, and an exhausted limit ends the analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WriteError {
    /// @brief The emulated machine does not allow it.
    Fault(Fault),
    /// @brief It needs more memory of the host than was granted.
    Limit(Limit),
}

impl fmt::Display for WriteError {
    /// @brief Writes the sentence of the cause.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fault(fault) => fault.fmt(f),
            Self::Limit(limit) => limit.fmt(f),
        }
    }
}

impl Error for WriteError {}

impl From<Fault> for WriteError {
    /// @brief Wraps a fault.
    ///
    /// @param fault The fault.
    ///
    /// @return The error.
    fn from(fault: Fault) -> Self {
        Self::Fault(fault)
    }
}

impl From<Limit> for WriteError {
    /// @brief Wraps a limit.
    ///
    /// @param limit The limit.
    ///
    /// @return The error.
    fn from(limit: Limit) -> Self {
        Self::Limit(limit)
    }
}
