/*
 * @file processor.rs
 * @brief The interface that everything able to execute an instruction implements.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The interface that everything able to execute an instruction
//! implements.

use std::error::Error;
use std::fmt;

use crate::{MachineState, Outcome};

/// @brief Who makes a processor. The two do not do the same in everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vendor {
    /// @brief AMD.
    Amd,
    /// @brief Intel.
    Intel,
}

impl Vendor {
    /// @brief Recognizes a vendor.
    ///
    /// @param id What the instruction `cpuid` says.
    ///
    /// @return The vendor, or `None` if it is another one.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "AuthenticAMD" => Some(Self::Amd),
            "GenuineIntel" => Some(Self::Intel),
            _ => None,
        }
    }
}

impl fmt::Display for Vendor {
    /// @brief Writes the name.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Amd => "AMD",
            Self::Intel => "Intel",
        })
    }
}

/// @brief Something that executes one instruction from a given state.
///
/// The rules that an implementation follows, checked by
/// [`crate::contract::check`]:
///
/// * It executes exactly one instruction, or one iteration of an instruction
///   with a `rep` prefix, which is what a processor does under single-step.
/// * Nothing is left from the previous call: the outcome depends on the
///   argument only.
/// * The memory is that of [`crate::REGIONS`], with those permissions, and
///   nothing else is mapped.
/// * It runs in user mode, so a privileged instruction is a general protection
///   exception.
/// * A system call is not executed. The step ends with [`crate::End::SystemCall`]
///   and the state that the kernel would receive: RCX has the address of the
///   next instruction and R11 the flags.
/// * After an exception the state is what the processor has at that moment. It
///   must be the state before the instruction, and the comparison checks it, so
///   an implementation must not restore it by itself.
pub trait Processor {
    /// @brief Short name for the reports and for the list of explanations.
    ///
    /// @return For example `native`.
    fn name(&self) -> &'static str;

    /// @brief What exactly it is, to be recorded with the results.
    ///
    /// @return For example the model of the processor.
    fn model(&self) -> String;

    /// @brief Who made it, if it is a real processor.
    ///
    /// @return The vendor, or `None` for a program and for an unknown vendor.
    fn vendor(&self) -> Option<Vendor> {
        None
    }

    /// @brief Executes one instruction.
    ///
    /// @param before The state before it. RIP points to the instruction.
    ///
    /// @return The state after it, and how it ended.
    ///
    /// @retval `Err(HarnessError)` The instruction could not be executed or its
    /// outcome could not be read. It says nothing about the instruction, and the
    /// next call works.
    fn step(&mut self, before: &MachineState) -> Result<Outcome, HarnessError>;

    /// @brief Executes the next instruction of a sequence.
    ///
    /// The result has to be that of [`Processor::step`]. An implementation that
    /// can continue from what the last call left, without loading it again, does
    /// it, so that the sequence also tests that nothing of it is wrong.
    ///
    /// @param before The state before it. It can be another one than the last
    /// call left, if the processors did not agree on that.
    ///
    /// @return The state after it, and how it ended.
    ///
    /// @retval `Err(HarnessError)` As for [`Processor::step`].
    fn follow(&mut self, before: &MachineState) -> Result<Outcome, HarnessError> {
        self.step(before)
    }
}

/// @brief The machinery around a processor failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessError(pub String);

impl fmt::Display for HarnessError {
    /// @brief Writes the message.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Error for HarnessError {}
