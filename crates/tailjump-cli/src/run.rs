/*
 * @file run.rs
 * @brief The run command.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The `run` command.

use std::ffi::OsString;
use std::io::{self, Write};
use std::time::Duration;

use tailjump::{
    MissingFiles, NoRun, Outcome, Run, RunLimit, RunOptions, SystemCallRecord, SystemCalls,
    UnknownSystemCalls, escape_data, run_with,
};

use crate::args::{EmulationOptions, Format};
use crate::exit::Exit;
use crate::input;
use crate::observing::{Files, ObservationOptions, check_free, write_text as write_files};
use crate::output;
use crate::sandbox::{Confined, Confinement};

/// @brief The most system calls that the text shows. The JSON has more.
const SHOWN: usize = 50;

/// @brief Runs a file inside the emulator.
///
/// @param options The arguments of the command.
///
/// @return The exit code.
pub fn run(options: &EmulationOptions) -> Exit {
    let observation = &options.observation;
    if let Err(exit) = check_free(
        [&observation.trace, &observation.coverage]
            .into_iter()
            .flatten(),
    ) {
        return exit;
    }
    let (name, file) = match input::open(&options.file, options.max_size) {
        Ok(input) => input,
        Err(exit) => return exit,
    };
    let run_options = match translate(options) {
        Ok(run_options) => run_options,
        Err(exit) => return exit,
    };
    let mut files = match Files::open(observation, options.sandbox) {
        Ok(files) => files,
        Err(exit) => return exit,
    };
    let confinement = match options.sandbox.enter(files.unnamed()) {
        Ok(confinement) => confinement,
        Err(exit) => {
            files.discard();
            return exit;
        }
    };
    let result = match run_with(&file, &run_options, files.observation(None)) {
        Ok(result) => result,
        Err(error) => {
            files.discard();
            return explain(&name, &error, options.format);
        }
    };
    if let Err(exit) = files.finish(result.trace_error.as_deref(), result.coverage.as_ref()) {
        return exit;
    }
    let written = match options.format {
        Format::Text => {
            output::stream(|out| write_text(out, &name, &result, confinement, observation))
        }
        Format::Json => output::print_json(&Confined {
            report: &result,
            confinement,
        }),
    };
    let exit = exit_of(&result.outcome);
    if written.is_ok() && exit != Exit::Described {
        output::complain(&format!("{name}: {}", describe(&result.outcome)));
    }
    output::finish(written, exit)
}

/// @brief Turns the arguments of the command into the options of the library,
/// and reads the files of `--file`.
///
/// The path of the file is not in them: the program could read it.
///
/// @param options The arguments of the command.
///
/// @return The options.
///
/// @retval `Err(Exit)` A file was not read. The error has been reported.
pub fn translate(options: &EmulationOptions) -> Result<RunOptions, Exit> {
    let bytes = |text: &OsString| text.as_encoded_bytes().to_vec();
    let mut run = RunOptions {
        program_name: options.argv0.as_ref().map(bytes),
        arguments: options.arguments.iter().map(bytes).collect(),
        max_instructions: options.max_instructions,
        timeout: Duration::from_secs(options.timeout),
        max_output: options.max_output,
        seed: options.seed,
        strict_syscalls: options.strict_syscalls,
        raw: options.raw.place(),
        files: input::open_given(&options.files, options.max_size)?,
        ..RunOptions::default()
    };
    if let Some(path) = &options.program_path {
        run.program_path = bytes(path);
    }
    if options.clear_env {
        run.environment.clear();
    }
    for variable in options.env.iter().map(bytes) {
        let name = |text: &[u8]| text.iter().take_while(|byte| **byte != b'=').count();
        let size = name(&variable);
        let same = |old: &Vec<u8>| old.get(..=size) == variable.get(..=size);
        match run.environment.iter_mut().find(|old| same(old)) {
            Some(old) => *old = variable,
            None => run.environment.push(variable),
        }
    }
    Ok(run)
}

/// @brief Decides the exit code of a run.
///
/// @param outcome How the program ended.
///
/// @return The exit code. That of the program is only in the report.
const fn exit_of(outcome: &Outcome) -> Exit {
    match outcome {
        // Another program would follow, and this one did all that it does.
        Outcome::Exited { .. } | Outcome::Executed { .. } => Exit::Described,
        Outcome::Killed { .. } => Exit::Killed,
        Outcome::Limit { .. } => Exit::Truncated,
        // The enum is open. The others are about what the emulator lacks.
        _ => Exit::Unsupported,
    }
}

/// @brief Reports a program that did not start.
///
/// @param name Name of the file, already escaped.
///
/// @param error Why.
///
/// @param format Format of the output.
///
/// @return The exit code.
pub fn explain(name: &str, error: &NoRun, format: Format) -> Exit {
    let (what, exit) = match error.kind() {
        "limit" => ("exceeds a limit", Exit::LimitExceeded),
        "arguments" => ("cannot receive its arguments", Exit::Usage),
        "raw_code" => ("cannot be placed in memory", Exit::Usage),
        "interpreter" => ("is not supported", Exit::Unsupported),
        "no_initialization" => ("cannot start as a library", Exit::Unsupported),
        "refused" => ("is not a program that Linux would execute", Exit::Refused),
        _ => ("would be killed by Linux while loading", Exit::Refused),
    };
    match format {
        Format::Text => {
            let number = match error {
                NoRun::Refused(rejected) => format!(" ({})", rejected.errno()),
                _ => String::new(),
            };
            output::complain(&format!("{name} {what}{number}: {error}"));
            exit
        }
        Format::Json => output::finish(output::print_json(error), exit),
    }
}

/// @brief Explains in one line how a program ended.
///
/// @param outcome How it ended.
///
/// @return The explanation.
pub fn describe(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Exited { code } => format!("exited with code {code}"),
        Outcome::Executed { path, .. } => {
            format!("asked to run another program, {path}, which the emulator does not run")
        }
        Outcome::Killed {
            signal,
            message,
            address,
            ..
        } => format!("killed by {signal} at {address}: {message}"),
        Outcome::UnsupportedInstruction {
            address,
            bytes,
            mnemonic,
        } => {
            format!("the emulator does not have the instruction {mnemonic} ({bytes}) at {address}")
        }
        Outcome::UnsupportedSystemCall(call) => format!(
            "the emulator does not have the system call {} at {}",
            called(call),
            call.address
        ),
        Outcome::Limit { limit } => match limit {
            RunLimit::Instructions => "it reached the limit set by --max-instructions",
            RunLimit::Time => "it reached the limit set by --timeout",
            RunLimit::Output => "it reached the limit set by --max-output",
            RunLimit::Mappings => "it divided its memory in too many pieces",
            RunLimit::Layers => "it wrote and executed too many layers of code",
            RunLimit::Candidates => "it has too many candidates for the entry point",
            RunLimit::Tracking => "it wrote more memory than the analysis can follow",
            // The enum is open. The other limit has no option.
            _ => "it used all the memory that the emulator gives",
        }
        .to_owned(),
        Outcome::Settled => "it did nothing new for as long as --lookahead says".to_owned(),
        Outcome::HandedOff => {
            "it was about to start the dynamic linker of the original program".to_owned()
        }
        // The enum is open, and this version has no other outcome.
        _ => "for an unknown reason".to_owned(),
    }
}

/// @brief Names a system call.
///
/// @param call The call.
///
/// @return Its name and its number.
fn called(call: &SystemCallRecord) -> String {
    format!(
        "{} ({})",
        call.name.unwrap_or("without a name"),
        call.number
    )
}

/// @brief Writes the result as text.
///
/// Each line that the program wrote goes after the name of its stream, so it
/// cannot pass for a line of the report.
///
/// @param out Destination.
///
/// @param name Name of the file, already escaped.
///
/// @param result The result.
///
/// @param confinement The confinement of this process.
///
/// @param observation The options for the other files.
///
/// @return Nothing.
///
/// @retval `Err(io::Error)` The destination failed.
fn write_text(
    out: &mut dyn Write,
    name: &str,
    result: &Run,
    confinement: Confinement,
    observation: &ObservationOptions,
) -> io::Result<()> {
    writeln!(out, "file         {name}")?;
    writeln!(out, "confinement  {}", confinement.describe())?;
    writeln!(out, "outcome      {}", describe(&result.outcome))?;
    if let Some(instructions) = result.instructions {
        writeln!(out, "instructions {instructions}")?;
    }
    if result.output.is_empty() {
        writeln!(out, "output       none")?;
    } else {
        writeln!(out, "\noutput")?;
    }
    for piece in &result.output {
        let bytes = piece.data.as_bytes();
        let bytes = bytes.strip_suffix(b"\n").unwrap_or(bytes);
        for line in bytes.split(|byte| *byte == b'\n') {
            writeln!(out, "  {}  {}", piece.stream, escape_data(line))?;
        }
    }
    write_calls(out, &result.system_calls)?;
    unknown_and_missing(out, &result.unknown_system_calls, &result.missing_files)?;
    let coverage = result.coverage.as_ref();
    write_files(out, observation, result.trace.as_ref(), coverage)
}

/// @brief Writes the system calls, one in each line.
///
/// @param out Destination.
///
/// @param calls The calls.
///
/// @return Nothing.
///
/// @retval `Err(io::Error)` The destination failed.
fn write_calls(out: &mut dyn Write, calls: &SystemCalls) -> io::Result<()> {
    if calls.total == 0 {
        return Ok(());
    }
    writeln!(out, "\nsystem calls: {}", calls.total)?;
    for call in calls.calls.iter().take(SHOWN) {
        writeln!(out, "  {}  {call}", call.address)?;
    }
    more(out, calls.total, calls.calls.len().min(SHOWN))
}

/// @brief Writes what the emulator lacked, if it did.
///
/// @param out Destination.
///
/// @param unknown The system calls.
///
/// @param missing The files.
///
/// @return Nothing.
///
/// @retval `Err(io::Error)` The destination failed.
pub fn unknown_and_missing(
    out: &mut dyn Write,
    unknown: &UnknownSystemCalls,
    missing: &MissingFiles,
) -> io::Result<()> {
    if unknown.total > 0 {
        writeln!(
            out,
            "\nsystem calls that the emulator does not have: {}",
            unknown.total
        )?;
        for call in &unknown.first {
            write!(out, "  {}  {}", call.address, called(call))?;
            for argument in &call.arguments {
                write!(out, " {argument}")?;
            }
            writeln!(out)?;
        }
        more(out, unknown.total, unknown.first.len())?;
    }
    if missing.total > 0 {
        writeln!(
            out,
            "\nfiles that do not exist for the program: {}",
            missing.total
        )?;
        for path in &missing.first {
            writeln!(out, "  {path}")?;
        }
        more(out, missing.total, missing.first.len())?;
    }
    Ok(())
}

/// @brief Says how many entries of a list are not shown.
///
/// @param out Destination.
///
/// @param total How many there were.
///
/// @param shown How many are shown.
///
/// @return Nothing.
///
/// @retval `Err(io::Error)` The destination failed.
pub fn more(out: &mut dyn Write, total: u64, shown: usize) -> io::Result<()> {
    let rest = total.saturating_sub(u64::try_from(shown).unwrap_or(u64::MAX));
    if rest > 0 {
        writeln!(out, "  and {rest} more")?;
    }
    Ok(())
}
