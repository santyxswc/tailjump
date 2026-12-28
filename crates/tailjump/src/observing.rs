/*
 * @file observing.rs
 * @brief Watches a run to describe what it does: its calls, its trace and its
 *        coverage.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief Watches a run to describe what it does: its calls, its trace and its
//! coverage.
//!
//! The records of a trace are in `tailjump-trace`, which knows nothing about
//! Linux. This module turns the system calls of the simulated kernel into them.

use std::fmt;
use std::io;
use std::ops::{ControlFlow, Range};

use serde::Serialize;
use tailjump_core::cpu::Cpu;
use tailjump_core::machine::{After, Before, Events, Hooks, Transfer, Write};
use tailjump_core::mem::{AddressSpace, Backing, ObjectId, PageRange, Permissions};
use tailjump_linux::effects::{self, Effect};
use tailjump_linux::process::Call;
use tailjump_trace::{
    Argument, Coverage, Detail, End, Finished, Level, Limits, Look, Map, Record, Recorder, Sha256,
    Sink, Start, SystemCall, Writer, Written,
};

use crate::behaviour::{Behaviour, SystemCallReport, SystemCalls};
use crate::execution::{Emulation, Outcome, RunLimit, RunOptions};
use crate::finding::Hex;
use crate::text::escape_data;

/// @brief The number of `mmap`.
const MMAP: u32 = 9;

/// @brief `MAP_FIXED` and `MAP_FIXED_NOREPLACE`: the program chooses the address.
const FIXED: u64 = 0x10 | 0x10_0000;

/// @brief What to write down of a run, apart from its report. By default it is
/// nothing.
#[derive(Default)]
pub struct Observation<'a> {
    /// @brief Where the trace goes, if there is one.
    pub trace: Option<TraceOptions<'a>>,
    /// @brief Whether to collect the code that is executed.
    pub coverage: bool,
    /// @brief The name of the rebuilt program in the coverage of an analysis.
    /// The tools look for a module with the name of the file that is open, so it
    /// should be that one. `unpacked` by default.
    pub rebuilt_name: Option<Vec<u8>>,
}

impl fmt::Debug for Observation<'_> {
    /// @brief Writes what was asked for.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Observation")
            .field("trace", &self.trace.as_ref().map(|trace| trace.detail))
            .field("coverage", &self.coverage)
            .finish_non_exhaustive()
    }
}

/// @brief How to write a trace.
pub struct TraceOptions<'a> {
    /// @brief Where it goes, little by little. It is not flushed.
    pub output: &'a mut dyn io::Write,
    /// @brief How much it has.
    pub detail: Detail,
    /// @brief The most bytes. A trace that reaches them says so and ends, and
    /// the run goes on.
    pub max_bytes: u64,
}

/// @brief What was written of a trace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct TraceSummary {
    /// @brief Name and version of its format: `tailjump.trace/1`.
    pub schema: &'static str,
    /// @brief How much it has: `calls`, `blocks` or `instructions`.
    pub detail: &'static str,
    /// @brief Its records.
    pub records: u64,
    /// @brief Its bytes.
    pub bytes: u64,
    /// @brief The hash of what it says. Two runs of one file with the same
    /// options have the same one.
    pub sha256: String,
    /// @brief Whether it reached its limit before the end of the run.
    pub cut: bool,
}

/// @brief The code that was executed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct CoverageSummary {
    /// @brief The file in the format of drcov. It is not in the report.
    #[serde(skip)]
    pub contents: Vec<u8>,
    /// @brief Its blocks.
    pub blocks: usize,
    /// @brief Blocks that are not in the file, because there were too many or
    /// they were nowhere.
    pub dropped: u64,
    /// @brief Its modules. The first one is the program.
    pub modules: Vec<ModuleReport>,
}

/// @brief A module of the coverage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct ModuleReport {
    /// @brief Its name.
    pub name: String,
    /// @brief Its first address.
    pub start: Hex,
    /// @brief The address after the last one.
    pub end: Hex,
}

/// @brief What a [`Watch`] has at the end.
#[derive(Default)]
pub struct Watched {
    /// @brief The system calls.
    pub calls: SystemCalls,
    /// @brief The trace, or why it was not written.
    pub trace: Option<Result<TraceSummary, io::Error>>,
    /// @brief The code that was executed.
    pub coverage: Option<Coverage>,
}

/// @brief Gives the lines of a trace to a writer.
pub struct Lines<'a>(&'a mut dyn io::Write);

impl Sink for Lines<'_> {
    type Error = io::Error;

    /// @brief Writes the line.
    ///
    /// @param line The line.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(io::Error)` The writer failed.
    fn line(&mut self, line: &str) -> io::Result<()> {
        self.0.write_all(line.as_bytes())
    }
}

/// @brief Keeps what a system call does to the mappings.
#[derive(Debug, Clone, Default)]
pub struct Mappings(Vec<Effect>);

impl effects::Observer for Mappings {
    /// @brief Keeps the change, if it is one of the mappings.
    ///
    /// @param _call Not used.
    ///
    /// @param effect The change.
    fn observe(&mut self, _call: &Call, effect: &Effect) {
        if matches!(
            effect,
            Effect::Map { .. } | Effect::Unmap { .. } | Effect::Protect { .. }
        ) {
            self.0.push(*effect);
        }
    }
}

/// @brief Watches a run.
pub struct Watch<'a, L> {
    /// @brief The calls of the report.
    behaviour: Behaviour,
    /// @brief The trace and the coverage, if they are wanted.
    recorder: Option<Recorder<Lines<'a>, L>>,
    /// @brief The object with the file of the program.
    file: ObjectId,
    /// @brief The call that is being answered, its description, and whether the
    /// report keeps it.
    current: Option<(Call, Option<SystemCallReport>, bool)>,
    /// @brief How much the trace has.
    detail: Detail,
    /// @brief Whether the coverage was asked for.
    coverage: bool,
}

/// @brief Describes memory that is mapped.
///
/// @param range The addresses.
///
/// @param permissions The permissions.
///
/// @param backing What is there.
///
/// @param file The object with the file of the program.
///
/// @return The record.
fn mapped(range: PageRange, permissions: Permissions, backing: &Backing, file: ObjectId) -> Record {
    let object = backing.object();
    let source = match object {
        Some((object, _)) if object == file => "program",
        Some(_) => "file",
        None => "anonymous",
    };
    Record::Map(Map {
        start: range.start(),
        end: range.end(),
        permissions,
        source: source.to_owned(),
        offset: object.map(|(_, offset)| offset),
    })
}

/// @brief The addresses of a range.
///
/// @param range The range.
///
/// @return The first one and the one after the last.
const fn addresses(range: PageRange) -> Range<u64> {
    range.start()..range.end()
}

impl<'a, L: Level> Watch<'a, L> {
    /// @brief Gets ready to watch a program that has not started.
    ///
    /// @param file Contents of the file.
    ///
    /// @param program The program in memory.
    ///
    /// @param options What it can take.
    ///
    /// @param observation What to write down.
    ///
    /// @return The watch.
    pub fn new(
        file: &[u8],
        program: &Emulation,
        options: &RunOptions,
        observation: Observation<'a>,
    ) -> Self {
        let Observation {
            trace, coverage, ..
        } = observation;
        let detail = trace.as_ref().map_or(Detail::Calls, |trace| trace.detail);
        let object = program.image.file;
        let recorder = (trace.is_some() || coverage).then(|| {
            let entry = program.machine.cpu().rip();
            let writer = trace.map(|trace| {
                let start = start(file, entry, options, &trace);
                (
                    Writer::new(Lines(trace.output), trace.max_bytes, start),
                    detail,
                )
            });
            let parts = program.image.parts.iter().map(|part| part.mapping.range);
            let first = parts.clone().map(|range| range.start()).min();
            let last = parts.map(|range| range.end()).max();
            let image = first.unwrap_or(entry)..last.unwrap_or(entry);
            let mut code = Coverage::default();
            code.program(&options.program_path, image.clone(), entry);
            let mut recorder = Recorder::new(writer, code, entry);
            for mapping in program.machine.space().mappings() {
                let range = addresses(mapping.range);
                if !image.contains(&range.start) {
                    recorder.coverage_mut().map(range, false);
                }
                let record = mapped(mapping.range, mapping.permissions, &mapping.backing, object);
                recorder.record(&record);
            }
            recorder
        });
        Self {
            behaviour: Behaviour::default(),
            recorder,
            file: object,
            current: None,
            detail,
            coverage,
        }
    }

    /// @brief Looks at the machine, after a stop.
    ///
    /// @param cpu The registers.
    ///
    /// @param space The memory.
    pub fn look(&mut self, cpu: &Cpu, space: &AddressSpace) {
        if let Some(recorder) = &mut self.recorder {
            recorder.look(cpu, space);
        }
    }

    /// @brief Describes a system call before it is answered.
    ///
    /// @param cpu The registers.
    ///
    /// @param space The memory.
    pub fn before_call(&mut self, cpu: &Cpu, space: &AddressSpace) {
        let call = Call::of(cpu);
        let (index, keep) = self.behaviour.count(call.number);
        let mut tracing = false;
        if let Some(recorder) = &mut self.recorder {
            recorder.leave(cpu);
            tracing = recorder.is_tracing();
        }
        let report = (keep || tracing).then(|| SystemCallReport::new(index, &call, space));
        self.current = Some((call, report, keep));
    }

    /// @brief Finishes the description of a system call.
    ///
    /// @param cpu The registers.
    ///
    /// @param mappings What it did to the mappings.
    ///
    /// @param ended Whether the program does not continue.
    pub fn after_call(&mut self, cpu: &Cpu, mappings: &Mappings, ended: bool) {
        let Some((call, mut report, keep)) = self.current.take() else {
            return;
        };
        if let Some(report) = &mut report
            && !ended
        {
            report.answer(cpu.gpr(tailjump_core::inst::Gpr::Rax));
        }
        if let Some(recorder) = &mut self.recorder {
            if let Some(report) = &report {
                recorder.record(&Record::SystemCall(report.into()));
            }
            let [_, _, _, flags, ..] = call.arguments;
            let chosen = call.number != MMAP || flags & FIXED != 0;
            for effect in &mappings.0 {
                change(recorder, effect, chosen, self.file);
            }
            recorder.resume(cpu);
        }
        if let Some(report) = report.filter(|_| keep) {
            self.behaviour.keep(report);
        }
    }

    /// @brief Ends the run.
    ///
    /// @param cpu The registers.
    ///
    /// @param outcome How it ended.
    ///
    /// @param instructions Instructions executed, or `None` if the time ended
    /// the run.
    ///
    /// @return What was seen.
    pub fn finish(self, cpu: &Cpu, outcome: &Outcome, instructions: Option<u64>) -> Watched {
        let calls = self.behaviour.finish();
        let Some(mut recorder) = self.recorder else {
            return Watched {
                calls,
                ..Watched::default()
            };
        };
        let (name, code, limit) = ending(outcome);
        // The last instruction goes before the exception.
        let exception = match outcome {
            Outcome::Killed {
                exception,
                message,
                address,
                ..
            } => Some(Record::Exception {
                address: address.0,
                name: (*exception).to_owned(),
                message: message.clone(),
            }),
            _ => None,
        };
        if let Some(exception) = exception {
            recorder.stop(cpu);
            recorder.record(&exception);
        }
        let Finished { trace, coverage } = recorder.finish(
            cpu,
            End {
                outcome: name.to_owned(),
                code,
                limit: limit.map(ToOwned::to_owned),
                instructions,
            },
        );
        let detail = self.detail.name();
        Watched {
            calls,
            trace: trace.map(|written| written.map(|(written, _)| summary(&written, detail))),
            coverage: self.coverage.then_some(coverage),
        }
    }
}

/// @brief Tells a recorder that the mappings changed.
///
/// @param\[in,out\] recorder The recorder.
///
/// @param effect The change.
///
/// @param chosen Whether the program chose the address.
///
/// @param file The object with the file of the program.
fn change<L: Level>(
    recorder: &mut Recorder<Lines<'_>, L>,
    effect: &Effect,
    chosen: bool,
    file: ObjectId,
) {
    let record = match *effect {
        Effect::Map {
            range,
            permissions,
            backing,
        } => {
            recorder.coverage_mut().map(addresses(range), chosen);
            mapped(range, permissions, &backing, file)
        }
        Effect::Unmap { range } => {
            recorder.coverage_mut().unmap(addresses(range));
            Record::Unmap {
                start: range.start(),
                end: range.end(),
            }
        }
        Effect::Protect { range, permissions } => Record::Protect {
            start: range.start(),
            end: range.end(),
            permissions,
        },
        // The others are not about the mappings.
        _ => return,
    };
    recorder.record(&record);
}

/// @brief Makes the first record of a trace.
///
/// @param file Contents of the file.
///
/// @param entry Address of the first instruction.
///
/// @param options What the program can take.
///
/// @param trace How the trace is written.
///
/// @return The record.
fn start(file: &[u8], entry: u64, options: &RunOptions, trace: &TraceOptions<'_>) -> Start {
    let wide = |size: usize| u64::try_from(size).unwrap_or(u64::MAX);
    Start {
        detail: trace.detail,
        format: options.format().to_owned(),
        os: "linux".to_owned(),
        arch: "x86-64".to_owned(),
        sha256: Sha256::of(file),
        size: wide(file.len()),
        program: escape_data(&options.program_path),
        entry,
        seed: Some(options.seed),
        limits: Limits {
            instructions: options.max_instructions,
            memory: wide(options.max_memory),
            output: wide(options.max_output),
            trace: trace.max_bytes,
        },
    }
}

/// @brief Describes a trace that was written.
///
/// @param written What the writer says.
///
/// @param detail How much it has.
///
/// @return The description.
fn summary(written: &Written, detail: &'static str) -> TraceSummary {
    TraceSummary {
        schema: tailjump_trace::SCHEMA,
        detail,
        records: written.records,
        bytes: written.bytes,
        sha256: written.hash.to_string(),
        cut: written.cut,
    }
}

impl From<Coverage> for CoverageSummary {
    /// @brief Describes the code that was executed, and makes its file.
    ///
    /// @param coverage The code.
    ///
    /// @return The description.
    fn from(coverage: Coverage) -> Self {
        let modules = coverage.modules().iter().map(|module| ModuleReport {
            name: module.name.clone(),
            start: Hex(module.start),
            end: Hex(module.end),
        });
        Self {
            modules: modules.collect(),
            blocks: coverage.blocks().count(),
            dropped: coverage.dropped(),
            contents: coverage.to_drcov(),
        }
    }
}

impl From<&SystemCallReport> for SystemCall {
    /// @brief Turns the description of a call into a record of a trace.
    ///
    /// @param call The description.
    ///
    /// @return The record.
    fn from(call: &SystemCallReport) -> Self {
        let argument = |argument: &crate::behaviour::ArgumentReport| Argument {
            name: argument.name.to_owned(),
            value: argument.value.0,
            text: argument.text.clone(),
        };
        Self {
            address: call.address.0,
            number: call.number,
            name: call.name.map(ToOwned::to_owned),
            arguments: call.arguments.iter().map(argument).collect(),
            result: call.result.map(|result| result.0),
            error: call.error.map(ToOwned::to_owned),
        }
    }
}

/// @brief Names an outcome as the report does.
///
/// @param outcome The outcome.
///
/// @return The name, the exit code of the program and the name of the limit.
const fn ending(outcome: &Outcome) -> (&'static str, Option<u8>, Option<&'static str>) {
    match outcome {
        Outcome::Exited { code } => ("exited", Some(*code), None),
        Outcome::Executed { .. } => ("executed", None, None),
        Outcome::Killed { .. } => ("killed", None, None),
        Outcome::UnsupportedInstruction { .. } => ("unsupported_instruction", None, None),
        Outcome::UnsupportedSystemCall(_) => ("unsupported_system_call", None, None),
        Outcome::Settled => ("settled", None, None),
        Outcome::HandedOff => ("handed_off", None, None),
        Outcome::Limit { limit } => {
            let limit = match limit {
                RunLimit::Instructions => "instructions",
                RunLimit::Time => "time",
                RunLimit::Output => "output",
                RunLimit::Memory => "memory",
                RunLimit::Mappings => "mappings",
                RunLimit::Tracking => "tracking",
                RunLimit::Layers => "layers",
                RunLimit::Candidates => "candidates",
            };
            ("limit", None, Some(limit))
        }
    }
}

impl<L: Level> Hooks for Watch<'_, L> {
    type Stop = Look;
    const EVENTS: Events = L::EVENTS;

    /// @brief Gives the event to the recorder.
    ///
    /// @param event Which one.
    ///
    /// @return Whether to continue.
    #[inline]
    fn before(&mut self, event: &Before) -> ControlFlow<Look> {
        match &mut self.recorder {
            Some(recorder) => recorder.before(event),
            None => ControlFlow::Continue(()),
        }
    }

    /// @brief Gives the event to the recorder.
    ///
    /// @param event Where.
    ///
    /// @return Whether to continue.
    #[inline]
    fn write(&mut self, event: &Write) -> ControlFlow<Look> {
        match &mut self.recorder {
            Some(recorder) => recorder.write(event),
            None => ControlFlow::Continue(()),
        }
    }

    /// @brief Gives the event to the recorder.
    ///
    /// @param event From where to where.
    ///
    /// @return Whether to continue.
    #[inline]
    fn transfer(&mut self, event: &Transfer) -> ControlFlow<Look> {
        match &mut self.recorder {
            Some(recorder) => recorder.transfer(event),
            None => ControlFlow::Continue(()),
        }
    }

    /// @brief Gives the event to the recorder.
    ///
    /// @param event Which one.
    ///
    /// @return Whether to continue.
    #[inline]
    fn after(&mut self, event: &After) -> ControlFlow<Look> {
        match &mut self.recorder {
            Some(recorder) => recorder.after(event),
            None => ControlFlow::Continue(()),
        }
    }
}
