/*
 * @file doctor.rs
 * @brief The doctor command.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 0.7.0
 * @copyright Apache-2.0
 */

//! @brief The `doctor` command.
//!
//! It says what the kernel of this machine gives to the other commands. It does
//! not guess: it confines itself as they do, and says what happened.

use std::io::{self, Write};

use serde::Serialize;
use tailjump_sandbox::{Landlock, kernel_release, no_new_privs, restrict_calls, restrict_files};

use crate::args::DoctorOptions;
use crate::exit::Exit;
use crate::output;

/// @brief What was found.
#[derive(Debug, Serialize)]
struct Diagnosis {
    /// @brief Name and version of the format.
    schema: &'static str,
    /// @brief The release of the kernel, or nothing outside of Linux.
    kernel: Option<String>,
    /// @brief Landlock.
    landlock: LandlockReport,
    /// @brief Seccomp.
    seccomp: Part,
    /// @brief The flag that both need.
    no_new_privs: Part,
    /// @brief What each command does here.
    commands: Vec<CommandReport>,
}

/// @brief One of the parts of the confinement.
#[derive(Debug, Serialize)]
struct Part {
    /// @brief Whether it works.
    active: bool,
    /// @brief Why not.
    reason: Option<String>,
}

/// @brief What Landlock does.
#[derive(Debug, Serialize)]
struct LandlockReport {
    /// @brief Whether it works.
    active: bool,
    /// @brief Why not.
    reason: Option<String>,
    /// @brief The version of its interface in the kernel.
    abi: Option<u32>,
    /// @brief The newest version that is used.
    applied_abi: Option<u32>,
    /// @brief What it controls.
    covers: Vec<&'static str>,
}

/// @brief What a command does in this machine.
#[derive(Debug, Serialize)]
struct CommandReport {
    /// @brief Its name.
    name: &'static str,
    /// @brief `confined`, `refused` or `not_needed`.
    confinement: &'static str,
}

/// @brief The commands that look at a hostile file.
const HOSTILE: [&str; 4] = ["info", "disasm", "run", "unpack"];

/// @brief Those that do not.
const HARMLESS: [&str; 2] = ["support", "doctor"];

/// @brief Says what this machine has.
///
/// @param options The arguments of the command.
///
/// @return The exit code, which does not depend on what was found.
pub fn run(options: &DoctorOptions) -> Exit {
    let diagnosis = diagnose();
    let written = if options.json {
        output::print_json(&diagnosis)
    } else {
        output::stream(|out| write_text(out, &diagnosis))
    };
    output::finish(written, Exit::Described)
}

/// @brief Confines this process and says how it went.
///
/// @return What was found.
fn diagnose() -> Diagnosis {
    let kernel = kernel_release();
    let files = restrict_files([]);
    let privileges = no_new_privs();
    let calls = restrict_calls(false);
    let confined = files.is_ok() && calls.is_ok();
    let hostile = if confined { "confined" } else { "refused" };
    let commands = HOSTILE.map(|name| (name, hostile));
    let harmless = HARMLESS.map(|name| (name, "not_needed"));
    Diagnosis {
        schema: "tailjump.doctor/1",
        kernel,
        landlock: LandlockReport {
            active: files.is_ok(),
            reason: files.as_ref().err().map(ToString::to_string),
            abi: files.as_ref().ok().map(|landlock| landlock.abi),
            applied_abi: files.as_ref().ok().map(|landlock| landlock.applied),
            covers: files.as_ref().map_or(Vec::new(), Landlock::covers),
        },
        no_new_privs: Part {
            active: privileges,
            reason: (!privileges).then(|| "this system does not have it, or refused it".to_owned()),
        },
        seccomp: Part {
            active: calls.is_ok(),
            reason: calls.err().map(|error| error.to_string()),
        },
        commands: commands
            .into_iter()
            .chain(harmless)
            .map(|(name, confinement)| CommandReport { name, confinement })
            .collect(),
    }
}

/// @brief Writes what was found as text.
///
/// @param out Destination.
///
/// @param diagnosis What was found.
///
/// @return Nothing.
///
/// @retval `Err(io::Error)` The destination failed.
fn write_text(out: &mut dyn Write, diagnosis: &Diagnosis) -> io::Result<()> {
    let state = |active: bool, reason: &Option<String>| match reason {
        Some(reason) if !active => format!("NOT ACTIVE. {reason}"),
        _ => "active".to_owned(),
    };
    let kernel = diagnosis.kernel.as_deref().unwrap_or("not Linux");
    writeln!(out, "kernel        {kernel}")?;
    let landlock = &diagnosis.landlock;
    write!(out, "landlock      ")?;
    match (landlock.abi, landlock.applied_abi) {
        (Some(abi), Some(applied)) if abi != applied => {
            writeln!(out, "active, ABI {abi}, with the rules of ABI {applied}")?;
        }
        (Some(abi), _) => writeln!(out, "active, ABI {abi}")?,
        (None, _) => writeln!(out, "{}", state(landlock.active, &landlock.reason))?,
    }
    if !landlock.covers.is_empty() {
        writeln!(out, "  controls    {}", landlock.covers.join(", "))?;
    }
    let part = |part: &Part| state(part.active, &part.reason);
    writeln!(out, "seccomp       {}", part(&diagnosis.seccomp))?;
    writeln!(out, "no_new_privs  {}", part(&diagnosis.no_new_privs))?;
    writeln!(out, "\ncommands")?;
    for command in &diagnosis.commands {
        let what = match command.confinement {
            "confined" => "confined before it looks at the file",
            "refused" => "refuses to look at a file, unless --no-sandbox is given",
            _ => "looks at no file",
        };
        writeln!(out, "  {:<10}  {what}", command.name)?;
    }
    Ok(())
}
