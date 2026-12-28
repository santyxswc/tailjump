/*
 * @file error.rs
 * @brief Why an instruction was not executed.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Why an instruction was not executed.

use alloc::string::String;
use core::error::Error;
use core::fmt;

use crate::mem::{Fault, FaultKind, Limit, WriteError};

/// @brief An exception that the emulated processor raises.
///
/// It is something that the sample did, and an operating system would turn it
/// into a signal. RIP stays on the instruction, except for a breakpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Exception {
    /// @brief #DE: a division by zero, or a quotient that does not fit.
    DivideError,
    /// @brief #BP: the program executed `int3`. It is a trap and not a fault:
    /// the instruction is done, and RIP is at the next one.
    Breakpoint,
    /// @brief #XM: a floating-point operation found something that MXCSR does not
    /// mask. Its flags are there, as in a processor: those of this instruction
    /// and those that were already set. Linux sends `SIGFPE` for it.
    FloatingPoint,
    /// @brief #UD: the bytes are not an instruction, or are `ud2`, or are an
    /// instruction that [`cpuid`](crate::cpu::cpuid) does not announce.
    ///
    /// @note It also covers an encoding of more than 15 bytes, for which a
    /// processor raises #GP: a decoder does not tell one from the other.
    InvalidOpcode,
    /// @brief #SS: an address of the stack is not canonical. It is raised for
    /// the implicit accesses, and for an operand whose base is RSP or RBP and
    /// that has no segment prefix. Linux sends `SIGBUS` for it.
    StackFault {
        /// @brief The first address that is not canonical.
        address: u64,
    },
    /// @brief #GP.
    GeneralProtection(Protection),
    /// @brief #PF: an address that cannot be accessed. Its kind is never
    /// [`FaultKind::NonCanonical`].
    PageFault(Fault),
}

/// @brief What raised a general protection exception.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Protection {
    /// @brief An address is not canonical: of data, of the instruction or of
    /// the target of a branch.
    NonCanonical {
        /// @brief The first address that is not.
        address: u64,
    },
    /// @brief An operand of 128 bits is not at a multiple of 16.
    Misaligned {
        /// @brief Its address.
        address: u64,
    },
    /// @brief The instruction is for the kernel only.
    Privileged,
}

impl Exception {
    /// @brief Gives the exception for an access that memory refused.
    ///
    /// @param fault What memory answered.
    ///
    /// @param stack Whether the access goes through the stack segment.
    ///
    /// @return The exception.
    pub(super) const fn access(fault: Fault, stack: bool) -> Self {
        let address = fault.address;
        match fault.kind {
            FaultKind::NonCanonical if stack => Self::StackFault { address },
            FaultKind::NonCanonical => {
                Self::GeneralProtection(Protection::NonCanonical { address })
            }
            FaultKind::Unmapped | FaultKind::Protection { .. } | FaultKind::BeyondObject => {
                Self::PageFault(fault)
            }
        }
    }
}

impl fmt::Display for Exception {
    /// @brief Writes a sentence that explains the exception.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DivideError => {
                f.write_str("divide error: the divisor is zero or the quotient does not fit")
            }
            Self::Breakpoint => f.write_str("breakpoint: the program executed `int3`"),
            Self::FloatingPoint => {
                f.write_str("floating-point exception: MXCSR does not mask what an operation found")
            }
            Self::InvalidOpcode => f.write_str(
                "invalid opcode: the bytes are not an instruction of the emulated processor",
            ),
            Self::StackFault { address } => {
                write!(f, "stack fault: address {address:#x} is not canonical")
            }
            Self::GeneralProtection(Protection::NonCanonical { address }) => {
                write!(
                    f,
                    "general protection: address {address:#x} is not canonical"
                )
            }
            Self::GeneralProtection(Protection::Misaligned { address }) => {
                write!(
                    f,
                    "general protection: address {address:#x} is not a multiple of 16"
                )
            }
            Self::GeneralProtection(Protection::Privileged) => {
                f.write_str("general protection: the instruction is privileged")
            }
            Self::PageFault(fault) => write!(f, "page fault: {fault}"),
        }
    }
}

impl Error for Exception {}

/// @brief Why an instruction was not executed. Nothing has changed, except RIP
/// after [`Exception::Breakpoint`] and the flags of MXCSR after
/// [`Exception::FloatingPoint`].
///
/// Only the first case belongs to the emulated machine. The other two say
/// something about the emulator, and must not be shown to the sample as faults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepError {
    /// @brief The processor raises an exception.
    Exception(Exception),
    /// @brief The instruction is valid, and the engine does not execute it.
    Unsupported {
        /// @brief Size of the encoding in bytes.
        length: u8,
        /// @brief Name of the instruction, without prefixes and operands.
        mnemonic: String,
    },
    /// @brief A write needs more memory of the host than was granted.
    Limit(Limit),
}

impl StepError {
    /// @brief Gives the error for a write that was not done.
    ///
    /// @param error What memory answered.
    ///
    /// @param stack Whether the access goes through the stack segment.
    ///
    /// @return The error.
    pub(super) const fn write(error: WriteError, stack: bool) -> Self {
        match error {
            WriteError::Fault(fault) => Self::Exception(Exception::access(fault, stack)),
            WriteError::Limit(limit) => Self::Limit(limit),
        }
    }
}

impl fmt::Display for StepError {
    /// @brief Writes a sentence that explains the error.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exception(exception) => exception.fmt(f),
            Self::Unsupported { length, mnemonic } => write!(
                f,
                "the emulator does not execute this form of `{mnemonic}` ({length} bytes)"
            ),
            Self::Limit(limit) => limit.fmt(f),
        }
    }
}

impl Error for StepError {}

impl From<Exception> for StepError {
    /// @brief Wraps an exception.
    ///
    /// @param exception The exception.
    ///
    /// @return The error.
    fn from(exception: Exception) -> Self {
        Self::Exception(exception)
    }
}
