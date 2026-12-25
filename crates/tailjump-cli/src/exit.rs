/*
 * @file exit.rs
 * @brief The exit codes of the program.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief The exit codes of the program.

use std::process::ExitCode;

/// @brief How the program ends. The numbers are part of its interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Exit {
    /// @brief The file was described, or the help or version was shown. It says
    /// nothing about whether the file is harmless, or would survive loading.
    Described = 0,
    /// @brief The input could not be read, the output could not be written, or
    /// something failed inside the program.
    Failure = 1,
    /// @brief The arguments are wrong.
    Usage = 2,
    /// @brief The input is not a program that Linux would execute on x86-64.
    /// For a command that needs the memory of the program, also one that is
    /// killed while loading or whose entry point cannot be executed.
    Refused = 3,
    /// @brief The input is larger than `--max-size`.
    LimitExceeded = 4,
    /// @brief The listing ended at a limit, such as `--max-instructions`. What
    /// was written is correct and incomplete.
    Truncated = 5,
}

impl From<Exit> for ExitCode {
    /// @brief Converts to the type that `main` returns.
    ///
    /// @param exit How the program ends.
    ///
    /// @return The same number.
    #[expect(
        clippy::as_conversions,
        reason = "reads the discriminant of a repr(u8) enum"
    )]
    fn from(exit: Exit) -> Self {
        Self::from(exit as u8)
    }
}
