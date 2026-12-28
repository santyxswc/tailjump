/*
 * @file info.rs
 * @brief The info command.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief The `info` command.

use crate::args::{Format, InfoOptions};
use crate::exit::Exit;
use crate::input;
use crate::output;
use crate::text::Report;

/// @brief Describes a file.
///
/// @param options The arguments of the command.
///
/// @return The exit code.
pub fn run(options: &InfoOptions) -> Exit {
    let (name, file) = match input::open(&options.file, options.max_size) {
        Ok(input) => input,
        Err(exit) => return exit,
    };
    if let Err(exit) = options.sandbox.enter([]) {
        return exit;
    }
    match (tailjump::inspect(&file), options.format) {
        (Ok(inspection), Format::Text) => {
            let report = Report {
                name: &name,
                inspection: &inspection,
            };
            output::finish(output::print(&report.to_string()), Exit::Described)
        }
        (Ok(inspection), Format::Json) => {
            output::finish(output::print_json(&inspection), Exit::Described)
        }
        (Err(rejected), Format::Text) => {
            output::complain(&format!(
                "{name} is not a program that Linux would execute ({}): {rejected}",
                rejected.errno()
            ));
            Exit::Refused
        }
        (Err(rejected), Format::Json) => {
            output::finish(output::print_json(&rejected), Exit::Refused)
        }
    }
}
