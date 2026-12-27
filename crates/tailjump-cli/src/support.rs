/*
 * @file support.rs
 * @brief The support command.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The `support` command.

use crate::args::{SupportFormat, SupportOptions};
use crate::exit::Exit;
use crate::output;

/// @brief Lists what the emulator executes.
///
/// @param options The arguments of the command.
///
/// @return The exit code.
pub fn run(options: &SupportOptions) -> Exit {
    let support = tailjump::support();
    let written = match options.format {
        SupportFormat::Md => output::print(&support.to_string()),
        SupportFormat::Json => output::print_json(&support),
    };
    output::finish(written, Exit::Described)
}
