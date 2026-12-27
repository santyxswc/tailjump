/*
 * @file signal.rs
 * @brief The signal that Linux sends for an exception of the processor.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The signal that Linux sends for an exception of the processor.

use core::fmt;

use tailjump_core::exec::Exception;
use tailjump_core::mem::FaultKind;

/// @brief A signal that ends a program unless it handles it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Signal {
    /// @brief `SIGILL`.
    Sigill,
    /// @brief `SIGTRAP`.
    Sigtrap,
    /// @brief `SIGBUS`.
    Sigbus,
    /// @brief `SIGFPE`.
    Sigfpe,
    /// @brief `SIGSEGV`.
    Sigsegv,
}

impl Signal {
    /// @brief Gives the number on x86-64.
    ///
    /// @return The number.
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            Self::Sigill => 4,
            Self::Sigtrap => 5,
            Self::Sigbus => 7,
            Self::Sigfpe => 8,
            Self::Sigsegv => 11,
        }
    }

    /// @brief Tells which signal an exception becomes (`arch/x86/kernel/traps.c`
    /// and `arch/x86/mm/fault.c`).
    ///
    /// @param exception The exception.
    ///
    /// @return The signal.
    #[must_use]
    pub const fn of(exception: &Exception) -> Self {
        match exception {
            Exception::DivideError => Self::Sigfpe,
            Exception::Breakpoint => Self::Sigtrap,
            Exception::InvalidOpcode => Self::Sigill,
            Exception::StackFault { .. } => Self::Sigbus,
            Exception::PageFault(fault) => match fault.kind {
                // The page is mapped, and the file has nothing for it.
                FaultKind::BeyondObject => Self::Sigbus,
                _ => Self::Sigsegv,
            },
            // A general protection fault, and what a later version adds.
            _ => Self::Sigsegv,
        }
    }
}

impl fmt::Display for Signal {
    /// @brief Writes the symbolic name.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Sigill => "SIGILL",
            Self::Sigtrap => "SIGTRAP",
            Self::Sigbus => "SIGBUS",
            Self::Sigfpe => "SIGFPE",
            Self::Sigsegv => "SIGSEGV",
        })
    }
}
