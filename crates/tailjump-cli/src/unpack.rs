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
use std::path::Path;

use tailjump::{
    AnalysisLimits, CandidateRecord, HandOffRecord, StartAs, UnpackOptions, UnpackVerdict,
    Unpacking, escape_data, unpack_as,
};

use crate::args::{Format, Kind, UnpackArguments};
use crate::exit::Exit;
use crate::input;
use crate::observing::{Files, Reserved, check_free, write_text as write_files};
use crate::output;
use crate::run::{describe, explain, more, translate, unknown_and_missing};
use crate::sandbox::{Confined, Confinement, Sandbox};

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
    let start_as = match options.start_as {
        None => StartAs::File,
        Some(Kind::Program) => StartAs::Program,
        Some(Kind::Library) => StartAs::Library,
    };
    let sandbox = emulation.sandbox;
    let (output, report, mut files) = match (
        reserve(options.output.as_deref(), sandbox),
        reserve(options.report.as_deref(), sandbox),
        Files::open(observation, sandbox),
    ) {
        (Ok(output), Ok(report), Ok(files)) => (output, report, files),
        (Err(exit), ..) | (_, Err(exit), _) | (.., Err(exit)) => return exit,
    };
    let places = [&output, &report].into_iter().flatten();
    let unnamed = places.filter_map(Reserved::unnamed);
    let confinement = match sandbox.enter(unnamed.chain(files.unnamed())) {
        Ok(confinement) => confinement,
        Err(exit) => {
            files.discard();
            return exit;
        }
    };
    let watched = files.observation(options.output.as_deref());
    let result = match unpack_as(&file, start_as, &unpack_options, watched) {
        Ok(result) => result,
        Err(error) => {
            files.discard();
            return explain(&name, &error, emulation.format);
        }
    };
    if let Err(exit) = files.finish(result.trace_error.as_deref(), result.coverage.as_ref()) {
        return exit;
    }
    if let (Some(place), Some(rebuilt)) = (output, &result.file)
        && let Err(exit) = place.write(&rebuilt.contents)
    {
        return exit;
    }
    let confined = Confined {
        report: &result,
        confinement,
    };
    if let Some(place) = report {
        let mut json = match serde_json::to_vec_pretty(&confined) {
            Ok(json) => json,
            Err(error) => return output::finish(Err(error.into()), Exit::Failure),
        };
        json.push(b'\n');
        if let Err(exit) = place.write(&json) {
            return exit;
        }
    }
    let written = match emulation.format {
        Format::Text => output::stream(|out| write_text(out, &name, &result, confinement, options)),
        Format::Json => output::print_json(&confined),
    };
    let exit = exit_of(&result);
    if written.is_ok()
        && let Some(reason) = &result.no_file
    {
        let outcome = ending(&result);
        output::complain(&format!("{name}: {reason}. The run ended: {outcome}"));
    }
    output::finish(written, exit)
}

/// @brief Reserves the place of a file, if there is one.
///
/// @param path Where the file goes.
///
/// @param sandbox Whether the process will be confined.
///
/// @return The place.
///
/// @retval `Err(Exit)` The file cannot be made there. The reason is already
/// written.
fn reserve(path: Option<&Path>, sandbox: Sandbox) -> Result<Option<Reserved<'_>>, Exit> {
    path.map(|path| Reserved::new(path, sandbox)).transpose()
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
        // There is a start and no file: the program is too large for one, or
        // the headers of a library were not found.
        (None, true) => Exit::Truncated,
        (None, false) => Exit::NotFound,
    }
}

/// @brief Explains how the run of an analysis ended.
///
/// @param result The result.
///
/// @return A sentence.
fn ending(result: &Unpacking) -> String {
    match &result.library {
        Some(library) if library.returned => {
            "the initialization of the library returned to the dynamic linker".to_owned()
        }
        _ => describe(&result.outcome),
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
/// @param confinement The confinement of this process.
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
    confinement: Confinement,
    options: &UnpackArguments,
) -> io::Result<()> {
    writeln!(out, "file         {name}")?;
    writeln!(out, "confinement  {}", confinement.describe())?;
    if let Some(library) = &result.library {
        let (base, init) = (library.base, library.init);
        writeln!(
            out,
            "library      loaded at {base}, its DT_INIT was called at {init}"
        )?;
    }
    let what = if result.library.is_some() {
        "library"
    } else {
        "program"
    };
    let best = match result.verdict {
        UnpackVerdict::Confirmed { candidate, address } => {
            writeln!(
                out,
                "verdict      confirmed, the {what} starts at {address}"
            )?;
            candidate
        }
        UnpackVerdict::Chosen { candidate, address } => {
            writeln!(out, "verdict      chosen, the {what} starts at {address}")?;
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
    writeln!(out, "outcome      {}", ending(result))?;
    if let Some(instructions) = result.instructions {
        writeln!(out, "instructions {instructions}")?;
    }
    if let Some(hand_off) = &result.hand_off {
        write_hand_off(out, hand_off)?;
    }
    if let Some(file) = &result.file {
        let place = options.output.as_ref().map_or_else(
            || "not written, there is no --output".to_owned(),
            |path| escape_data(path.as_os_str().as_encoded_bytes()),
        );
        writeln!(out, "\nrebuilt      {place}")?;
        writeln!(out, "size         {}", file.size)?;
        writeln!(out, "entry        {}", file.entry)?;
        if let Some(init) = file.init {
            writeln!(out, "init         {init}")?;
        }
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

/// @brief Writes the moment in which a dynamic linker was about to start.
///
/// @param out Destination.
///
/// @param hand_off The moment.
///
/// @return Nothing.
///
/// @retval `Err(io::Error)` The destination failed.
fn write_hand_off(out: &mut dyn Write, hand_off: &HandOffRecord) -> io::Result<()> {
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
    )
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
