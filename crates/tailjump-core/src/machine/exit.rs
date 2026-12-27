/*
 * @file exit.rs
 * @brief Why a run returns, and what bounds it.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Why a run returns, and what bounds it.

use alloc::string::String;
use core::error::Error;
use core::fmt;
use core::num::NonZeroU64;

use crate::exec::{Exception, StepError};
use crate::mem::Limit;

/// @brief How long a run can be. Every iteration of a repeated string
/// instruction counts as one instruction.
///
/// It is not a part of the machine, so going back to a snapshot does not give
/// back what was spent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Budget {
    /// @brief Instructions that can still be executed. A run takes away those it
    /// executes.
    pub instructions: u64,
    /// @brief Instructions after which a run returns to let the caller look at
    /// the clock. A run does not change it.
    pub slice: NonZeroU64,
}

impl Budget {
    /// @brief A budget without time slices.
    ///
    /// @param instructions Instructions that can be executed.
    ///
    /// @return The budget.
    #[must_use]
    pub const fn new(instructions: u64) -> Self {
        let slice = NonZeroU64::MAX;
        Self {
            instructions,
            slice,
        }
    }
}

/// @brief A budget that is exhausted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Exhausted {
    /// @brief [`Budget::instructions`].
    Instructions,
    /// @brief One of the limits of the memory.
    Memory(Limit),
}

impl fmt::Display for Exhausted {
    /// @brief Writes a sentence that explains which one it is.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Instructions => f.write_str("the instruction budget is exhausted"),
            Self::Memory(limit) => limit.fmt(f),
        }
    }
}

impl Error for Exhausted {}

/// @brief Why a run returned.
///
/// The machine is at rest whatever the reason is, and running it again
/// continues where it was. After [`Exit::Exception`], [`Exit::Unsupported`] and
/// [`Exit::Limit`] RIP is at an instruction that was not executed, so without a
/// change in between the answer will be the same.
///
/// There is no exit for the end of the program: a processor does not have one.
/// It is the answer of the simulated system to a system call or to an
/// exception.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum Exit<S> {
    /// @brief The program calls the kernel, and the caller has to answer. RIP
    /// is at the next instruction.
    Syscall,
    /// @brief The processor raises an exception.
    Exception(Exception),
    /// @brief The instruction is valid, and the engine does not execute it.
    Unsupported {
        /// @brief Size of the encoding in bytes.
        length: u8,
        /// @brief Name of the instruction, without prefixes and operands.
        mnemonic: String,
    },
    /// @brief A budget is exhausted.
    Limit(Exhausted),
    /// @brief A hook asked to stop, and this is what it said.
    Hook(S),
    /// @brief [`Budget::slice`] instructions were executed.
    Slice,
}

impl<S> From<StepError> for Exit<S> {
    /// @brief Turns the reason of an instruction into the one of the run.
    ///
    /// @param error Why the instruction was not executed.
    ///
    /// @return The exit.
    fn from(error: StepError) -> Self {
        match error {
            StepError::Exception(exception) => Self::Exception(exception),
            StepError::Unsupported { length, mnemonic } => Self::Unsupported { length, mnemonic },
            StepError::Limit(limit) => Self::Limit(Exhausted::Memory(limit)),
        }
    }
}
