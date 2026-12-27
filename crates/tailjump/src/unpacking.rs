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
use tailjump_core::machine::{Budget, Machine, Transfer, TransferKind};
use tailjump_core::mem::{AddressSpace, Backing, ObjectId};
use tailjump_decode_iced::IcedDecoder;
use tailjump_linux::effects::{Effect, Observer};
use tailjump_linux::process::{Call, Process};
use tailjump_linux::syscalls::{End, dispatch_with};
use tailjump_unpack::evidence::{Evidence, Group};
use tailjump_unpack::session::AtEntry;
use tailjump_unpack::{
    AnalysisLimit, AnalysisLimits, Candidate, Config, Effects, Ending, LayerSummary, Pause,
    Session, Standing, System, Transition, Verdict,
};
use tailjump_unpack_elf::{ReuseHeader, SynthesizeHeader, strategies};

use crate::execution::{
    Emulation, MissingFiles, NoRun, Outcome, RunLimit, RunOptions, SLICE, UnknownSystemCalls,
    ended, killed, unsupported,
};
use crate::finding::Hex;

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
    /// @brief Whether the start of the original program was found.
    pub verdict: UnpackVerdict,
    /// @brief The rebuilt program. It is made only from a candidate that is
    /// confirmed, or that was chosen. To accept another one, choose it with
    /// [`UnpackOptions::entry`].
    pub file: Option<RebuiltFile>,
    /// @brief Why there is no file.
    pub no_file: Option<String>,
    /// @brief Whether the verdict is what was asked for: confirmed, or chosen if
    /// there was an address.
    #[serde(skip)]
    pub accepted: bool,
    /// @brief The kind of packer, from `I` to `VI`, in the taxonomy of
    /// Ugarte-Pedrero et al. (2015).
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
    /// @brief Address in its header where it starts.
    pub entry: Hex,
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
}

/// @brief Turns what the kernel does to the memory into what the engine wants
/// to know. It looks at the permissions and at what is mapped by itself.
struct Notes<'a> {
    /// @brief See [`Linux::own`].
    own: &'a mut BTreeSet<ObjectId>,
    /// @brief Where the engine reads.
    effects: &'a mut Effects,
}

impl Observer for Notes<'_> {
    /// @brief Receives a change.
    ///
    /// @param _call The system call. The engine knows where it is.
    ///
    /// @param effect The change.
    fn observe(&mut self, _call: &Call, effect: &Effect) {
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
        let own = &mut self.own;
        let mut notes = Notes { own, effects };
        dispatch_with(cpu, space, &mut self.process, &mut notes).map_break(Stopped::Kernel)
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
        Some(Ending::System(Stopped::Kernel(end))) => return ended(end),
        Some(Ending::Lookahead) => return Outcome::Settled,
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
        warning: "this is the program that was hidden, and it does what its author wanted",
        contents,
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
    let start = Instant::now();
    let Emulation { machine, process } = Emulation::load(file, &options.run)?;
    let system = Linux {
        process,
        own: BTreeSet::new(),
        deadline: start.checked_add(options.run.timeout),
    };
    let config = Config {
        limits: options.limits,
        strategies: strategies(),
        entry: options.entry,
        ..Config::default()
    };
    let mut session = Session::new(machine, system, config).start();
    let mut budget = Budget {
        instructions: options.run.max_instructions,
        slice: SLICE,
    };
    while session.run(&mut budget) == Pause::Slice && !session.system().is_late() {}

    let machine = session.machine().clone();
    let process = session.system().process.clone();
    let (report, entry) = session.conclude();
    let outcome = outcome(report.ending, &machine);
    let timed = Outcome::Limit {
        limit: RunLimit::Time,
    };
    // What the analyst asked for is never replaced by something else.
    let accepted = match report.verdict {
        Verdict::Confirmed { .. } => options.entry.is_none(),
        Verdict::Chosen { .. } => true,
        _ => false,
    };
    let rebuilt = match entry.filter(|_| accepted) {
        Some(entry) => rebuild(&entry, options.max_file),
        None if options.entry.is_some() => {
            Err("execution did not arrive at new code in the address that was chosen".to_owned())
        }
        None => Err("no entry point is confirmed".to_owned()),
    };
    let (file, no_file) = match rebuilt {
        Ok(file) => (Some(file), None),
        Err(reason) => (None, Some(reason)),
    };
    let address = |id| {
        let mut candidates = report.candidates.iter();
        let found = candidates.find(|candidate| candidate.id == id);
        Hex(found.map_or(0, |candidate| candidate.address))
    };
    let verdict = match report.verdict {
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
    };
    Ok(Unpacking {
        schema: "tailjump.unpack/1",
        format: "elf64",
        os: "linux",
        arch: "x86-64",
        verdict,
        file,
        no_file,
        accepted,
        packer_type: report.packer_type.map(|kind| kind.to_string()),
        candidates: report.candidates.iter().map(Into::into).collect(),
        dropped_candidates: report.dropped_candidates,
        layers: report.layers.into_iter().map(Into::into).collect(),
        transitions: report.transitions.into_iter().map(Into::into).collect(),
        instructions: (outcome != timed).then_some(report.executed),
        outcome,
        unknown_system_calls: process.unknown_calls().into(),
        missing_files: process.files().missing().into(),
    })
}
