/*
 * @file bench.rs
 * @brief Compiles the measurement of the speed as a release, and runs it.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 0.7.0
 * @copyright Apache-2.0
 */

//! @brief Compiles the measurement of the speed as a release, and runs it.
//!
//! The measurement is the crate `bench`. This one is not compiled with
//! optimizations, and does not depend on Unicorn.

use std::fs;
use std::process::Command;

use crate::{matrix, processes, workspace};

/// @brief The document with the results.
pub const DOCUMENT: &str = "docs/performance.md";

/// @brief What the arguments ask for.
#[derive(Debug, Default, PartialEq, Eq)]
struct Options {
    /// @brief The only processor that it can use.
    cpu: Option<u32>,
    /// @brief Whether to measure Unicorn.
    unicorn: bool,
    /// @brief Whether to measure whole processes, with other emulators.
    rivals: bool,
    /// @brief Whether to put the tables in the document.
    write: bool,
    /// @brief The other arguments.
    rest: Vec<String>,
}

/// @brief Separates the arguments that are for this task.
///
/// @param args Arguments after the subcommand.
///
/// @return What they ask for. The crate `bench` reads the rest.
///
/// @retval `Err(_)` `--cpu` has no number.
fn options(args: &[String]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--unicorn" => options.unicorn = true,
            "--rivals" => options.rivals = true,
            "--write-doc" => options.write = true,
            "--cpu" => {
                let number = args.next().and_then(|number| number.parse().ok());
                options.cpu = Some(number.ok_or("--cpu needs the number of a processor")?);
            }
            _ => options.rest.push(arg.clone()),
        }
    }
    Ok(options)
}

/// @brief Runs `cargo xtask bench`.
///
/// @param args Arguments after the subcommand.
///
/// @return Nothing. The tables are printed.
///
/// @retval `Err(_)` It cannot be compiled, or it failed.
pub fn run(args: &[String]) -> Result<(), String> {
    let options = options(args)?;
    let root = workspace::root()?;
    if options.rivals {
        if options.unicorn || !options.rest.is_empty() {
            return Err("--rivals only goes with --cpu and --write-doc".to_owned());
        }
        return processes::run(&root, options.cpu, options.write);
    }
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut build = Command::new(cargo);
    build.current_dir(&root);
    build.args(["build", "--release", "--quiet", "--locked", "-p", "bench"]);
    if options.unicorn {
        build.args(["--features", "bench/unicorn"]);
    }
    let status = build
        .status()
        .map_err(|error| format!("cannot run cargo: {error}"))?;
    if !status.success() {
        return Err("bench cannot be compiled".to_owned());
    }

    let target = std::env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into());
    let program = root.join(target).join("release/bench");
    let mut command = if let Some(cpu) = options.cpu {
        let mut command = Command::new("taskset");
        command.arg("-c").arg(cpu.to_string()).arg(&program);
        command
    } else {
        Command::new(&program)
    };
    let output = command
        .current_dir(&root)
        .args(&options.rest)
        .stderr(std::process::Stdio::inherit())
        .output()
        .map_err(|error| format!("cannot run {}: {error}", program.display()))?;
    let text = String::from_utf8_lossy(&output.stdout);
    println!("{text}");
    if !output.status.success() {
        return Err("bench failed".to_owned());
    }
    if options.write {
        let path = root.join(DOCUMENT);
        let explain = |error| format!("{DOCUMENT}: {error}");
        let old = fs::read_to_string(&path).map_err(explain)?;
        fs::write(&path, matrix::replace("bench", &old, &text)?).map_err(explain)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Options, options};

    #[test]
    fn only_some_arguments_are_for_the_task() {
        let read = |list: &[&str]| {
            let list: Vec<String> = list.iter().map(ToString::to_string).collect();
            options(&list)
        };
        let expected = Options {
            cpu: Some(3),
            unicorn: true,
            rivals: false,
            write: true,
            rest: vec!["--rounds".to_owned(), "5".to_owned()],
        };
        let args = ["--rounds", "5", "--cpu", "3", "--unicorn", "--write-doc"];
        assert_eq!(read(&args), Ok(expected));
        assert_eq!(read(&[]), Ok(Options::default()));
        assert!(read(&["--cpu", "x"]).is_err());
        assert!(read(&["--rivals"]).is_ok_and(|options| options.rivals));
    }
}
