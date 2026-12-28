/*
 * @file unpack.rs
 * @brief The unpack command.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief The unpack command.

use std::io::{self, Write};

use tailjump::{
    AnalysisLimits, CandidateRecord, UnpackOptions, UnpackVerdict, Unpacking, escape_data,
    unpack_with,
};

use crate::args::{Format, UnpackArguments};
use crate::exit::Exit;
use crate::input;
use crate::observing::{Files, check_free, create, refuse, write_text as write_files};
use crate::output;
use crate::run::{describe, explain, more, translate, unknown_and_missing};

/// @brief The most candidates that the text shows. The report has the others.
const SHOWN: usize = 10;

/// @brief Unpacks a file inside the emulator.
///
/// @param options The arguments of the command.
///
/// @return The exit code.
pub fn run(options: &UnpackArguments) -> Exit {
    let emulation = &options.emulation;
    let observation = &emulation.observation;
    let paths = [
        &options.output,
        &options.report,
        &observation.trace,
        &observation.coverage,
    ];
    if let Err(exit) = check_free(paths.into_iter().flatten()) {
        return exit;
    }
    let (name, file) = match input::open(&emulation.file, emulation.max_size) {
        Ok(input) => input,
        Err(exit) => return exit,
    };
    let run = match translate(emulation) {
        Ok(run) => run,
        Err(exit) => return exit,
    };
    let unpack_options = UnpackOptions {
        run,
        limits: AnalysisLimits {
            lookahead: options.lookahead,
            ..AnalysisLimits::default()
        },
        entry: options.oep,
        ..UnpackOptions::default()
    };
    let mut files = match Files::open(observation) {
        Ok(files) => files,
        Err(exit) => return exit,
    };
    let watched = files.observation(options.output.as_deref());
    let result = match unpack_with(&file, &unpack_options, watched) {
        Ok(result) => result,
        Err(error) => {
            files.discard();
            return explain(&name, &error, emulation.format);
        }
    };
    if let Err(exit) = files.finish(result.trace_error.as_deref(), result.coverage.as_ref()) {
        return exit;
    }
    if let (Some(path), Some(rebuilt)) = (&options.output, &result.file)
        && let Err(error) = create(path, &rebuilt.contents)
    {
        return refuse(path, &error);
    }
    if let Some(path) = &options.report {
        let report = serde_json::to_vec_pretty(&result).map_err(io::Error::from);
        let written = report.and_then(|mut report| {
            report.push(b'\n');
            create(path, &report)
        });
        if let Err(error) = written {
            return refuse(path, &error);
        }
    }
    let written = match emulation.format {
        Format::Text => output::stream(|out| write_text(out, &name, &result, options)),
        Format::Json => output::print_json(&result),
    };
    let exit = exit_of(&result);
    if written.is_ok()
        && let Some(reason) = &result.no_file
    {
        let outcome = describe(&result.outcome);
        output::complain(&format!("{name}: {reason}. The run ended: {outcome}"));
    }
    output::finish(written, exit)
}

/// @brief Decides the exit code of an analysis.
///
/// @param result What was found.
///
/// @return The exit code. How the run ended is not in it, because a program can
/// need something that the emulator lacks after it was unpacked.
const fn exit_of(result: &Unpacking) -> Exit {
    match (&result.file, result.accepted) {
        (Some(_), _) => Exit::Described,
        // There is a start, and the program is too large for a file.
        (None, true) => Exit::Truncated,
        (None, false) => Exit::NotFound,
    }
}

/// @brief Writes the result as text.
///
/// @param out Destination.
///
/// @param name Name of the file, already escaped.
///
/// @param result The result.
///
/// @param options The arguments of the command.
///
/// @return Nothing.
///
/// @retval `Err(io::Error)` The destination failed.
fn write_text(
    out: &mut dyn Write,
    name: &str,
    result: &Unpacking,
    options: &UnpackArguments,
) -> io::Result<()> {
    writeln!(out, "file         {name}")?;
    let best = match result.verdict {
        UnpackVerdict::Confirmed { candidate, address } => {
            writeln!(
                out,
                "verdict      confirmed, the program starts at {address}"
            )?;
            candidate
        }
        UnpackVerdict::Chosen { candidate, address } => {
            writeln!(out, "verdict      chosen, the program starts at {address}")?;
            candidate
        }
        UnpackVerdict::Inconclusive {
            candidate,
            address,
            reason,
        } => {
            writeln!(
                out,
                "verdict      inconclusive, {address} is the best candidate"
            )?;
            writeln!(out, "             {reason}")?;
            candidate
        }
        UnpackVerdict::HandOff { address } => {
            writeln!(
                out,
                "verdict      handed off, the dynamic program starts at {address}"
            )?;
            // The program is none of them, so all of them are of the packer.
            u16::MAX
        }
        // The enum is open, and this version has no other verdict.
        _ => {
            writeln!(out, "verdict      it executed no code that it had written")?;
            0
        }
    };
    if let Some(kind) = &result.packer_type {
        writeln!(out, "packer type  {kind}")?;
    }
    writeln!(out, "outcome      {}", describe(&result.outcome))?;
    if let Some(instructions) = result.instructions {
        writeln!(out, "instructions {instructions}")?;
    }
    if let Some(hand_off) = &result.hand_off {
        match &hand_off.interpreter {
            Some(path) => writeln!(out, "\nlinker       {path}")?,
            None => writeln!(out, "\nlinker       for a program that was not recognized")?,
        }
        let source = match hand_off.source {
            "given" => "the file that was given",
            _ => "a stand-in that does nothing, because no file was given",
        };
        writeln!(out, "source       {source}")?;
        writeln!(
            out,
            "linker entry {}, loaded at {}",
            hand_off.linker_entry, hand_off.linker_base
        )?;
    }
    if let Some(file) = &result.file {
        let place = options.output.as_ref().map_or_else(
            || "not written, there is no --output".to_owned(),
            |path| escape_data(path.as_os_str().as_encoded_bytes()),
        );
        writeln!(out, "\nrebuilt      {place}")?;
        writeln!(out, "size         {}", file.size)?;
        writeln!(out, "entry        {}", file.entry)?;
        match &file.header_error {
            None => writeln!(out, "header       the original one")?,
            Some(reason) => writeln!(out, "header       a new one: {reason}")?,
        }
        writeln!(out, "warning      {}", file.warning)?;
    }
    write_candidates(out, result, best)?;
    if !result.layers.is_empty() {
        writeln!(out, "\nlayers")?;
    }
    for layer in &result.layers {
        writeln!(
            out,
            "  {}  {} bytes written, {} executed",
            layer.layer, layer.written, layer.executed
        )?;
    }
    unknown_and_missing(out, &result.unknown_system_calls, &result.missing_files)?;
    let observation = &options.emulation.observation;
    let coverage = result.coverage.as_ref();
    write_files(out, observation, result.trace.as_ref(), coverage)
}

/// @brief Writes the candidates up to the best one, and its evidence.
///
/// @param out Destination.
///
/// @param result The result.
///
/// @param best Number of the best one.
///
/// @return Nothing.
///
/// @retval `Err(io::Error)` The destination failed.
fn write_candidates(out: &mut dyn Write, result: &Unpacking, best: u16) -> io::Result<()> {
    if result.candidates.is_empty() {
        return Ok(());
    }
    writeln!(out, "\ncandidates")?;
    let until: Vec<&CandidateRecord> = result
        .candidates
        .iter()
        .filter(|candidate| candidate.id <= best)
        .collect();
    let skipped = until.len().saturating_sub(SHOWN);
    for candidate in until.iter().skip(skipped) {
        writeln!(
            out,
            "  {}  {}, layer {} from {}, after {} instructions, score {}",
            candidate.id,
            candidate.address,
            candidate.layer,
            candidate.from_layer,
            candidate.instructions,
            candidate.score
        )?;
        for evidence in &candidate.evidence {
            writeln!(
                out,
                "       {:+}  {}: {}",
                evidence.weight, evidence.name, evidence.meaning
            )?;
        }
    }
    let total = u64::try_from(result.candidates.len()).unwrap_or(u64::MAX);
    let total = total.saturating_add(result.dropped_candidates);
    more(out, total, until.len().saturating_sub(skipped))
}
