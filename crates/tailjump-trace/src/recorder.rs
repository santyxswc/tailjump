/*
 * @file recorder.rs
 * @brief Makes a trace and the coverage from the events of a machine.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief Makes a trace and the coverage from the events of a machine.

use core::fmt;
use core::marker::PhantomData;
use core::ops::ControlFlow;

use tailjump_core::cpu::Cpu;
use tailjump_core::exec::Step;
use tailjump_core::machine::{After, Before, Events, Hooks, Transfer, Write};
use tailjump_core::mem::AddressSpace;

use crate::coverage::Coverage;
use crate::record::{Block, Code, Detail, End, Instruction, Leave, Record, Registers, Span};
use crate::writer::{Sink, Writer, Written};

/// @brief How much a [`Recorder`] observes. It is a type, so that a machine has
/// no code for what is not observed.
pub trait Level {
    /// @brief The events that are needed.
    const EVENTS: Events;
}

/// @brief Observes no instruction. It is enough for [`Detail::Calls`].
#[derive(Debug, Clone, Copy)]
pub struct Quiet;

impl Level for Quiet {
    const EVENTS: Events = Events::NONE;
}

/// @brief Observes the branches. It is enough for the coverage and for
/// [`Detail::Blocks`].
#[derive(Debug, Clone, Copy)]
pub struct Branches;

impl Level for Branches {
    const EVENTS: Events = Events::TRANSFER;
}

/// @brief Observes everything, for [`Detail::Instructions`]. The machine stops
/// before each instruction.
#[derive(Debug, Clone, Copy)]
pub struct Everything;

impl Level for Everything {
    const EVENTS: Events = Events::ALL;
}

/// @brief The machine has to be looked at: call [`Recorder::look`] and run it
/// again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Look;

/// @brief Observes a run, and writes its trace.
///
/// It is given to [`Machine::run`](tailjump_core::machine::Machine::run) as its
/// hooks. Whoever runs the machine has to tell it the rest, in the order in
/// which it happens:
///
/// * [`look`](Self::look) when the run stops for it;
/// * [`leave`](Self::leave) before a system call, and [`resume`](Self::resume)
///   after it;
/// * [`record`](Self::record) for what the events do not say;
/// * [`finish`](Self::finish) at the end.
///
/// ```
/// use tailjump_core::cpu::Cpu;
/// use tailjump_trace::{Branches, Coverage, End, Recorder};
///
/// // Without a trace, it only collects the coverage.
/// let recorder = Recorder::<Vec<u8>, Branches>::new(None, Coverage::default(), 0x40_1000);
/// let end = End { outcome: "exited".into(), code: Some(0), limit: None, instructions: Some(0) };
/// let finished = recorder.finish(&Cpu::new(), end);
/// assert_eq!(finished.coverage.blocks().count(), 0);
/// assert!(finished.trace.is_none());
/// ```
pub struct Recorder<S: Sink, L> {
    /// @brief The trace, if there is one.
    writer: Option<Writer<S>>,
    /// @brief How much it has.
    detail: Detail,
    /// @brief The code that was executed.
    coverage: Coverage,
    /// @brief Address of the first instruction of the current block.
    block: u64,
    /// @brief A block that ended, whose last instruction is not written yet.
    ended: Option<Block>,
    /// @brief The instruction that was announced last. It has made no iteration
    /// until it is executed.
    current: Option<Instruction>,
    /// @brief The registers that it found.
    registers: Registers,
    /// @brief Address and size of the one that the machine has to be looked at
    /// for.
    announced: (u64, u8),
    /// @brief Whether the current one has more iterations to do.
    repeating: bool,
    /// @brief How much is observed.
    level: PhantomData<L>,
}

impl<S: Sink, L> fmt::Debug for Recorder<S, L> {
    /// @brief Writes how much it records.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Recorder")
            .field("trace", &self.writer.is_some())
            .field("detail", &self.detail)
            .finish_non_exhaustive()
    }
}

/// @brief What a [`Recorder`] made.
#[derive(Debug)]
pub struct Finished<S: Sink> {
    /// @brief What was written and where, or why the sink failed. `None` if
    /// there was no trace.
    pub trace: Option<Result<(Written, S), S::Error>>,
    /// @brief The code that was executed.
    pub coverage: Coverage,
}

impl<S: Sink, L: Level> Recorder<S, L> {
    /// @brief Gets ready to observe.
    ///
    /// @param trace Where the trace goes and how much it has. It has less if the
    /// level does not observe enough.
    ///
    /// @param coverage Where the program is.
    ///
    /// @param entry Address of the first instruction.
    ///
    /// @return The recorder.
    pub fn new(trace: Option<(Writer<S>, Detail)>, coverage: Coverage, entry: u64) -> Self {
        let (writer, detail) = match trace {
            Some((writer, detail)) => (Some(writer), detail),
            None => (None, Detail::Calls),
        };
        Self {
            writer,
            detail,
            coverage,
            block: entry,
            ended: None,
            current: None,
            registers: Registers::default(),
            announced: (0, 0),
            repeating: false,
            level: PhantomData,
        }
    }

    /// @brief Gives the coverage, to say that the mappings change.
    ///
    /// @return The coverage.
    pub const fn coverage_mut(&mut self) -> &mut Coverage {
        &mut self.coverage
    }

    /// @brief Tells whether there is a trace that is not full.
    ///
    /// @return `true` if [`Recorder::record`] would write something.
    #[must_use]
    pub fn is_tracing(&self) -> bool {
        self.writer.as_ref().is_some_and(Writer::is_open)
    }

    /// @brief Tells whether each instruction is written.
    ///
    /// @return `true` if it is.
    fn is_full(&self) -> bool {
        self.detail == Detail::Instructions && self.is_tracing()
    }

    /// @brief Writes a record in the trace, if there is one.
    ///
    /// @param record The record.
    pub fn record(&mut self, record: &Record) {
        if let Some(writer) = &mut self.writer {
            writer.record(record);
        }
    }

    /// @brief Looks at the machine before an instruction, after the hooks asked
    /// for it.
    ///
    /// @param cpu The registers.
    ///
    /// @param space The memory.
    pub fn look(&mut self, cpu: &Cpu, space: &AddressSpace) {
        self.settle(cpu);
        let (address, length) = self.announced;
        let mut bytes = [0; 15];
        let bytes = bytes.get_mut(..length.into()).unwrap_or_default();
        // It was just read from there, so there is no error.
        let read = space.peek(address, bytes);
        let code = read.ok().and_then(|()| Code::new(bytes));
        self.registers = Registers::of(cpu);
        self.current = Some(Instruction {
            address,
            code: code.unwrap_or_default(),
            times: 0,
            registers: Registers::default(),
            write: None,
        });
    }

    /// @brief Writes the current instruction if it was executed, and the block
    /// that ended with it.
    ///
    /// @param cpu The registers that it left.
    fn settle(&mut self, cpu: &Cpu) {
        self.repeating = false;
        if let Some(mut done) = self.current.take()
            && done.times > 0
        {
            done.registers = Registers::of(cpu).changed_since(&self.registers);
            self.record(&Record::Instruction(done));
        }
        if let Some(block) = self.ended.take() {
            self.record(&Record::Block(block));
        }
    }

    /// @brief Ends the current block.
    ///
    /// @param end Address after its last instruction.
    ///
    /// @param exit What ended it.
    ///
    /// @param to Where the branch goes.
    fn end_block(&mut self, end: u64, exit: Leave, to: Option<u64>) {
        let address = self.block;
        let size = end.saturating_sub(address);
        if size == 0 || !self.coverage.add(address, size) || self.detail < Detail::Blocks {
            return;
        }
        let block = Block {
            address,
            size,
            exit,
            to,
        };
        if self.is_full() {
            self.ended = Some(block);
        } else {
            self.record(&Record::Block(block));
        }
    }

    /// @brief Says that the program made a system call, before it is answered.
    ///
    /// @param cpu The registers. RIP is after the instruction.
    pub fn leave(&mut self, cpu: &Cpu) {
        if L::EVENTS.contains(Events::TRANSFER) {
            self.end_block(cpu.rip(), Leave::SystemCall, None);
        }
        self.settle(cpu);
    }

    /// @brief Says that the system call was answered.
    ///
    /// @param cpu The registers. The program goes on at RIP.
    pub const fn resume(&mut self, cpu: &Cpu) {
        self.block = cpu.rip();
    }

    /// @brief Writes what is pending, because the run is over. After it there
    /// can be a record that says why.
    ///
    /// @param cpu The registers. The instruction at RIP was not executed.
    pub fn stop(&mut self, cpu: &Cpu) {
        if L::EVENTS.contains(Events::TRANSFER) {
            self.end_block(cpu.rip(), Leave::End, None);
        }
        self.block = cpu.rip();
        self.settle(cpu);
    }

    /// @brief Ends the observation.
    ///
    /// @param cpu The registers. The instruction at RIP was not executed.
    ///
    /// @param end How the run ended.
    ///
    /// @return The trace and the coverage.
    pub fn finish(mut self, cpu: &Cpu, end: End) -> Finished<S> {
        self.stop(cpu);
        Finished {
            trace: self.writer.map(|writer| writer.finish(end)),
            coverage: self.coverage,
        }
    }
}

impl<S: Sink, L: Level> Hooks for Recorder<S, L> {
    type Stop = Look;
    const EVENTS: Events = L::EVENTS;

    /// @brief Asks for a look at the machine, if the instruction is written. An
    /// iteration of the one before is a part of it.
    ///
    /// @param event Which one.
    ///
    /// @return Whether to continue.
    fn before(&mut self, event: &Before) -> ControlFlow<Look> {
        if self.repeating || !self.is_full() {
            return ControlFlow::Continue(());
        }
        self.announced = (event.address, event.inst.length());
        ControlFlow::Break(Look)
    }

    /// @brief Adds the bytes to those that the instruction wrote.
    ///
    /// @param event Where.
    ///
    /// @return Always to continue.
    fn write(&mut self, event: &Write) -> ControlFlow<Look> {
        if let Some(current) = &mut self.current {
            let length = u64::from(event.length);
            let span = current.write.get_or_insert(Span {
                address: event.address,
                length: 0,
            });
            // The iterations of a string instruction are next to each other, in
            // the order of the addresses or in the opposite one.
            span.address = span.address.min(event.address);
            span.length = span.length.saturating_add(length);
        }
        ControlFlow::Continue(())
    }

    /// @brief Ends the block.
    ///
    /// @param event From where to where.
    ///
    /// @return Always to continue.
    fn transfer(&mut self, event: &Transfer) -> ControlFlow<Look> {
        let end = event.from.saturating_add(event.length.into());
        self.end_block(end, Leave::Transfer(event.kind), Some(event.to));
        self.block = event.to;
        ControlFlow::Continue(())
    }

    /// @brief Counts the iteration.
    ///
    /// @param event Which one.
    ///
    /// @return Always to continue.
    fn after(&mut self, event: &After) -> ControlFlow<Look> {
        if let Some(current) = &mut self.current {
            current.times = current.times.saturating_add(1);
            self.repeating = event.step == Step::Repeating;
        }
        ControlFlow::Continue(())
    }
}
