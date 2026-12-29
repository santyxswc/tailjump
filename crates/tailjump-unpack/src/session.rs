/*
 * @file session.rs
 * @brief An analysis, from a program in memory to a dump of it unpacked.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief An analysis, from a program in memory to a dump of it unpacked.
//!
//! Each step of the analysis is a type, so the steps cannot be done in another
//! order. A dump can be rebuilt:
//!
//! ```
//! # use tailjump_unpack::{Rebuilder, session::{Dumped, Session}};
//! fn rebuild<R: Rebuilder>(session: &Session<Dumped>, how: &R) {
//!     let _ = session.rebuild(how);
//! }
//! ```
//!
//! Before the dump there is nothing to rebuild, so this does not compile:
//!
//! ```compile_fail,E0599
//! # use tailjump_unpack::{Rebuilder, session::{AtEntry, Session}};
//! fn rebuild<D, S, R: Rebuilder>(session: &Session<AtEntry<D, S>>, how: &R) {
//!     let _ = session.rebuild(how);
//! }
//! ```

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::ops::ControlFlow;

use tailjump_core::cpu::Cpu;
use tailjump_core::exec::Exception;
use tailjump_core::inst::Decoder;
use tailjump_core::machine::{Both, Budget, Exhausted, Exit, Machine, Transfer, TransferKind};
use tailjump_core::mem::{AddressSpace, ObjectId, PageSpan};

use crate::candidate::{Candidate, Rank};
use crate::dump::{Dump, DumpTooLarge, Rebuilder};
use crate::evidence::{Evidence, OepStrategy, Scene, Signal, Trace, Weights, neutral_strategies};
use crate::layer::{LayerSummary, Transition};
use crate::limits::{AnalysisLimit, AnalysisLimits};
use crate::tracker::{Arrival, Stop, Tracker, Visit};
use crate::verdict::{PackerType, Verdict, classify, decide};
use crate::watcher::Watcher;

/// @brief Distance from which a jump to code of the same layer is far.
const FAR: u64 = 4096;

/// @brief The simulated system under the program.
///
/// A clone is a part of each snapshot, so it has to hold everything that a
/// system call can change outside of the processor and the memory.
pub trait System: Clone {
    /// @brief Why the program does not continue.
    type End;

    /// @brief Answers the system call that the registers describe.
    ///
    /// @param cpu The registers, after `syscall`.
    ///
    /// @param space The memory.
    ///
    /// @param\[out\] effects Receives what the call wrote for the program.
    /// Without this the analysis does not see code that comes from the kernel.
    ///
    /// @return Whether the program continues.
    fn call(
        &mut self,
        cpu: &mut Cpu,
        space: &mut AddressSpace,
        effects: &mut Effects,
    ) -> ControlFlow<Self::End>;

    /// @brief Tells whether the program is about to start somebody else, who
    /// will start the original one: a dynamic linker.
    ///
    /// It is asked when execution arrives at code that it had not executed. The
    /// run ends there, with [`Ending::HandOff`].
    ///
    /// @param cpu The registers. RIP is where it arrives.
    ///
    /// @param space The memory.
    ///
    /// @return Whether it is. A system without dynamic linkers says no.
    fn is_hand_off(&self, cpu: &Cpu, space: &AddressSpace) -> bool {
        let _ = (cpu, space);
        false
    }

    /// @brief Tells whether an exception is how the program ends, and not an
    /// error of it.
    ///
    /// Whoever calls a function that is analysed alone can wait for it at an
    /// address where there is nothing to execute.
    ///
    /// @param exception The exception.
    ///
    /// @param cpu The registers. RIP is where it happened.
    ///
    /// @return What the run ends with, as [`Ending::System`]. `None` leaves it as
    /// [`Ending::Exception`], and so does a system that does not say anything.
    fn end_of(&self, exception: &Exception, cpu: &Cpu) -> Option<Self::End> {
        let _ = (exception, cpu);
        None
    }
}

/// @brief What a system call did to the memory on behalf of the program.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Effects {
    /// @brief The pages written, with an address if it was through one.
    writes: Vec<(Option<u64>, PageSpan)>,
    /// @brief The objects mapped.
    mapped: Vec<ObjectId>,
    /// @brief The objects cut, and the position from which they have zeros.
    cut: Vec<(ObjectId, u64)>,
}

impl Effects {
    /// @brief Reports that bytes were written, as `read` does to a buffer or
    /// `write` to a file in memory.
    ///
    /// @param address Address of the first byte, or `None` if it was written in
    /// an object and not through a mapping.
    ///
    /// @param span What [`AddressSpace::write_with`] observed. For an object,
    /// the same description of the page of the object.
    pub fn wrote(&mut self, address: Option<u64>, span: PageSpan) {
        self.writes.push((address, span));
    }

    /// @brief Reports that the program mapped an object, such as a file. What
    /// the object has, and nobody was seen writing, is then as if the program
    /// had written it. The file of the program itself is an exception: it is
    /// the image.
    ///
    /// @param object The object.
    pub fn mapped(&mut self, object: ObjectId) {
        self.mapped.push(object);
    }

    /// @brief Reports that an object has another size, as `ftruncate` does.
    ///
    /// @param object The object.
    ///
    /// @param from The smaller of the two sizes. What there is after it now is
    /// zeros that nobody wrote.
    pub fn resized(&mut self, object: ObjectId, from: u64) {
        self.cut.push((object, from));
    }
}

/// @brief How to analyse.
pub struct Config {
    /// @brief The limits.
    pub limits: AnalysisLimits,
    /// @brief Who looks for evidence.
    pub strategies: Vec<Box<dyn OepStrategy>>,
    /// @brief How much each piece counts.
    pub weights: Weights,
    /// @brief Where the program starts, if the analyst already knows. The
    /// verdict is then [`Verdict::Chosen`] if execution arrives at new code
    /// there, whatever the evidence says. If it arrives several times, it is
    /// the one with the best evidence, or the last.
    pub entry: Option<u64>,
}

impl Default for Config {
    /// @brief The default limits, and the strategies that are valid for any
    /// system.
    ///
    /// @return The configuration.
    fn default() -> Self {
        Self {
            limits: AnalysisLimits::default(),
            strategies: neutral_strategies(),
            weights: Weights::default(),
            entry: None,
        }
    }
}

impl fmt::Debug for Config {
    /// @brief Writes everything but the strategies, which are only counted.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("limits", &self.limits)
            .field("strategies", &self.strategies.len())
            .field("weights", &self.weights)
            .field("entry", &self.entry)
            .finish()
    }
}

/// @brief Why the run is over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ending<E> {
    /// @brief The system says that the program does not continue.
    System(E),
    /// @brief Nothing new happened for [`AnalysisLimits::lookahead`]
    /// instructions after a candidate.
    Lookahead,
    /// @brief The program was about to start a dynamic linker, as
    /// [`System::is_hand_off`] says. [`Session::hand_off`] gives that moment.
    HandOff {
        /// @brief The branch that led there, if it was one.
        transfer: Option<Transfer>,
    },
    /// @brief The processor raised an exception.
    Exception(Exception),
    /// @brief The emulator does not have an instruction.
    Unsupported {
        /// @brief Size of the encoding in bytes.
        length: u8,
        /// @brief Name of the instruction.
        mnemonic: String,
    },
    /// @brief A budget of the program is exhausted.
    Exhausted(Exhausted),
    /// @brief A limit of the analysis was reached.
    Limit(AnalysisLimit),
}

/// @brief Why [`Session::run`] returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pause {
    /// @brief [`Budget::slice`] instructions were executed. The caller can look
    /// at the clock, and continue or conclude.
    Slice,
    /// @brief The run is over.
    Over,
}

/// @brief The whole state of an analysis at the arrival to a candidate.
struct Snapshot<D, S> {
    /// @brief The number of the candidate.
    candidate: u16,
    /// @brief The processor and the memory.
    machine: Machine<D>,
    /// @brief The system.
    system: S,
    /// @brief What was known of the past.
    tracker: Tracker,
}

/// @brief An analysis in one of its states: [`Loaded`], [`Running`],
/// [`AtEntry`] or [`Dumped`].
pub struct Session<T> {
    /// @brief The state.
    state: T,
}

impl<T> fmt::Debug for Session<T> {
    /// @brief Writes the name of the state.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Session")
            .field(&core::any::type_name::<T>())
            .finish()
    }
}

/// @brief The program is in memory and has executed nothing.
pub struct Loaded<D, S> {
    /// @brief The processor and the memory.
    machine: Machine<D>,
    /// @brief The system.
    system: S,
    /// @brief How to analyse.
    config: Config,
}

/// @brief The program is running.
pub struct Running<D, S: System> {
    /// @brief The processor and the memory.
    machine: Machine<D>,
    /// @brief The system.
    system: S,
    /// @brief How to analyse.
    config: Config,
    /// @brief What is known of the past.
    tracker: Tracker,
    /// @brief The snapshots of the best candidates.
    snapshots: Vec<Snapshot<D, S>>,
    /// @brief Snapshots taken.
    captures: u32,
    /// @brief Snapshots that were not taken because of the limit.
    refused: u64,
    /// @brief Address where it started.
    start: u64,
    /// @brief The last value seen of [`Tracker::floor`].
    floor: u16,
    /// @brief The instruction count at which the lookahead ends.
    deadline: Option<u64>,
    /// @brief Why it is over.
    ending: Option<Ending<S::End>>,
}

/// @brief The program is about to execute its first instruction.
pub struct AtEntry<D, S> {
    /// @brief The snapshot of that moment.
    snapshot: Snapshot<D, S>,
    /// @brief Address of the branch that led there, if it was one.
    transfer: Option<Transfer>,
    /// @brief Address where the analysis started.
    start: u64,
    /// @brief The limit of the dump.
    limit: u64,
}

/// @brief The memory was copied.
pub struct Dumped {
    /// @brief The copy.
    dump: Dump,
}

/// @brief What an analysis found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report<E> {
    /// @brief Where the program starts, and how sure it is.
    pub verdict: Verdict,
    /// @brief The kind of packer, if the program starts there. `None` without a
    /// candidate.
    pub packer_type: Option<PackerType>,
    /// @brief The candidates that were kept, in order.
    pub candidates: Vec<Candidate>,
    /// @brief How many others there were.
    pub dropped_candidates: u64,
    /// @brief Candidates without a snapshot because of
    /// [`AnalysisLimits::captures`].
    pub refused_snapshots: u64,
    /// @brief The layers whose code was executed.
    pub layers: Vec<LayerSummary>,
    /// @brief How execution went from one to another.
    pub transitions: Vec<Transition>,
    /// @brief Instructions executed.
    pub executed: u64,
    /// @brief Why the run is over, or `None` if the caller did not let it end.
    pub ending: Option<Ending<E>>,
}

impl<D: Decoder + Clone, S: System> Session<Loaded<D, S>> {
    /// @brief Starts an analysis.
    ///
    /// @param machine The program, before its first instruction. Everything that
    /// is mapped is its image. Its limit of pages needs room for the snapshots.
    ///
    /// @param system What answers its system calls.
    ///
    /// @param config How to analyse.
    ///
    /// @return The session.
    #[must_use]
    pub const fn new(machine: Machine<D>, system: S, config: Config) -> Self {
        Self {
            state: Loaded {
                machine,
                system,
                config,
            },
        }
    }

    /// @brief Gets ready to run. Nothing is executed yet.
    ///
    /// @return The session.
    #[must_use]
    pub fn start(self) -> Session<Running<D, S>> {
        let Loaded {
            machine,
            system,
            config,
        } = self.state;
        let tracker = Tracker::new(machine.space(), &config.limits).with_chosen(config.entry);
        Session {
            state: Running {
                start: machine.cpu().rip(),
                machine,
                system,
                config,
                tracker,
                snapshots: Vec::new(),
                captures: 0,
                refused: 0,
                floor: 0,
                deadline: None,
                ending: None,
            },
        }
    }
}

/// @brief Tells whether a branch says in its own bytes where it goes.
///
/// @param space The memory.
///
/// @param from Address of the branch.
///
/// @return `true` if it does.
fn is_direct(space: &AddressSpace, from: u64) -> bool {
    for address in (from..).take(15) {
        let mut code = [0];
        if space.peek(address, &mut code).is_err() {
            return false;
        }
        match code {
            // Prefixes.
            [0x26 | 0x2e | 0x36 | 0x3e | 0x64..=0x67 | 0xf2 | 0xf3 | 0x40..=0x4f] => {}
            // Everything else that is not direct is FF, C2 or C3.
            [code] => return !matches!(code, 0xff | 0xc2 | 0xc3),
        }
    }
    false
}

impl<D: Decoder + Clone, S: System> Running<D, S> {
    /// @brief Tells whether an arrival is a candidate.
    ///
    /// @param arrival The arrival.
    ///
    /// @return `true` if it comes from another layer, or is an indirect branch
    /// or a jump that goes far. A return to the instruction after a call that
    /// was executed is none.
    fn is_candidate(&mut self, arrival: &Arrival) -> bool {
        if self.config.entry == Some(arrival.address) {
            return true;
        }
        let space = self.machine.space();
        let kind = arrival.transfer.map(|transfer| transfer.kind);
        if kind == Some(TransferKind::Return) {
            return !self.tracker.return_to_call(space, arrival.address);
        }
        if arrival.layer != arrival.from {
            return true;
        }
        let Some(transfer) = arrival.transfer else {
            return false;
        };
        !is_direct(space, transfer.from)
            || (transfer.kind == TransferKind::Jump && transfer.to.abs_diff(transfer.from) >= FAR)
    }

    /// @brief Adds a candidate and takes its snapshot.
    ///
    /// @param arrival How execution arrived.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(AnalysisLimit)` There were too many.
    fn add(&mut self, arrival: &Arrival) -> Result<(), AnalysisLimit> {
        let (cpu, space) = (self.machine.cpu(), self.machine.space());
        let writer = self.tracker.writer(space, arrival.address, arrival.layer);
        let config = &self.config;
        let start = self.start;
        let id = self.tracker.add(
            arrival,
            self.machine.executed(),
            writer,
            config.limits.candidates,
            |candidate| {
                let scene = Scene {
                    candidate,
                    cpu,
                    space,
                    start,
                };
                let mut found: Vec<Signal> = Vec::new();
                for strategy in &config.strategies {
                    strategy.on_arrival(&scene, &mut found);
                }
                let evidence = config.weights.weigh(&found);
                let score = score(&evidence);
                (evidence, score)
            },
        )?;
        self.snapshots
            .retain(|snapshot| find(self.tracker.candidates(), snapshot.candidate).is_some());
        self.capture(id);
        Ok(())
    }

    /// @brief Takes a snapshot of the present, if the candidate is better than
    /// one of those that have one.
    ///
    /// @param id The number of the candidate.
    fn capture(&mut self, id: u16) {
        let candidates = self.tracker.candidates();
        let Some(new) = find(candidates, id) else {
            return;
        };
        let limits = &self.config.limits;
        if self.captures >= limits.captures {
            self.refused = self.refused.saturating_add(1);
            return;
        }
        if self.snapshots.len() >= limits.snapshots {
            match worst(&self.snapshots, candidates) {
                Some((index, rank)) if rank < new.rank() => {
                    self.snapshots.remove(index);
                }
                _ => return,
            }
        }
        self.captures = self.captures.saturating_add(1);
        self.snapshots.push(Snapshot {
            candidate: id,
            machine: self.machine.clone(),
            system: self.system.clone(),
            tracker: self.tracker.clone(),
        });
    }

    /// @brief Attends an instruction that the tracker cannot follow alone.
    ///
    /// @param address Its address.
    ///
    /// @param length Its size.
    ///
    /// @return Nothing. The machine can execute it.
    ///
    /// @retval `Err(Ending)` The analysis does not continue.
    fn attend(&mut self, address: u64, length: usize) -> Result<(), Ending<S::End>> {
        let mut arrived = false;
        loop {
            let visit = if arrived {
                self.tracker.commit(address, length)
            } else {
                self.tracker.visit(address, length)
            };
            let space = self.machine.space();
            match visit {
                Visit::Done => break,
                Visit::Returned => {}
                Visit::TooDeep => return Err(Ending::Limit(AnalysisLimit::Layers)),
                Visit::Unknown(unknown) => {
                    if self.tracker.resolve(space, unknown).is_err() {
                        self.make_room().map_err(Ending::Limit)?;
                    }
                }
                Visit::Full => self.make_room().map_err(Ending::Limit)?,
                Visit::Arrival(arrival) => {
                    arrived = true;
                    // An address that the analyst chose is always a candidate.
                    if self.config.entry != Some(arrival.address)
                        && self.system.is_hand_off(self.machine.cpu(), space)
                    {
                        let transfer = arrival.transfer;
                        return Err(Ending::HandOff { transfer });
                    }
                    if self.is_candidate(&arrival) {
                        self.add(&arrival).map_err(Ending::Limit)?;
                    }
                }
            }
        }
        let floor = self.tracker.floor();
        if floor != self.floor {
            self.floor = floor;
            let lookahead = self.config.limits.lookahead;
            self.deadline = (floor != 0).then(|| self.machine.executed().saturating_add(lookahead));
        }
        Ok(())
    }

    /// @brief Makes room in the shadow memory.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(AnalysisLimit::Shadow)` There is none to make.
    fn make_room(&mut self) -> Result<(), AnalysisLimit> {
        self.tracker
            .make_room(self.machine.space())
            .map_err(|_| AnalysisLimit::Shadow)
    }

    /// @brief Answers a system call, and records what it did.
    ///
    /// @param watcher Who looks at it.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(Ending)` The program does not continue.
    fn call<W: Watcher<S>>(&mut self, watcher: &mut W) -> Result<(), Ending<S::End>> {
        // The instruction has two bytes.
        let instruction = self.machine.cpu().rip().wrapping_sub(2);
        // A call that finds no memory cannot be made again, so there has to be
        // some before.
        while self.is_nearly_full() && self.drop_snapshot() {}
        let mut effects = Effects::default();
        let (cpu, space) = self.machine.parts_mut();
        watcher.calling(cpu, space, &mut self.system);
        let answer = self.system.call(cpu, space, &mut effects);
        watcher.called(cpu, &mut self.system, answer.is_break());
        self.tracker.forget();
        for (object, from) in effects.cut {
            self.tracker.kernel_resized(object, from);
        }
        for object in effects.mapped {
            self.tracker.kernel_mapped(object);
        }
        for (address, span) in effects.writes {
            if self
                .tracker
                .kernel_wrote(address, span, instruction)
                .is_err()
            {
                self.make_room().map_err(Ending::Limit)?;
            }
        }
        match answer {
            ControlFlow::Continue(()) => Ok(()),
            ControlFlow::Break(end) => Err(Ending::System(end)),
        }
    }

    /// @brief Tells whether less than a quarter of the memory is free.
    ///
    /// @return `true` if it is.
    fn is_nearly_full(&self) -> bool {
        let space = self.machine.space();
        let limit = space.limits().pages;
        limit.saturating_sub(space.pages_in_use()) < limit >> 2
    }

    /// @brief Drops the worst snapshot, to give its memory to the program.
    ///
    /// @return `false` if only the best one is left.
    fn drop_snapshot(&mut self) -> bool {
        if self.snapshots.len() < 2 {
            return false;
        }
        match worst(&self.snapshots, self.tracker.candidates()) {
            Some((index, _)) => {
                self.snapshots.remove(index);
                true
            }
            None => false,
        }
    }

    /// @brief Runs until something ends the run or the slice.
    ///
    /// @param\[in,out\] budget How long it can be.
    ///
    /// @param watcher Who looks at it.
    ///
    /// @return Why it returned.
    ///
    /// @retval `Err(Ending)` The run is over.
    fn advance<W: Watcher<S>>(
        &mut self,
        budget: &mut Budget,
        watcher: &mut W,
    ) -> Result<(), Ending<S::End>> {
        let before = self.machine.executed();
        loop {
            let executed = self.machine.executed();
            let spent = executed.saturating_sub(before);
            let slice = budget.slice.get().saturating_sub(spent);
            let Some(slice) = core::num::NonZeroU64::new(slice) else {
                return Ok(());
            };
            let ahead = self
                .deadline
                .map_or(u64::MAX, |deadline| deadline.saturating_sub(executed));
            if ahead == 0 {
                return Err(Ending::Lookahead);
            }
            let mut part = Budget {
                instructions: budget.instructions.min(ahead),
                slice,
            };
            let mut both = Both::new(&mut self.tracker, watcher);
            let exit = self.machine.run(&mut part, &mut both);
            let (stop, look) = both.take();
            let spent = self.machine.executed().saturating_sub(executed);
            budget.instructions = budget.instructions.saturating_sub(spent);
            if let Some(look) = look {
                watcher.stopped(look, self.machine.cpu(), self.machine.space());
            }
            match exit {
                Exit::Hook(_) => match stop {
                    Some(Stop::Visit { address, length }) => {
                        self.attend(address, length)?;
                    }
                    Some(Stop::Full) => self.make_room().map_err(Ending::Limit)?,
                    None => {}
                },
                Exit::Syscall => self.call(watcher)?,
                Exit::Slice => return Ok(()),
                Exit::Exception(exception) => {
                    let end = self.system.end_of(&exception, self.machine.cpu());
                    return Err(end.map_or(Ending::Exception(exception), Ending::System));
                }
                Exit::Unsupported { length, mnemonic } => {
                    return Err(Ending::Unsupported { length, mnemonic });
                }
                Exit::Limit(Exhausted::Instructions) if budget.instructions != 0 => {
                    // The end of the lookahead, unless it is the slice too.
                }
                Exit::Limit(Exhausted::Memory(_)) if self.drop_snapshot() => {}
                Exit::Limit(exhausted) => return Err(Ending::Exhausted(exhausted)),
            }
        }
    }
}

/// @brief Adds the weights of the evidence.
///
/// @param evidence The evidence.
///
/// @return The sum.
fn score(evidence: &[Evidence]) -> i32 {
    evidence
        .iter()
        .fold(0, |sum: i32, evidence| sum.saturating_add(evidence.weight))
}

/// @brief Finds a candidate by its number.
///
/// @param candidates The candidates, in order.
///
/// @param id The number.
///
/// @return The candidate, or `None` if it was dropped.
fn find(candidates: &[Candidate], id: u16) -> Option<&Candidate> {
    let index = candidates
        .binary_search_by_key(&id, |candidate| candidate.id)
        .ok()?;
    candidates.get(index)
}

/// @brief Finds the snapshot that matters the least.
///
/// @param snapshots The snapshots.
///
/// @param candidates The candidates.
///
/// @return Its position and the rank of its candidate, or `None` if there are
/// no snapshots.
fn worst<D, S>(snapshots: &[Snapshot<D, S>], candidates: &[Candidate]) -> Option<(usize, Rank)> {
    snapshots
        .iter()
        .enumerate()
        .filter_map(|(index, snapshot)| Some((index, find(candidates, snapshot.candidate)?.rank())))
        .min_by_key(|(_, rank)| *rank)
}

/// @brief What [`Session::conclude`] returns: the report, and the session at the
/// best candidate if there is one.
pub type Conclusion<D, S, E> = (Report<E>, Option<Session<AtEntry<D, S>>>);

impl<D: Decoder + Clone, S: System> Session<Running<D, S>> {
    /// @brief Runs the program.
    ///
    /// @param\[in,out\] budget How long it can run. The instructions are taken
    /// away from it.
    ///
    /// @return Why it returned. Once it is over, it stays over.
    pub fn run(&mut self, budget: &mut Budget) -> Pause {
        self.run_with(budget, &mut ())
    }

    /// @brief Runs the program while somebody looks at it. What is found is the
    /// same as with [`run`](Self::run).
    ///
    /// @param\[in,out\] budget How long it can run. The instructions are taken
    /// away from it.
    ///
    /// @param watcher Who looks at it.
    ///
    /// @return Why it returned. Once it is over, it stays over.
    pub fn run_with<W: Watcher<S>>(&mut self, budget: &mut Budget, watcher: &mut W) -> Pause {
        if self.state.ending.is_none() {
            self.state.ending = self.state.advance(budget, watcher).err();
        }
        if self.state.ending.is_some() {
            Pause::Over
        } else {
            Pause::Slice
        }
    }

    /// @brief Gives the program as it is now.
    ///
    /// @return The processor and the memory.
    #[must_use]
    pub const fn machine(&self) -> &Machine<D> {
        &self.state.machine
    }

    /// @brief Gives the system as it is now.
    ///
    /// @return The system.
    #[must_use]
    pub const fn system(&self) -> &S {
        &self.state.system
    }

    /// @brief Gives the moment in which the program was about to start a dynamic
    /// linker.
    ///
    /// @return The session at that moment, or `None` if the run did not end with
    /// [`Ending::HandOff`]. RIP is the start of the dynamic linker and not of
    /// the program.
    #[must_use]
    pub fn hand_off(&self) -> Option<Session<AtEntry<D, S>>> {
        let Running {
            machine,
            system,
            config,
            tracker,
            start,
            ending: Some(Ending::HandOff { transfer }),
            ..
        } = &self.state
        else {
            return None;
        };
        Some(Session {
            state: AtEntry {
                snapshot: Snapshot {
                    // It is none of them.
                    candidate: 0,
                    machine: machine.clone(),
                    system: system.clone(),
                    tracker: tracker.clone(),
                },
                transfer: *transfer,
                start: *start,
                limit: config.limits.dump_bytes,
            },
        })
    }

    /// @brief Decides where the program starts, and goes back to that moment.
    ///
    /// It can be called before the run is over, for example because time is. The
    /// last transition does not count as evidence then, unless it was long ago.
    ///
    /// @return The report, and the session at the best candidate. There is one
    /// also if the verdict is inconclusive, as long as its snapshot was kept.
    #[must_use]
    pub fn conclude(self) -> Conclusion<D, S, S::End> {
        let Running {
            machine,
            config,
            tracker,
            snapshots,
            refused,
            start,
            ending,
            ..
        } = self.state;
        let original = tracker.candidates();
        let trace = Trace {
            candidates: original,
            executed: machine.executed(),
            complete: matches!(ending, Some(Ending::System(_) | Ending::Lookahead)),
        };
        let mut candidates = original.to_vec();
        for candidate in &mut candidates {
            let mut found: Vec<Signal> = Vec::new();
            for strategy in &config.strategies {
                strategy.in_hindsight(candidate, &trace, &mut found);
            }
            candidate.evidence.extend(config.weights.weigh(&found));
            candidate.score = score(&candidate.evidence);
            candidate.snapshot = snapshots
                .iter()
                .any(|snapshot| snapshot.candidate == candidate.id);
        }
        let verdict = decide(&mut candidates);
        let best = verdict.candidate().and_then(|id| find(&candidates, id));
        let packer_type = best.map(|best| classify(best, &tracker));
        let transfer = best.and_then(|best| best.transfer);
        let entry = snapshots
            .into_iter()
            .find(|snapshot| Some(snapshot.candidate) == verdict.candidate())
            .map(|snapshot| Session {
                state: AtEntry {
                    snapshot,
                    transfer,
                    start,
                    limit: config.limits.dump_bytes,
                },
            });
        let report = Report {
            verdict,
            packer_type,
            candidates,
            dropped_candidates: tracker.dropped(),
            refused_snapshots: refused,
            layers: tracker.layers(),
            transitions: tracker.transitions(),
            executed: machine.executed(),
            ending,
        };
        (report, entry)
    }
}

impl<D, S> Session<AtEntry<D, S>> {
    /// @brief Gives the program at that moment. The instruction at RIP is the
    /// first one of the program, and has not been executed.
    ///
    /// @return The processor and the memory.
    #[must_use]
    pub const fn machine(&self) -> &Machine<D> {
        &self.state.snapshot.machine
    }

    /// @brief Gives the system at that moment.
    ///
    /// @return The system.
    #[must_use]
    pub const fn system(&self) -> &S {
        &self.state.snapshot.system
    }

    /// @brief Copies the memory.
    ///
    /// @return The session with the copy.
    ///
    /// @retval `Err(DumpTooLarge)` It has more bytes than
    /// [`AnalysisLimits::dump_bytes`].
    pub fn dump(&self) -> Result<Session<Dumped>, DumpTooLarge> {
        let AtEntry {
            snapshot,
            transfer,
            start: origin,
            limit,
        } = &self.state;
        let space = snapshot.machine.space();
        let trampoline = transfer.and_then(|transfer| {
            let (start, end) = snapshot.tracker.executed_around(space, transfer.from);
            (start != end).then_some(start..end)
        });
        let dump = Dump::new(snapshot.machine.cpu(), space, *origin, trampoline, *limit)?;
        Ok(Session {
            state: Dumped { dump },
        })
    }
}

impl Session<Dumped> {
    /// @brief Gives the copy.
    ///
    /// @return The registers and the memory.
    #[must_use]
    pub const fn dump(&self) -> &Dump {
        &self.state.dump
    }

    /// @brief Rebuilds the program.
    ///
    /// @param rebuilder How.
    ///
    /// @return What the rebuilder makes.
    ///
    /// @retval `Err(_)` The rebuilder could not.
    pub fn rebuild<R: Rebuilder>(&self, rebuilder: &R) -> Result<R::Output, R::Error> {
        rebuilder.rebuild(&self.state.dump)
    }
}
