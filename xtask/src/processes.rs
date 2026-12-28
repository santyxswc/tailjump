/*
 * @file processes.rs
 * @brief Measures how much processor time whole processes need: those of
 *        tailjump and those of other emulators.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 1.0.0
 * @copyright Apache-2.0
 */

//! @brief Measures how much processor time whole processes need.
//!
//! QEMU and blink are programs and not libraries here, so what can be compared
//! is a process from its start to its end. The shell counts the time, because
//! the kernel tells it only to the parent of a process.

use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::kernel_diff::runner::WorkDir;
use crate::{bench, matrix};

/// @brief Where the other emulators are.
const RIVALS: &str = "samples/out/rivals";
/// @brief The program that does nothing but write a line, below the samples.
const NOTHING: &str = "samples/out/hello-asm";
/// @brief The programs, in the order of the table. The crate `bench` writes the
/// last four.
const PROGRAMS: [&str; 5] = ["nothing", "loop", "nrv2b", "lzma", "static-c"];
/// @brief How many times each one is measured.
const ROUNDS: usize = 7;
/// @brief How many processes are in each measurement.
const TIMES: u32 = 10;

/// @brief The emulators: the name, the program and its first arguments. A
/// program without a slash is ours.
const EMULATORS: [(&str, &str, &[&str]); 6] = [
    ("`tailjump run`", "tailjump", &["run"]),
    ("`tailjump unpack`", "tailjump", &["unpack"]),
    ("QEMU", "qemu-x86_64", &[]),
    (
        "QEMU, one instruction in each block",
        "qemu-x86_64",
        &["-one-insn-per-tb"],
    ),
    ("blink", "blink", &[]),
    ("blink without its compiler", "blink", &["-j"]),
];

/// @brief What the shell does: the same command several times, and at the end the
/// seconds as user and as system.
const SCRIPT: &str = r#"TIMEFORMAT='%U %S'; times=$1; shift
time for ((i = 0; i < times; i++)); do "$@" >/dev/null 2>&1; done"#;

/// @brief Reads what the shell writes.
///
/// @param text The seconds as user and as system.
///
/// @return The milliseconds of one process.
///
/// @retval `Err(_)` It is something else.
fn milliseconds(text: &str) -> Result<f64, String> {
    let seconds: Vec<f64> = text
        .split_whitespace()
        .filter_map(|word| word.parse().ok())
        .collect();
    let [user, system] = seconds[..] else {
        return Err(format!("not a time: {text}"));
    };
    Ok((user + system) * 1000.0 / f64::from(TIMES))
}

/// @brief Writes a time with as many digits as it is worth.
///
/// @param value Milliseconds.
///
/// @return The text.
fn text(value: f64) -> String {
    if value < 100.0 {
        format!("{value:.1}")
    } else {
        format!("{value:.0}")
    }
}

/// @brief Compiles what is ours as a release.
///
/// @param root The root of the workspace.
///
/// @return Nothing.
///
/// @retval `Err(_)` It cannot be compiled.
fn compile(root: &Path) -> Result<(), String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = Command::new(cargo)
        .current_dir(root)
        .args(["build", "--release", "--quiet", "--locked"])
        .args(["-p", "bench", "-p", "tailjump-cli"])
        .status()
        .map_err(|error| format!("cannot run cargo: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("tailjump and bench cannot be compiled".to_owned())
    }
}

/// @brief Runs a program once in an emulator and on this processor.
///
/// @param command The emulator with its arguments.
///
/// @param program The program.
///
/// @return Nothing.
///
/// @retval `Err(_)` It does not end or does not write as on this processor.
fn check(command: &[String], program: &Path) -> Result<(), String> {
    let explain = |error| format!("{}: {error}", command.join(" "));
    let expected = Command::new(program).output().map_err(explain)?;
    let (first, rest) = command.split_first().ok_or("an empty command")?;
    let found = Command::new(first)
        .args(rest)
        .arg(program)
        .env("BLINK_LOG_FILENAME", "/dev/null")
        .output()
        .map_err(explain)?;
    // Ours writes a report, with the code and the output of the program in it.
    let same = if rest == ["run"] {
        let report = String::from_utf8_lossy(&found.stdout);
        let output = String::from_utf8_lossy(&expected.stdout);
        let code = expected.status.code().ok_or("the program was killed")?;
        report.contains(&format!("exited with code {code}\n"))
            && output.lines().all(|line| report.contains(line))
    } else {
        found.status.code() == expected.status.code() && found.stdout == expected.stdout
    };
    if same {
        Ok(())
    } else {
        let name = program.display();
        Err(format!(
            "{}: {name} does something else: {:?}",
            command.join(" "),
            found.status
        ))
    }
}

/// @brief Measures one emulator with one program.
///
/// @param cpu The only processor that it can use.
///
/// @param command The emulator with its arguments.
///
/// @param program The program.
///
/// @return The milliseconds of a process.
///
/// @retval `Err(_)` The shell does not say it.
fn measure(cpu: Option<u32>, command: &[String], program: &Path) -> Result<f64, String> {
    let mut shell = match cpu {
        Some(cpu) => {
            let mut shell = Command::new("taskset");
            shell.arg("-c").arg(cpu.to_string()).arg("bash");
            shell
        }
        None => Command::new("bash"),
    };
    let output = shell
        .args(["-c", SCRIPT, "bash", &TIMES.to_string()])
        .args(command)
        .arg(program)
        .env("BLINK_LOG_FILENAME", "/dev/null")
        .env("LC_ALL", "C")
        .output()
        .map_err(|error| format!("bash: {error}"))?;
    milliseconds(&String::from_utf8_lossy(&output.stderr))
}

/// @brief Runs `cargo xtask bench --rivals`.
///
/// @param root The root of the workspace.
///
/// @param cpu The only processor that everything can use.
///
/// @param write Whether to put the table in the document.
///
/// @return Nothing. The table is printed.
///
/// @retval `Err(_)` Something is missing, or an emulator does something else than
/// this processor.
pub fn run(root: &Path, cpu: Option<u32>, write: bool) -> Result<(), String> {
    let rivals = root.join(RIVALS);
    if !rivals.join("blink").exists() {
        return Err(format!(
            "{RIVALS} is empty, see how to fill it in {}",
            bench::DOCUMENT
        ));
    }
    compile(root)?;
    let target = std::env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into());
    let release = root.join(target).join("release");
    let work = WorkDir::create()?;
    let nothing = fs::read(root.join(NOTHING)).map_err(|error| format!("{NOTHING}: {error}"))?;
    let saved = Command::new(release.join("bench"))
        .current_dir(root)
        .arg("--save")
        .arg(work.path())
        .status()
        .map_err(|error| format!("bench: {error}"))?;
    if !saved.success() {
        return Err("bench cannot write its programs".to_owned());
    }
    // They are executed on this processor too, to compare what they do.
    for name in PROGRAMS {
        let contents = if name == "nothing" {
            nothing.clone()
        } else {
            let path = work.path().join(name);
            let contents = fs::read(&path).map_err(|error| format!("{name}: {error}"))?;
            fs::remove_file(&path).map_err(|error| format!("{name}: {error}"))?;
            contents
        };
        work.write_executable(name, &contents)?;
    }

    let mut commands = Vec::new();
    for (name, program, args) in EMULATORS {
        let directory = if program == "tailjump" {
            &release
        } else {
            &rivals
        };
        let mut command = vec![directory.join(program).display().to_string()];
        command.extend(args.iter().map(ToString::to_string));
        // `unpack` reports what it found, and not what the program does.
        if args != ["unpack"] {
            for program in PROGRAMS {
                check(&command, &work.path().join(program))?;
            }
        }
        commands.push((name, command, vec![Vec::new(); PROGRAMS.len()]));
    }
    // All of them take turns, so that a slow minute is for everybody.
    for _ in 0..ROUNDS {
        for (index, program) in PROGRAMS.iter().enumerate() {
            for (_, command, times) in &mut commands {
                times[index].push(measure(cpu, command, &work.path().join(program))?);
            }
        }
    }
    let mut out = format!(
        "| Emulator | `{}` |\n| --- |{}\n",
        PROGRAMS.join("` | `"),
        " ---: |".repeat(PROGRAMS.len())
    );
    for (name, _, times) in &mut commands {
        let cells: Vec<String> = times
            .iter_mut()
            .map(|times| {
                times.sort_by(f64::total_cmp);
                text(times[ROUNDS / 2])
            })
            .collect();
        let _ = writeln!(out, "| {name} | {} |", cells.join(" | "));
    }
    println!("{out}");
    if write {
        let path = root.join(bench::DOCUMENT);
        let explain = |error| format!("{}: {error}", bench::DOCUMENT);
        let old = fs::read_to_string(&path).map_err(explain)?;
        fs::write(&path, matrix::replace("bench --rivals", &old, &out)?).map_err(explain)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_of_the_shell_is_read() {
        let one = milliseconds("0.120 0.030\n").expect("a time");
        assert!((one - 15.0).abs() < 1e-9, "{one}");
        assert!(milliseconds("bash: no").is_err());
        assert_eq!(text(4.56), "4.6");
        assert_eq!(text(235.6), "236");
    }
}
