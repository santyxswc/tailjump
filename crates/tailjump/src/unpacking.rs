/*
 * @file unpacking.rs
 * @brief Unpacks a program inside the emulator.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Unpacks a program inside the emulator.
//!
//! The engine is in `tailjump-unpack`, and what it knows of Linux and ELF in
//! `tailjump-unpack-elf`. This module puts them on top of the simulated kernel,
//! and turns the result into a report.

use std::collections::BTreeSet;
use std::ops::ControlFlow;
use std::time::Instant;

use serde::Serialize;
use tailjump_core::cpu::Cpu;
use tailjump_core::exec::Exception;
use tailjump_core::inst::Gpr;
use tailjump_core::machine::{Budget, Machine, Transfer, TransferKind};
use tailjump_core::mem::{AddressSpace, Backing, ObjectId};
use tailjump_decode_iced::IcedDecoder;
use tailjump_elf::{Dynamic, SegmentKind};
use tailjump_linux::effects::{Effect, Observer};
use tailjump_linux::process::{Call, Process};
use tailjump_linux::syscalls::{End, dispatch_with};
use tailjump_trace::{Branches, Coverage, Detail, Everything, Level, Look, Quiet};
use tailjump_unpack::evidence::{Evidence, Group};
use tailjump_unpack::session::AtEntry;
use tailjump_unpack::{
    AnalysisLimit, AnalysisLimits, Candidate, Config, Effects, Ending, LayerSummary, Pause, Report,
    Session, Standing, System, Transition, Verdict, Watcher,
};
use tailjump_unpack_elf::{
    DynamicStart, LoadedLibrary, RebuildLibrary, ReuseHeader, SynthesizeHeader, library_strategies,
    strategies,
};

use crate::execution::{
    Emulation, MissingFiles, NoRun, Outcome, RunLimit, RunOptions, SLICE, UnknownSystemCalls,
    ended, killed, split, unsupported,
};
use crate::finding::Hex;
use crate::linker::{self, Linker};
use crate::observing::{CoverageSummary, Mappings, Observation, TraceSummary, Watch, Watched};
use crate::text::FileText;

/// @brief How to unpack a program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnpackOptions {
    /// @brief What the program can take and what it receives, as in
    /// [`run()`](crate::run()). The snapshots of the analysis are counted in
    /// [`RunOptions::max_memory`].
    pub run: RunOptions,
    /// @brief What the analysis can take, apart from that.
    pub limits: AnalysisLimits,
    /// @brief Where the program starts, if the analyst knows better. Execution
    /// has to arrive there, at code that was generated and is new.
    pub entry: Option<u64>,
    /// @brief The most bytes of the rebuilt file. 256 MiB by default.
    pub max_file: u64,
}

/// @brief How a file starts, for [`unpack_as`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum StartAs {
    /// @brief As a library if it cannot be anything else, as
    /// [`tailjump_elf::Dynamic::is_library`] says, and as a program otherwise.
    #[default]
    File,
    /// @brief As a program, at the entry point of its header.
    Program,
    /// @brief As a library, in the function of its `DT_INIT`. Bare code cannot,
    /// and [`RunOptions::raw`] goes before this.
    Library,
}

impl Default for UnpackOptions {
    /// @brief The defaults of each field.
    ///
    /// @return The options.
    fn default() -> Self {
        Self {
            run: RunOptions::default(),
            limits: AnalysisLimits::default(),
            entry: None,
            max_file: 256 << 20,
        }
    }
}

/// @brief What was found in a program that may be packed.
///
/// It serializes to the report with the schema `tailjump.unpack/1`. Two
/// analyses of one file with the same options give the same report, unless the
/// time ended one of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Unpacking {
    /// @brief Name and version of the report: `tailjump.unpack/1`.
    pub schema: &'static str,
    /// @brief Executable format, as in the report of `inspect`.
    pub format: &'static str,
    /// @brief Operating system of the program.
    pub os: &'static str,
    /// @brief Processor of the program.
    pub arch: &'static str,
    /// @brief How the file was started, if it was as a shared library. For a
    /// library, "the program" in the rest of the report is the library, and it
    /// starts in its initialization.
    pub library: Option<LibraryRecord>,
    /// @brief Whether the start of the original program was found.
    pub verdict: UnpackVerdict,
    /// @brief The rebuilt program. It is made only from a candidate that is
    /// confirmed, or that was chosen, or when a dynamic program is handed over to
    /// its dynamic linker. To accept another one, choose it with
    /// [`UnpackOptions::entry`].
    pub file: Option<RebuiltFile>,
    /// @brief Why there is no file.
    pub no_file: Option<String>,
    /// @brief Whether the verdict is what was asked for: confirmed or handed off,
    /// or chosen if there was an address.
    #[serde(skip)]
    pub accepted: bool,
    /// @brief The moment in which the program was about to start a dynamic
    /// linker, if there was one. The run ends there.
    pub hand_off: Option<HandOffRecord>,
    /// @brief The kind of packer, from `I` to `VI`, in the taxonomy of
    /// Ugarte-Pedrero et al. (2015). `None` if there is no candidate, or if the
    /// program was handed over to its dynamic linker.
    pub packer_type: Option<String>,
    /// @brief The moments in which the program may start.
    pub candidates: Vec<CandidateRecord>,
    /// @brief Candidates that are not in the list, because of the limit.
    pub dropped_candidates: u64,
    /// @brief The code of each layer. What the layer N has was written by code
    /// of the layer N-1.
    pub layers: Vec<LayerRecord>,
    /// @brief How execution went from one layer to another.
    pub transitions: Vec<TransitionRecord>,
    /// @brief Why the run is over.
    pub outcome: Outcome,
    /// @brief Instructions executed. `None` if the time ended the run.
    pub instructions: Option<u64>,
    /// @brief The system calls that the emulator does not have.
    pub unknown_system_calls: UnknownSystemCalls,
    /// @brief The files that the program asked for and do not exist for it.
    pub missing_files: MissingFiles,
    /// @brief The trace, if there is one.
    pub trace: Option<TraceSummary>,
    /// @brief Why the trace was not written to its end.
    #[serde(skip)]
    pub trace_error: Option<String>,
    /// @brief The code that was executed, if it was asked for.
    pub coverage: Option<CoverageSummary>,
}

/// @brief A shared library whose initialization was called, as a dynamic linker
/// does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct LibraryRecord {
    /// @brief Who said that it is a library: `file` or `analyst`.
    pub decided_by: &'static str,
    /// @brief What was added to every address of the file.
    pub base: Hex,
    /// @brief Address in memory of the function that `DT_INIT` names, where it
    /// started.
    pub init: Hex,
    /// @brief Whether that function returned to the dynamic linker. The run ends
    /// there.
    pub returned: bool,
}

impl LibraryRecord {
    /// @brief Describes a library that was loaded.
    ///
    /// @param library Where it is.
    ///
    /// @param decided_by Who said that it is one.
    ///
    /// @param returned Whether its initialization returned.
    ///
    /// @return The record.
    fn new(library: LoadedLibrary, decided_by: Option<&'static str>, returned: bool) -> Self {
        Self {
            decided_by: decided_by.unwrap_or("file"),
            base: Hex(library.bias),
            init: Hex(library.init),
            returned,
        }
    }
}

/// @brief Whether the start of the original program was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum UnpackVerdict {
    /// @brief Independent pieces of evidence say that it starts there.
    Confirmed {
        /// @brief Number of the candidate.
        candidate: u16,
        /// @brief Its address.
        address: Hex,
    },
    /// @brief The analyst chose it with [`UnpackOptions::entry`].
    Chosen {
        /// @brief Number of the candidate.
        candidate: u16,
        /// @brief Its address.
        address: Hex,
    },
    /// @brief The original program is dynamic, and the packer was about to start
    /// its dynamic linker. The program would start later, at the address that
    /// `AT_ENTRY` and its own header say. [`Unpacking::hand_off`] has the rest.
    HandOff {
        /// @brief Address where the program starts.
        address: Hex,
    },
    /// @brief It is the best candidate, and that is not enough.
    Inconclusive {
        /// @brief Number of the candidate.
        candidate: u16,
        /// @brief Its address.
        address: Hex,
        /// @brief What is missing, as a sentence.
        #[serde(serialize_with = "sentence")]
        reason: tailjump_unpack::Doubt,
    },
    /// @brief The program did not execute anything that it had written.
    NothingGenerated,
}

/// @brief A packer that was about to start the dynamic linker of the original
/// program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct HandOffRecord {
    /// @brief Address where the original program starts. It was not executed.
    /// `None` if the auxiliary vector does not lead to the header of a dynamic
    /// program that starts at `AT_ENTRY`. Then there is no verdict about it.
    pub program_entry: Option<Hex>,
    /// @brief The path of the dynamic linker that the program asks for.
    pub interpreter: Option<FileText>,
    /// @brief `given` if the dynamic linker is a file of
    /// [`RunOptions::files`], and `stand_in` if it is the one that tailjump puts
    /// there, which does nothing.
    pub source: &'static str,
    /// @brief Address where the dynamic linker starts, where execution was.
    pub linker_entry: Hex,
    /// @brief What was added to the addresses of the file of the dynamic linker.
    pub linker_base: Hex,
    /// @brief The branch that led there.
    pub branch: Option<BranchRecord>,
    /// @brief Instructions executed before.
    pub instructions: u64,
}

/// @brief Serializes something as the text that it displays.
///
/// @param value The value.
///
/// @param serializer Destination.
///
/// @return What the serializer returns.
///
/// @retval `Err(S::Error)` The serializer failed.
fn sentence<S: serde::Serializer>(
    value: &impl std::fmt::Display,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.collect_str(value)
}

/// @brief The rebuilt program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct RebuiltFile {
    /// @brief The file. It is the program that was hidden, ready to run: treat
    /// it as what it is. It is not in the report.
    #[serde(skip)]
    pub contents: Vec<u8>,
    /// @brief Its size.
    pub size: usize,
    /// @brief Address in its header where it starts. A library usually has a zero
    /// there.
    pub entry: Hex,
    /// @brief Address in the file of the initialization, its `DT_INIT`, if it is
    /// a library.
    pub init: Option<Hex>,
    /// @brief `original` if its header is the one that the program had in
    /// memory, and `new` if it was made.
    pub header: &'static str,
    /// @brief Why the original header was not used.
    pub header_error: Option<String>,
    /// @brief What whoever has the file needs to know.
    pub warning: &'static str,
}

/// @brief A moment in which execution arrived at code that had been generated
/// and had not been executed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct CandidateRecord {
    /// @brief Its number, from 1.
    pub id: u16,
    /// @brief The address.
    pub address: Hex,
    /// @brief `confirmed`, `chosen`, `inconclusive` or `superseded`.
    pub standing: &'static str,
    /// @brief The sum of the weights of the evidence.
    pub score: i32,
    /// @brief What speaks for it and against it.
    pub evidence: Vec<EvidenceRecord>,
    /// @brief The layer of the code.
    pub layer: u8,
    /// @brief The layer that execution came from.
    pub from_layer: u8,
    /// @brief The branch that led here. `None` if execution only continued.
    pub branch: Option<BranchRecord>,
    /// @brief Instructions executed before.
    pub instructions: u64,
    /// @brief The last instruction that wrote code of that layer in that page.
    pub writer: Option<Hex>,
    /// @brief Whether older code was executed again after it.
    pub returned: bool,
    /// @brief Whether it only led to the next one.
    pub trampoline: bool,
}

/// @brief A piece of evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct EvidenceRecord {
    /// @brief Its name.
    pub name: &'static str,
    /// @brief What it is about. Pieces about one thing count as one opinion.
    pub group: &'static str,
    /// @brief How much it counts.
    pub weight: i32,
    /// @brief What it says, as a sentence.
    pub meaning: &'static str,
}

/// @brief A branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct BranchRecord {
    /// @brief `jump`, `conditional`, `call` or `return`.
    pub kind: &'static str,
    /// @brief Its address.
    pub from: Hex,
}

/// @brief The code of a layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct LayerRecord {
    /// @brief The number. 0 is the file.
    pub layer: u8,
    /// @brief Bytes that were written in it, each one as often as it was
    /// written.
    pub written: u64,
    /// @brief Generated bytes that were executed.
    pub executed: u64,
    /// @brief Times that new code was written after executing the one before.
    pub frames: u32,
    /// @brief Where its bytes were at the end.
    pub regions: Vec<RegionRecord>,
}

/// @brief Bytes of a layer that are together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct RegionRecord {
    /// @brief The first address.
    pub start: Hex,
    /// @brief The address after the last one.
    pub end: Hex,
    /// @brief How many bytes between the two are of the layer.
    pub bytes: u64,
    /// @brief How many of them were executed.
    pub executed: u64,
}

/// @brief Execution went from a layer to another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct TransitionRecord {
    /// @brief The layer before.
    pub from: u8,
    /// @brief The layer after.
    pub to: u8,
    /// @brief How many times.
    pub count: u64,
    /// @brief Where it arrived the first time.
    pub first: Hex,
}

/// @brief Why the simulated system does not go on.
enum Stopped {
    /// @brief The kernel said so.
    Kernel(End),
    /// @brief There is no time left.
    Time,
    /// @brief The initialization of the library returned to the dynamic linker.
    Returned,
}

/// @brief The simulated Linux, as the engine sees it.
#[derive(Clone)]
struct Linux {
    /// @brief The process.
    process: Process,
    /// @brief The objects that the program made and wrote, which are its files
    /// in memory. Everything that they have was seen.
    own: BTreeSet<ObjectId>,
    /// @brief When the analysis has to end. `None` if it is too far away.
    deadline: Option<Instant>,
    /// @brief What the last call did to the mappings.
    mappings: Mappings,
    /// @brief Where the dynamic linker waits for a library.
    linker: Option<u64>,
}

/// @brief Turns what the kernel does to the memory into what the engine wants
/// to know. It looks at the permissions and at what is mapped by itself.
struct Notes<'a> {
    /// @brief See [`Linux::own`].
    own: &'a mut BTreeSet<ObjectId>,
    /// @brief Where the engine reads.
    effects: &'a mut Effects,
    /// @brief Where whoever watches the run reads.
    mappings: &'a mut Mappings,
}

impl Observer for Notes<'_> {
    /// @brief Receives a change.
    ///
    /// @param call The system call. The engine knows where it is.
    ///
    /// @param effect The change.
    fn observe(&mut self, call: &Call, effect: &Effect) {
        self.mappings.observe(call, effect);
        match *effect {
            Effect::Write { address, span } => {
                self.effects.wrote(address, span);
            }
            Effect::Resize { object, old, new } => {
                self.own.insert(object);
                self.effects.resized(object, old.min(new));
            }
            Effect::Map {
                backing: Backing::Private { object, .. } | Backing::Shared { object, .. },
                ..
            } if !self.own.contains(&object) => self.effects.mapped(object),
            _ => {}
        }
    }
}

impl System for Linux {
    type End = Stopped;

    /// @brief Answers a system call.
    ///
    /// @param cpu The registers.
    ///
    /// @param space The memory.
    ///
    /// @param\[out\] effects Receives what it did to the memory.
    ///
    /// @return Whether the program continues.
    fn call(
        &mut self,
        cpu: &mut Cpu,
        space: &mut AddressSpace,
        effects: &mut Effects,
    ) -> ControlFlow<Stopped> {
        // A slice can have many calls, and each one can take long.
        if self.is_late() {
            return ControlFlow::Break(Stopped::Time);
        }
        self.mappings = Mappings::default();
        let mut notes = Notes {
            own: &mut self.own,
            effects,
            mappings: &mut self.mappings,
        };
        dispatch_with(cpu, space, &mut self.process, &mut notes).map_break(Stopped::Kernel)
    }

    /// @brief Tells whether a dynamic linker is about to start.
    ///
    /// @param cpu The registers.
    ///
    /// @param space The memory.
    ///
    /// @return Whether execution is at the entry point of a file that is not of
    /// the program. That code is never the original program, so the run ends
    /// also if the stack does not describe a dynamic one.
    fn is_hand_off(&self, cpu: &Cpu, space: &AddressSpace) -> bool {
        linker::starting(self.process.files(), cpu, space).is_some()
    }

    /// @brief Tells whether a library returned to its dynamic linker.
    ///
    /// @param exception The exception.
    ///
    /// @param cpu The registers.
    ///
    /// @return That it did, if the exception is that nothing can be executed at
    /// the address where it had to return.
    fn end_of(&self, exception: &Exception, cpu: &Cpu) -> Option<Stopped> {
        let returned = matches!(exception, Exception::PageFault(_))
            && self.linker.is_some_and(|linker| linker == cpu.rip());
        returned.then_some(Stopped::Returned)
    }
}

impl Linux {
    /// @brief Looks at the clock.
    ///
    /// @return `true` if there is no time left.
    fn is_late(&self) -> bool {
        self.deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
    }
}

impl<L: Level> Watcher<Linux> for Watch<'_, L> {
    /// @brief Looks at the machine.
    ///
    /// @param _stop It has nothing else to say.
    ///
    /// @param cpu The registers.
    ///
    /// @param space The memory.
    fn stopped(&mut self, _stop: Look, cpu: &Cpu, space: &AddressSpace) {
        self.look(cpu, space);
    }

    /// @brief Describes the call.
    ///
    /// @param cpu The registers.
    ///
    /// @param space The memory.
    ///
    /// @param _system Not used.
    fn calling(&mut self, cpu: &Cpu, space: &AddressSpace, _system: &mut Linux) {
        self.before_call(cpu, space);
    }

    /// @brief Finishes the description.
    ///
    /// @param cpu The registers.
    ///
    /// @param system The system, which knows what the call did.
    ///
    /// @param ended Whether the program does not continue.
    fn called(&mut self, cpu: &Cpu, system: &mut Linux, ended: bool) {
        self.after_call(cpu, &system.mappings, ended);
    }
}

/// @brief Explains why a run is over.
///
/// @param ending What the engine says, or `None` if the time ended it.
///
/// @param machine The program.
///
/// @return The outcome.
fn outcome(ending: Option<Ending<Stopped>>, machine: &Machine<IcedDecoder>) -> Outcome {
    let limit = match ending {
        None | Some(Ending::System(Stopped::Time)) => RunLimit::Time,
        Some(Ending::System(Stopped::Kernel(end))) => return ended(end, machine.space()),
        Some(Ending::Lookahead) => return Outcome::Settled,
        Some(Ending::HandOff { .. } | Ending::System(Stopped::Returned)) => {
            return Outcome::HandedOff;
        }
        Some(Ending::Exception(exception)) => return killed(&exception, machine),
        Some(Ending::Unsupported { length, mnemonic }) => {
            return unsupported(machine, length, mnemonic);
        }
        Some(Ending::Exhausted(exhausted)) => exhausted.into(),
        Some(Ending::Limit(AnalysisLimit::Layers)) => RunLimit::Layers,
        Some(Ending::Limit(AnalysisLimit::Candidates)) => RunLimit::Candidates,
        // The other one is the memory of the tracker. The enum is open.
        Some(_) => RunLimit::Tracking,
    };
    Outcome::Limit { limit }
}

/// @brief Names a kind of branch in the report.
///
/// @param kind The kind.
///
/// @return The name.
const fn branch_name(kind: TransferKind) -> &'static str {
    match kind {
        TransferKind::Jump => "jump",
        TransferKind::Conditional => "conditional",
        TransferKind::Call => "call",
        TransferKind::Return => "return",
    }
}

impl From<Transfer> for BranchRecord {
    /// @brief Describes a branch.
    ///
    /// @param transfer The branch.
    ///
    /// @return The description.
    fn from(transfer: Transfer) -> Self {
        Self {
            kind: branch_name(transfer.kind),
            from: Hex(transfer.from),
        }
    }
}

impl From<&Evidence> for EvidenceRecord {
    /// @brief Describes a piece of evidence.
    ///
    /// @param evidence The evidence.
    ///
    /// @return The description.
    fn from(evidence: &Evidence) -> Self {
        Self {
            name: evidence.signal.name,
            group: match evidence.signal.group {
                Group::Flow => "flow",
                Group::Memory => "memory",
                Group::Start => "start",
                Group::Declared => "declared",
                Group::Code => "code",
                // The enum is open, and this version has no other one.
                _ => "other",
            },
            weight: evidence.weight,
            meaning: evidence.signal.meaning,
        }
    }
}

impl From<&Candidate> for CandidateRecord {
    /// @brief Describes a candidate.
    ///
    /// @param candidate The candidate.
    ///
    /// @return The description.
    fn from(candidate: &Candidate) -> Self {
        Self {
            id: candidate.id,
            address: Hex(candidate.address),
            standing: match candidate.standing {
                Standing::Confirmed => "confirmed",
                Standing::Chosen => "chosen",
                Standing::Inconclusive(_) => "inconclusive",
                Standing::Superseded => "superseded",
            },
            score: candidate.score,
            evidence: candidate.evidence.iter().map(Into::into).collect(),
            layer: candidate.layer.number(),
            from_layer: candidate.from.number(),
            branch: candidate.transfer.map(Into::into),
            instructions: candidate.executed,
            writer: candidate.writer.map(Hex),
            returned: candidate.returned,
            trampoline: candidate.is_trampoline(),
        }
    }
}

impl From<LayerSummary> for LayerRecord {
    /// @brief Describes a layer.
    ///
    /// @param layer The layer.
    ///
    /// @return The description.
    fn from(layer: LayerSummary) -> Self {
        let regions = layer.regions.iter().map(|region| RegionRecord {
            start: Hex(region.start),
            end: Hex(region.end),
            bytes: region.bytes,
            executed: region.executed,
        });
        Self {
            layer: layer.layer.number(),
            written: layer.written,
            executed: layer.executed,
            frames: layer.frames,
            regions: regions.collect(),
        }
    }
}

impl From<Transition> for TransitionRecord {
    /// @brief Describes the transitions between two layers.
    ///
    /// @param transition The transitions.
    ///
    /// @return The description.
    fn from(transition: Transition) -> Self {
        Self {
            from: transition.from.number(),
            to: transition.to.number(),
            count: transition.count,
            first: Hex(transition.first),
        }
    }
}

/// @brief Makes the file of a program that is about to start.
///
/// @param entry The program.
///
/// @param limit The most bytes of the file.
///
/// @return The file.
///
/// @retval `Err(String)` Why there is none.
fn rebuild(
    entry: &Session<AtEntry<IcedDecoder, Linux>>,
    limit: u64,
) -> Result<RebuiltFile, String> {
    let session = entry.dump().map_err(|error| error.to_string())?;
    let (contents, header_error) = match session.rebuild(&ReuseHeader { limit }) {
        Ok(contents) => (contents, None),
        Err(reason) => {
            let made = session.rebuild(&SynthesizeHeader { limit });
            let contents = made.map_err(|error| error.to_string())?;
            (contents, Some(reason.to_string()))
        }
    };
    describe(contents, header_error)
}

/// @brief Describes a rebuilt file.
///
/// @param contents The file.
///
/// @param header_error Why it does not have its original header, if it does not.
///
/// @return The description, with the file.
///
/// @retval `Err(String)` It is not a file that can be read again.
fn describe(contents: Vec<u8>, header_error: Option<String>) -> Result<RebuiltFile, String> {
    let elf = tailjump_elf::parse(&contents).map_err(|error| error.to_string())?;
    let start = Hex(elf.header().e_entry);
    Ok(RebuiltFile {
        size: contents.len(),
        entry: start,
        header: if header_error.is_none() {
            "original"
        } else {
            "new"
        },
        header_error,
        init: None,
        warning: "this is the program that was hidden, and it does what its author wanted",
        contents,
    })
}

/// @brief Makes the file of a dynamic program that waits for its dynamic linker.
///
/// @param entry The moment.
///
/// @param limit The most bytes of the file.
///
/// @return The file.
///
/// @retval `Err(String)` Why there is none. There is no file with a new header:
/// it would have the dynamic linker in it, and start there.
fn rebuild_dynamic(
    entry: &Session<AtEntry<IcedDecoder, Linux>>,
    limit: u64,
) -> Result<RebuiltFile, String> {
    let session = entry.dump().map_err(|error| error.to_string())?;
    let contents = session
        .rebuild(&ReuseHeader { limit })
        .map_err(|error| error.to_string())?;
    describe(contents, None)
}

/// @brief Makes the file of a library that is about to be initialized.
///
/// @param entry The moment.
///
/// @param library How it was loaded.
///
/// @param limit The most bytes of the file.
///
/// @return The file.
///
/// @retval `Err(String)` Why there is none. There is no file with a new header:
/// a linker would find nothing in it.
fn rebuild_library(
    entry: &Session<AtEntry<IcedDecoder, Linux>>,
    library: LoadedLibrary,
    limit: u64,
) -> Result<RebuiltFile, String> {
    let session = entry.dump().map_err(|error| error.to_string())?;
    let contents = session
        .rebuild(&RebuildLibrary::new(library, limit))
        .map_err(|error| error.to_string())?;
    let init = entry.machine().cpu().rip().wrapping_sub(library.bias);
    let mut file = describe(contents, None)?;
    file.init = Some(Hex(init));
    Ok(file)
}

/// @brief Decides whether a file starts as a library.
///
/// @param file Contents of the whole file.
///
/// @param start_as What the analyst says.
///
/// @param options What it can take. Bare code is never a library.
///
/// @return Who decided that it does, or `None` if it does not.
fn library_by(file: &[u8], start_as: StartAs, options: &UnpackOptions) -> Option<&'static str> {
    if options.run.raw.is_some() {
        return None;
    }
    match start_as {
        StartAs::Program => None,
        StartAs::Library => Some("analyst"),
        StartAs::File => {
            let elf = tailjump_elf::parse(file).ok()?;
            let dynamic = Dynamic::read(file, &elf)?;
            dynamic.is_library(&elf).then_some("file")
        }
    }
}

/// @brief Describes the moment in which a dynamic linker was about to start.
///
/// @param moment The moment.
///
/// @param report What the engine found.
///
/// @return The description, or `None` if no dynamic linker was starting.
fn describe_hand_off(
    moment: &Session<AtEntry<IcedDecoder, Linux>>,
    report: &Report<Stopped>,
) -> Option<HandOffRecord> {
    let branch = match &report.ending {
        Some(Ending::HandOff { transfer }) => *transfer,
        _ => None,
    };
    let (cpu, space) = (moment.machine().cpu(), moment.machine().space());
    let files = moment.system().process.files();
    let Linker { stand_in, base } = linker::starting(files, cpu, space)?;
    let program = DynamicStart::read(cpu, space);
    Some(HandOffRecord {
        program_entry: program.as_ref().map(|program| Hex(program.entry)),
        interpreter: program.map(|program| FileText::new(&program.interpreter)),
        source: if stand_in { "stand_in" } else { "given" },
        linker_entry: Hex(cpu.rip()),
        linker_base: Hex(base),
        branch: branch.map(Into::into),
        instructions: report.executed,
    })
}

/// @brief Runs a packed program inside the emulator until the original program
/// is in memory, and makes a file of it.
///
/// The program never runs on this machine. It goes on inside the emulator after
/// the original program started, to see what happens, but the file has what was
/// in memory before its first instruction.
///
/// ```
/// use tailjump::{UnpackOptions, UnpackVerdict, unpack};
/// # use tailjump_elf::{Header, Segment};
/// # let header = Header { e_entry: 0x40_0078, e_phnum: 1, ..Header::default() };
/// # let code = Segment {
/// #     p_type: 1, p_flags: 5, p_vaddr: 0x40_0000, p_filesz: 132, p_memsz: 132,
/// #     ..Segment::default()
/// # };
/// # let program = b"\xb8\x3c\0\0\0\xbf\x03\0\0\0\x0f\x05";
/// # let file = [&header.to_bytes()[..], &code.to_bytes(), program].concat();
///
/// let result = unpack(&file, &UnpackOptions::default())?;
/// match result.verdict {
///     UnpackVerdict::Confirmed { address, .. } => println!("it starts at {address}"),
///     // This one is not packed.
///     other => assert_eq!(other, UnpackVerdict::NothingGenerated),
/// }
/// # Ok::<(), tailjump::NoRun>(())
/// ```
///
/// @param file Contents of the whole file.
///
/// @param options What it can take, and what the program receives.
///
/// @return What was found. A program that is not packed, that crashes or that
/// reaches a limit is a result and not an error.
///
/// @retval `Err(NoRun)` The program cannot start.
pub fn unpack(file: &[u8], options: &UnpackOptions) -> Result<Unpacking, NoRun> {
    unpack_with(file, options, Observation::default())
}

/// @brief Unpacks a program as [`unpack()`] does, and writes its trace or
/// collects its coverage.
///
/// The coverage has a module for the rebuilt program, so it can be opened next
/// to it.
///
/// @param file Contents of the whole file.
///
/// @param options What it can take, and what the program receives.
///
/// @param observation What to write down.
///
/// @return What was found, which does not depend on what is written down.
///
/// @retval `Err(NoRun)` The program cannot start. Nothing was written.
pub fn unpack_with(
    file: &[u8],
    options: &UnpackOptions,
    observation: Observation<'_>,
) -> Result<Unpacking, NoRun> {
    unpack_as(file, StartAs::File, options, observation)
}

/// @brief Unpacks a file as [`unpack_with`] does, and the analyst says whether
/// it is a program or a library.
///
/// The other two functions leave that to the file, which is [`StartAs::File`].
///
/// @param file Contents of the whole file.
///
/// @param start_as How it starts.
///
/// @param options What it can take, and what the program receives.
///
/// @param observation What to write down.
///
/// @return What was found, which does not depend on what is written down.
///
/// @retval `Err(NoRun)` It cannot start in that way. Nothing was written.
pub fn unpack_as(
    file: &[u8],
    start_as: StartAs,
    options: &UnpackOptions,
    observation: Observation<'_>,
) -> Result<Unpacking, NoRun> {
    let start = Instant::now();
    let library = library_by(file, start_as, options);
    let emulation = Emulation::load_as(file, &options.run, library.is_some())?.with_stand_in();
    let detail = observation.trace.as_ref().map(|trace| trace.detail);
    Ok(match detail {
        Some(Detail::Instructions) => {
            analyse::<Everything>(file, emulation, library, options, observation, start)
        }
        Some(Detail::Blocks) => {
            analyse::<Branches>(file, emulation, library, options, observation, start)
        }
        _ if observation.coverage => {
            analyse::<Branches>(file, emulation, library, options, observation, start)
        }
        _ => analyse::<Quiet>(file, emulation, library, options, observation, start),
    })
}

/// @brief Rebuilds the program from its start.
///
/// @param entry The start, if one was accepted.
///
/// @param library How it was loaded, if it is a library.
///
/// @param options What the analysis can take.
///
/// @return The file.
///
/// @retval `Err(String)` Why there is none.
fn rebuilt(
    entry: Option<Session<AtEntry<IcedDecoder, Linux>>>,
    library: Option<LoadedLibrary>,
    options: &UnpackOptions,
) -> Result<RebuiltFile, String> {
    match (entry, library) {
        (Some(entry), Some(library)) => rebuild_library(&entry, library, options.max_file),
        (Some(entry), None) => rebuild(&entry, options.max_file),
        (None, _) if options.entry.is_some() => {
            Err("execution did not arrive at new code in the address that was chosen".to_owned())
        }
        (None, _) => Err("no entry point is confirmed".to_owned()),
    }
}

/// @brief Adds the rebuilt program to the coverage.
///
/// @param\[in,out\] coverage The coverage.
///
/// @param file The program.
///
/// @param address Address in memory of its first instruction.
///
/// @param name Its name.
fn add_rebuilt(coverage: &mut Coverage, file: &RebuiltFile, address: u64, name: &[u8]) {
    let Ok(elf) = tailjump_elf::parse(&file.contents) else {
        return;
    };
    // Where the header says, or at some distance if it can be anywhere.
    let bias = address.wrapping_sub(file.init.unwrap_or(file.entry).0);
    let segments = elf.segments().iter();
    let parts: Vec<_> = segments
        // What nobody can access is a hole that the program had reserved.
        .filter(|segment| segment.kind() == SegmentKind::Load && segment.p_flags & 7 != 0)
        .map(|segment| {
            let start = segment.p_vaddr.wrapping_add(bias);
            start..start.saturating_add(segment.p_memsz)
        })
        .collect();
    coverage.add_view(name, &parts, address);
}

/// @brief Turns the verdict of the engine into the one of the report.
///
/// @param found What the engine says.
///
/// @param candidates All the candidates.
///
/// @param handed_off Where the program starts, if it was handed over to its
/// dynamic linker. This goes before what the engine says.
///
/// @return The verdict.
fn verdict(found: Verdict, candidates: &[Candidate], handed_off: Option<Hex>) -> UnpackVerdict {
    if let Some(address) = handed_off {
        return UnpackVerdict::HandOff { address };
    }
    let address = |id| {
        let candidate = candidates.iter().find(|candidate| candidate.id == id);
        Hex(candidate.map_or(0, |candidate| candidate.address))
    };
    match found {
        Verdict::Confirmed { candidate } => UnpackVerdict::Confirmed {
            candidate,
            address: address(candidate),
        },
        Verdict::Chosen { candidate } => UnpackVerdict::Chosen {
            candidate,
            address: address(candidate),
        },
        Verdict::Inconclusive { candidate, doubt } => UnpackVerdict::Inconclusive {
            candidate,
            address: address(candidate),
            reason: doubt,
        },
        Verdict::NothingGenerated => UnpackVerdict::NothingGenerated,
    }
}

/// @brief Makes the configuration of the engine.
///
/// @param options What the analysis can take.
///
/// @param library How the file was loaded, if it is a library.
///
/// @return The configuration.
fn configuration(options: &UnpackOptions, library: Option<LoadedLibrary>) -> Config {
    Config {
        limits: options.limits,
        strategies: library.map_or_else(strategies, library_strategies),
        entry: options.entry,
        ..Config::default()
    }
}

/// @brief Adds the rebuilt program to the coverage, if its start is known.
///
/// @param\[in,out\] coverage The coverage.
///
/// @param file The program.
///
/// @param verdict Where it starts.
///
/// @param name Its name, if there is one.
fn cover_rebuilt(
    coverage: &mut Coverage,
    file: &RebuiltFile,
    verdict: UnpackVerdict,
    name: Option<&[u8]>,
) {
    if let UnpackVerdict::Confirmed { address, .. }
    | UnpackVerdict::Chosen { address, .. }
    | UnpackVerdict::HandOff { address } = verdict
    {
        add_rebuilt(coverage, file, address.0, name.unwrap_or(b"unpacked"));
    }
}

/// @brief Analyses a program that is in memory, and makes the report.
///
/// @param file Contents of the whole file.
///
/// @param emulation The program.
///
/// @param decided_by Who said that it is a library, or `None` if it is a program.
///
/// @param options What it can take.
///
/// @param observation What to write down.
///
/// @param start When it started.
///
/// @return What was found.
fn analyse<L: Level>(
    file: &[u8],
    emulation: Emulation,
    decided_by: Option<&'static str>,
    options: &UnpackOptions,
    mut observation: Observation<'_>,
    start: Instant,
) -> Unpacking {
    let rebuilt_name = observation.rebuilt_name.take();
    let mut watch = Watch::<L>::new(file, &emulation, &options.run, observation);
    let Emulation {
        machine,
        process,
        image,
        linker,
    } = emulation;
    let stack = machine.cpu().gpr(Gpr::Rsp);
    let library = linker.map(|_| LoadedLibrary::new(image.load_bias, image.entry, stack));
    let system = Linux {
        process,
        own: BTreeSet::new(),
        deadline: start.checked_add(options.run.timeout),
        mappings: Mappings::default(),
        linker,
    };
    let mut session = Session::new(machine, system, configuration(options, library)).start();
    let mut budget = Budget {
        instructions: options.run.max_instructions,
        slice: SLICE,
    };
    while session.run_with(&mut budget, &mut watch) == Pause::Slice && !session.system().is_late() {
    }

    let machine = session.machine().clone();
    let process = session.system().process.clone();
    let hand_off = session.hand_off();
    let (report, entry) = session.conclude();
    let handed = hand_off
        .as_ref()
        .and_then(|moment| describe_hand_off(moment, &report));
    let returned = matches!(report.ending, Some(Ending::System(Stopped::Returned)));
    let outcome = outcome(report.ending, &machine);
    let timed = Outcome::Limit {
        limit: RunLimit::Time,
    };
    // What the analyst asked for is never replaced by something else.
    let chosen = matches!(report.verdict, Verdict::Chosen { .. });
    let handed_off = handed
        .as_ref()
        .and_then(|record| record.program_entry)
        .filter(|start| !chosen && options.entry.is_none_or(|entry| entry == start.0));
    let accepted = handed_off.is_some()
        || chosen
        || options.entry.is_none() && matches!(report.verdict, Verdict::Confirmed { .. });
    let rebuilt = match hand_off.filter(|_| handed_off.is_some()) {
        Some(moment) => rebuild_dynamic(&moment, options.max_file),
        None if !accepted && options.entry.is_none() && handed.is_some() => Err(
            "a dynamic linker was about to start, and the stack does not lead to a dynamic program"
                .to_owned(),
        ),
        None => rebuilt(entry.filter(|_| accepted), library, options),
    };
    let (file, no_file) = match rebuilt {
        Ok(file) => (Some(file), None),
        Err(reason) => (None, Some(reason)),
    };
    let verdict = verdict(report.verdict, &report.candidates, handed_off);
    let instructions = (outcome != timed).then_some(report.executed);
    let Watched {
        trace,
        mut coverage,
        ..
    } = watch.finish(machine.cpu(), &outcome, instructions);
    if let (Some(coverage), Some(file)) = (&mut coverage, &file) {
        cover_rebuilt(coverage, file, verdict, rebuilt_name.as_deref());
    }
    let (trace, trace_error) = split(trace);
    Unpacking {
        schema: "tailjump.unpack/1",
        format: options.run.format(),
        os: "linux",
        arch: "x86-64",
        library: library.map(|library| LibraryRecord::new(library, decided_by, returned)),
        verdict,
        file,
        no_file,
        accepted,
        hand_off: handed,
        // The type is about what is executed after a candidate, and the program
        // is none of them.
        packer_type: report
            .packer_type
            .filter(|_| handed_off.is_none())
            .map(|kind| kind.to_string()),
        candidates: report.candidates.iter().map(Into::into).collect(),
        dropped_candidates: report.dropped_candidates,
        layers: report.layers.into_iter().map(Into::into).collect(),
        transitions: report.transitions.into_iter().map(Into::into).collect(),
        instructions,
        outcome,
        unknown_system_calls: process.unknown_calls().into(),
        missing_files: process.files().missing().into(),
        trace,
        trace_error,
        coverage: coverage.map(Into::into),
    }
}
