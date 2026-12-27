/*
 * @file support.rs
 * @brief Writes the list of what the emulator executes.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Writes the list of what the emulator executes.

use std::fs;
use std::path::Path;

use crate::workspace;

/// @brief Where the list is, from the root of the workspace.
const FILE: &str = "docs/support/x86-64-linux.md";

/// @brief Writes the list, or checks that it is up to date.
///
/// @param args Nothing, or `--check` to change no file.
///
/// @return Nothing.
///
/// @retval `Err(String)` The arguments are wrong, the file cannot be read or
/// written, or it says something else than the code.
pub fn run(args: &[String]) -> Result<(), String> {
    let check = match args {
        [] => false,
        [option] if option == "--check" => true,
        _ => return Err("support takes --check and nothing else".to_owned()),
    };
    let path = workspace::root()?.join(FILE);
    let list = tailjump::support().to_string();
    if check {
        let written = fs::read_to_string(&path).map_err(|error| format!("{FILE}: {error}"))?;
        // Git can change the line breaks when it checks a file out.
        if written.replace("\r\n", "\n") != list {
            return Err(format!("{FILE} is out of date, run `cargo xtask support`"));
        }
        println!("support: {FILE} is up to date");
        return Ok(());
    }
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory).map_err(|error| describe(directory, &error))?;
    }
    fs::write(&path, list).map_err(|error| describe(&path, &error))?;
    println!("support: wrote {FILE}");
    Ok(())
}

/// @brief Explains why a path was not written.
///
/// @param path The path.
///
/// @param error What the operating system said.
///
/// @return The explanation.
fn describe(path: &Path, error: &std::io::Error) -> String {
    format!("{}: {error}", path.display())
}
