/*
 * @file main.rs
 * @brief Entry point of the command line.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Command line of tailjump.
//!
//! It parses the arguments, reads the input, confines itself, writes the output
//! and sets the exit code. Everything said about the file comes from the `tailjump` library.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::unreachable,
    clippy::todo,
    clippy::unimplemented,
    clippy::as_conversions,
    // They panic when the output is closed. The `output` module does not.
    clippy::print_stdout,
    clippy::print_stderr
)]

mod args;
mod disasm;
mod doctor;
mod exit;
mod info;
mod input;
mod observing;
mod output;
mod run;
mod sandbox;
mod support;
mod text;
mod unpack;

use std::process::ExitCode;

use clap::Parser;
use clap::error::ErrorKind;

use crate::args::{Arguments, Command};
use crate::exit::Exit;

/// @brief Runs the command given in the arguments.
///
/// @return The exit code. See [`Exit`].
fn main() -> ExitCode {
    let exit = match Arguments::try_parse() {
        Ok(arguments) => match arguments.command {
            Command::Info(options) => info::run(&options),
            Command::Disasm(options) => disasm::run(&options),
            Command::Run(options) => run::run(&options),
            Command::Unpack(options) => unpack::run(&options),
            Command::Support(options) => support::run(&options),
            Command::Doctor(options) => doctor::run(&options),
        },
        Err(error) => explain(&error),
    };
    exit.into()
}

/// @brief Handles what the argument parser does not turn into a command: help,
/// version and usage errors.
///
/// The arguments can be hostile. In `tailjump info *` the author of a sample
/// chose its name, and the message of the parser repeats it.
///
/// @param error Result of the argument parser.
///
/// @return The exit code.
fn explain(error: &clap::Error) -> Exit {
    let text = error.render().to_string();
    match error.kind() {
        ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => {
            output::finish(output::print(&text), Exit::Described)
        }
        ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
            output::print_error(&text);
            Exit::Usage
        }
        _ => {
            // The first paragraph is the message; hints and usage follow.
            let message = text.split("\n\n").next().unwrap_or_default();
            let message = message.strip_prefix("error: ").unwrap_or(message);
            output::complain(&format!("{message} (see tailjump --help)"));
            Exit::Usage
        }
    }
}
