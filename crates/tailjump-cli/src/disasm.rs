/*
 * @file disasm.rs
 * @brief The disasm command.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief The `disasm` command.

use std::io::{self, Write};

use tailjump::{Line, NoListing, Program, RawCode, SkipReason, Stop, Summary, SweepOptions};

use crate::args::{DisasmOptions, Format};
use crate::exit::Exit;
use crate::input;
use crate::output;

/// @brief Disassembles a file.
///
/// @param options The arguments of the command.
///
/// @return The exit code.
pub fn run(options: &DisasmOptions) -> Exit {
    if let (Some(start), Some(stop)) = (options.start_address, options.stop_address)
        && start >= stop
    {
        output::complain("--stop-address must be above --start-address (see tailjump --help)");
        return Exit::Usage;
    }
    let (name, file) = match input::open(&options.file, options.max_size) {
        Ok(input) => input,
        Err(exit) => return exit,
    };
    if let Err(exit) = options.sandbox.enter([]) {
        return exit;
    }
    let base = options.base.unwrap_or(RawCode::default().base);
    let loaded = if options.raw {
        Program::load_raw(&file, base)
    } else {
        Program::load(&file)
    };
    let program = match loaded {
        Ok(program) => program,
        Err(error) => return explain(&name, &error, options.format),
    };
    // The memory has its own copy.
    drop(file);

    let mut start = options.start_address;
    if options.entry {
        match program.executable_entry() {
            Ok(entry) => start = Some(entry),
            Err(error) => return explain(&name, &error, options.format),
        }
    }
    let sweep = SweepOptions {
        start,
        stop: options.stop_address,
        max_instructions: options.max_instructions,
    };
    let mut stopped_by = None;
    let written = output::stream(|out| {
        stopped_by = match options.format {
            Format::Text => write_text(out, &name, &program, &sweep)?,
            Format::Json => write_json(out, &program, &sweep)?,
        };
        Ok(())
    });
    let exit = match (&written, stopped_by) {
        (Ok(()), Some(stop)) => {
            output::complain(&format!(
                "the listing of {name} is not complete: {}",
                reason(stop)
            ));
            Exit::Truncated
        }
        _ => Exit::Described,
    };
    output::finish(written, exit)
}

/// @brief Reports a file that was not loaded.
///
/// @param name Name of the file, already escaped.
///
/// @param error Why.
///
/// @param format Format of the output.
///
/// @return The exit code.
fn explain(name: &str, error: &NoListing, format: Format) -> Exit {
    let (what, exit) = match error {
        NoListing::Failed(error) if !error.is_kill() => {
            ("exceeds a limit".to_owned(), Exit::LimitExceeded)
        }
        NoListing::Refused(rejected) => (
            format!(
                "is not a program that Linux would execute ({})",
                rejected.errno()
            ),
            Exit::Refused,
        ),
        NoListing::Failed(_) => (
            "would be killed by Linux while loading".to_owned(),
            Exit::Refused,
        ),
        NoListing::RawCode { .. } => ("cannot be placed in memory".to_owned(), Exit::Usage),
        // The enum is open. The other reason is the entry point.
        _ => ("cannot be started".to_owned(), Exit::Refused),
    };
    match format {
        Format::Text => {
            output::complain(&format!("{name} {what}: {error}"));
            exit
        }
        Format::Json => {
            let written = output::stream(|out| record(out, error));
            output::finish(written, exit)
        }
    }
}

/// @brief Explains a limit.
///
/// @param stop The limit.
///
/// @return The explanation.
const fn reason(stop: Stop) -> &'static str {
    match stop {
        Stop::MaxInstructions => "it reached the limit set by --max-instructions",
        // The enum is open. The other limit is about zeros.
        _ => "the file maps too many pages of zeros",
    }
}

/// @brief Writes one JSON object in a line.
///
/// @param out Destination.
///
/// @param value The object.
///
/// @return Nothing.
///
/// @retval `Err(io::Error)` The destination failed.
fn record(out: &mut dyn Write, value: &impl serde::Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *out, value)?;
    out.write_all(b"\n")
}

/// @brief Writes the listing as JSON, one object in each line.
///
/// @param out Destination.
///
/// @param program The program.
///
/// @param options What to disassemble.
///
/// @return The limit that ended the listing, if any.
///
/// @retval `Err(io::Error)` The destination failed.
fn write_json(
    out: &mut dyn Write,
    program: &Program,
    options: &SweepOptions,
) -> io::Result<Option<Stop>> {
    record(out, &program.summary())?;
    let mut sweep = program.sweep(options);
    for line in &mut sweep {
        record(out, &line)?;
    }
    record(out, sweep.summary())?;
    Ok(sweep.summary().stopped_by)
}

/// @brief Writes the listing as text.
///
/// @param out Destination.
///
/// @param name Name of the file, already escaped.
///
/// @param program The program.
///
/// @param options What to disassemble.
///
/// @return The limit that ended the listing, if any.
///
/// @retval `Err(io::Error)` The destination failed.
fn write_text(
    out: &mut dyn Write,
    name: &str,
    program: &Program,
    options: &SweepOptions,
) -> io::Result<Option<Stop>> {
    let image = program.summary();
    writeln!(out, "file         {name}")?;
    writeln!(out, "entry        {}", image.entry)?;
    writeln!(
        out,
        "load bias    {} (added to the addresses of the file)",
        image.load_bias
    )?;
    let mut sweep = program.sweep(options);
    for line in &mut sweep {
        write_line(out, &line)?;
    }
    write_summary(out, sweep.summary())?;
    Ok(sweep.summary().stopped_by)
}

/// @brief Writes one line of the listing.
///
/// @param out Destination.
///
/// @param line The line.
///
/// @return Nothing.
///
/// @retval `Err(io::Error)` The destination failed.
fn write_line(out: &mut dyn Write, line: &Line) -> io::Result<()> {
    match line {
        Line::Mapping {
            start,
            end,
            permissions,
            file_offset,
            file_size,
        } => {
            write!(out, "\nmemory {start}-{end} {permissions}")?;
            match file_offset {
                Some(offset) => {
                    writeln!(out, ", {file_size} bytes from offset {offset} of the file")
                }
                None => writeln!(out, ", not from the file"),
            }
        }
        Line::Instruction {
            address,
            bytes,
            text,
            supported,
        } => {
            let mark = if *supported { ' ' } else { '!' };
            writeln!(out, "  {address}  {bytes:<30} {mark} {text}")
        }
        Line::Data { address, bytes } => {
            writeln!(out, "  {address}  {bytes:<30}   .byte 0x{bytes}")
        }
        Line::Skipped {
            address,
            size,
            reason,
        } => {
            let what = match reason {
                SkipReason::Zeros => "bytes of zeros skipped",
                // The enum is open. The other reason is the end of the file.
                _ => "bytes skipped: the file ends before them",
            };
            writeln!(out, "  {address}  ... {size} {what}")
        }
        // The enum is open, and this version has no other line.
        _ => Ok(()),
    }
}

/// @brief Writes the totals after the listing.
///
/// @param out Destination.
///
/// @param summary The totals.
///
/// @return Nothing.
///
/// @retval `Err(io::Error)` The destination failed.
fn write_summary(out: &mut dyn Write, summary: &Summary) -> io::Result<()> {
    writeln!(out, "\nsummary")?;
    writeln!(out, "  instructions  {}", summary.instructions)?;
    writeln!(
        out,
        "  unsupported   {} (marked with !, the emulator does not execute them)",
        summary.unsupported
    )?;
    writeln!(out, "  undecodable   {} bytes", summary.undecodable)?;
    writeln!(out, "  skipped       {} bytes", summary.skipped)?;
    if let Some(stop) = summary.stopped_by {
        writeln!(out, "  NOT COMPLETE  {}", reason(stop))?;
    }
    if !summary.unsupported_mnemonics.is_empty() {
        writeln!(out, "\nunsupported instructions")?;
        let mut names: Vec<_> = summary.unsupported_mnemonics.iter().collect();
        names.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        for (name, count) in names {
            writeln!(out, "  {count:>8}  {name}")?;
        }
    }
    Ok(())
}
