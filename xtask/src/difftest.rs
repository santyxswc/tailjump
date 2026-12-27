/*
 * @file difftest.rs
 * @brief Runs the comparison of the reference processors.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Runs the comparison of the reference processors.
//!
//! The campaign is an example of the crate `difftest`. This crate does not
//! depend on it, so that the other tasks do not have to compile Unicorn.

use std::process::Command;

use crate::workspace;

/// @brief Runs `cargo xtask difftest`.
///
/// @param args Arguments after the subcommand, which the example reads.
///
/// @return Nothing. The example prints the report.
///
/// @retval `Err(_)` It cannot be compiled, or it failed.
pub fn run(args: &[String]) -> Result<(), String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = Command::new(cargo)
        .current_dir(workspace::root()?)
        .args(command(args))
        .status()
        .map_err(|error| format!("cannot run cargo: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("difftest failed".to_owned())
    }
}

/// @brief Builds the command line for cargo.
///
/// @param args Arguments for the example.
///
/// @return The arguments. Unicorn is left out if it takes no part, because it
/// needs a C compiler and CMake.
fn command(args: &[String]) -> Vec<&str> {
    let mut command = vec!["run", "--quiet", "--locked", "--package", "difftest"];
    let native = args
        .windows(2)
        .any(|pair| pair == ["--reference", "native"]);
    if !native && !args.iter().any(|arg| arg == "--write-doc") {
        command.extend(["--features", "unicorn"]);
    }
    command.extend(["--example", "campaign", "--"]);
    command.extend(args.iter().map(String::as_str));
    command
}

#[cfg(test)]
mod tests {
    use super::command;

    #[test]
    fn unicorn_is_compiled_only_if_it_is_needed() {
        let has_feature = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(ToString::to_string).collect();
            let command = command(&args);
            assert!(command.ends_with(&args.iter().map(String::as_str).collect::<Vec<_>>()));
            command.contains(&"unicorn")
        };
        assert!(has_feature(&[]));
        assert!(has_feature(&["--reference", "both", "--cases", "5"]));
        assert!(!has_feature(&["--cases", "5", "--reference", "native"]));
        assert!(!has_feature(&["--write-doc"]));
    }
}
