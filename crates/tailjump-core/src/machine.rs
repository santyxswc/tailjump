/*
 * @file machine.rs
 * @brief The machine: a processor, its memory, and the loop that runs them.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The machine: a processor, its memory, and the loop that runs them.
//!
//! [`Machine::run`] executes until something needs attention, and returns the
//! reason as an [`Exit`]. Whoever owns the machine decides what to do about it
//! and calls again. While the machine runs, [`Hooks`] can observe it, and [`Both`]
//! joins two of them.
//!
//! ```
//! use tailjump_core::exec::Exception;
//! use tailjump_core::inst::Decoder;
//! use tailjump_core::machine::{Budget, Exhausted, Exit, Machine};
//!
//! /// How a run ended.
//! enum Outcome {
//!     Killed(Exception),
//!     Unsupported(String),
//!     Limit(Exhausted),
//!     TimedOut,
//! }
//!
//! fn analyze<D: Decoder>(
//!     machine: &mut Machine<D>,
//!     budget: &mut Budget,
//!     mut kernel: impl FnMut(&mut Machine<D>),
//!     expired: impl Fn() -> bool,
//! ) -> Outcome {
//!     loop {
//!         match machine.run(budget, &mut ()) {
//!             Exit::Syscall => kernel(machine),
//!             Exit::Exception(exception) => return Outcome::Killed(exception),
//!             Exit::Unsupported { mnemonic, .. } => return Outcome::Unsupported(mnemonic),
//!             Exit::Limit(limit) => return Outcome::Limit(limit),
//!             Exit::Slice if expired() => return Outcome::TimedOut,
//!             Exit::Slice => {}
//!             Exit::Hook(never) => match never {},
//!         }
//!     }
//! }
//! ```
//!
//! # Snapshots
//!
//! Cloning a [`Machine`] is a snapshot of the processor, the memory and the
//! counter. The clone continues exactly as the original would, events included.
//! Its cost is the one of cloning the [`AddressSpace`].
//!
//! # Determinism
//!
//! The state after a number of instructions, and the events on the way, depend
//! only on the state at the start. They do not depend on how the run was cut
//! into slices, on whether there are hooks, or on the cache.
//!
//! [`AddressSpace`]: crate::mem::AddressSpace

mod both;
mod cache;
mod exit;
mod hooks;

use core::fmt;
use core::ops::ControlFlow;

pub use both::{Both, Stopped};
pub use exit::{Budget, Exhausted, Exit};
pub use hooks::{After, Before, Events, Hooks, Transfer, TransferKind, Write};

use crate::cpu::Cpu;
use crate::exec::{self, Step};
use crate::inst::{Decoder, Mnemonic};
use crate::mem::AddressSpace;
use cache::Cache;

/// @brief What was left for the next run.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pending {
    /// @brief Nothing.
    Nothing,
    /// @brief An instruction that was announced and has not been executed.
    Announced(Before),
    /// @brief A system call that was executed and has not been returned, because
    /// a hook asked to stop at it.
    Syscall,
}

/// @brief The work that a machine did because it could not reuse what it already
/// knew.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Effort {
    /// @brief Instructions that were decoded. The others were in the cache.
    pub decoded: u64,
    /// @brief Accesses to memory that searched for their page. The others found
    /// it among those that were just used.
    pub searched: u64,
}

/// @brief A processor, its memory, and how much they have executed.
///
/// See the [module](self) for the whole picture.
#[derive(Clone)]
pub struct Machine<D> {
    /// @brief The processor.
    cpu: Cpu,
    /// @brief The memory.
    space: AddressSpace,
    /// @brief What reads the instructions.
    decoder: D,
    /// @brief The instructions that it already read.
    cache: Cache,
    /// @brief Instructions decoded.
    decoded: u64,
    /// @brief Instructions executed.
    executed: u64,
    /// @brief What the last run left.
    pending: Pending,
}

impl<D> fmt::Debug for Machine<D> {
    /// @brief Writes the processor, the shape of the memory and the counter.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Machine")
            .field("cpu", &self.cpu)
            .field("space", &self.space)
            .field("executed", &self.executed)
            .finish_non_exhaustive()
    }
}

impl<D> Machine<D> {
    /// @brief How many decoded instructions a new machine keeps.
    pub const DEFAULT_CACHE: usize = 4096;

    /// @brief Makes a machine that has executed nothing.
    ///
    /// @param cpu The processor.
    ///
    /// @param space The memory.
    ///
    /// @param decoder What reads the instructions. It can be a reference.
    ///
    /// @return The machine.
    #[must_use]
    pub fn new(cpu: Cpu, space: AddressSpace, decoder: D) -> Self {
        Self {
            cpu,
            space,
            decoder,
            cache: Cache::new(Self::DEFAULT_CACHE),
            executed: 0,
            decoded: 0,
            pending: Pending::Nothing,
        }
    }

    /// @brief Changes how many decoded instructions are kept. It changes how
    /// long a run takes, and nothing else.
    ///
    /// @param instructions How many. It is rounded up to a power of two, and
    /// 65536 is the most. Zero turns the cache off. Each one takes less than 200
    /// bytes, for all of them at once when the machine runs.
    pub fn set_cache(&mut self, instructions: usize) {
        self.cache = Cache::new(instructions);
    }

    /// @brief Gives the processor.
    ///
    /// @return The processor.
    #[must_use]
    pub const fn cpu(&self) -> &Cpu {
        &self.cpu
    }

    /// @brief Gives the processor to change it.
    ///
    /// @return The processor.
    pub const fn cpu_mut(&mut self) -> &mut Cpu {
        &mut self.cpu
    }

    /// @brief Gives the memory.
    ///
    /// @return The memory.
    #[must_use]
    pub const fn space(&self) -> &AddressSpace {
        &self.space
    }

    /// @brief Gives the memory to change it, or to replace it.
    ///
    /// @return The memory.
    ///
    /// @note The decoded instructions are forgotten, because the caller can put
    /// a snapshot in its place.
    pub const fn space_mut(&mut self) -> &mut AddressSpace {
        self.parts_mut().1
    }

    /// @brief Gives the processor and the memory at once, for a system call that
    /// changes both. The note of [`Machine::space_mut`] applies.
    ///
    /// @return The processor and the memory.
    pub const fn parts_mut(&mut self) -> (&mut Cpu, &mut AddressSpace) {
        self.cache.clear();
        (&mut self.cpu, &mut self.space)
    }

    /// @brief Counts the instructions executed since the machine was made. Each
    /// iteration of a repeated string instruction is one, and an instruction
    /// that failed is none.
    ///
    /// @return The count. It belongs to the state: a clone starts from it.
    #[must_use]
    pub const fn executed(&self) -> u64 {
        self.executed
    }

    /// @brief Counts the work that the machine did not save.
    ///
    /// The same program gives the same counts on any computer, so they tell
    /// whether something got slower without measuring time.
    ///
    /// @return The counts. A clone starts from them.
    #[must_use]
    pub const fn effort(&self) -> Effort {
        Effort {
            decoded: self.decoded,
            searched: self.space.searches(),
        }
    }
}

/// @brief Keeps the first answer that asks for a stop.
///
/// @param\[in,out\] stop The answer that is kept.
///
/// @param answer What a hook just answered.
fn keep<S>(stop: &mut Option<S>, answer: ControlFlow<S>) {
    if let ControlFlow::Break(said) = answer {
        stop.get_or_insert(said);
    }
}

impl<D: Decoder> Machine<D> {
    /// @brief Executes until something needs attention.
    ///
    /// @param\[in,out\] budget How long the run can be. The instructions that
    /// were executed are taken away from it.
    ///
    /// @param hooks Who observes. `&mut ()` is nobody, and costs nothing.
    ///
    /// @return The reason. If the budget and the slice end at once, it is the
    /// budget.
    ///
    /// @post Nothing is borrowed and no instruction is half done. The machine
    /// can be inspected, changed, cloned or run again.
    pub fn run<H: Hooks>(&mut self, budget: &mut Budget, hooks: &mut H) -> Exit<H::Stop> {
        if self.pending == Pending::Syscall {
            self.pending = Pending::Nothing;
            return Exit::Syscall;
        }
        let start = self.executed;
        // The counter cannot go past its end either.
        let last = start.saturating_add(budget.instructions);
        let end = last.min(start.saturating_add(budget.slice.get()));
        let exit = loop {
            if self.executed >= end {
                break if end == last {
                    Exit::Limit(Exhausted::Instructions)
                } else {
                    Exit::Slice
                };
            }
            if let ControlFlow::Break(exit) = self.advance(hooks) {
                break exit;
            }
        };
        let spent = self.executed.saturating_sub(start);
        budget.instructions = budget.instructions.saturating_sub(spent);
        exit
    }

    /// @brief Executes one instruction, or one iteration of it.
    ///
    /// @param hooks Who observes.
    ///
    /// @return The reason to return, if there is one.
    fn advance<H: Hooks>(&mut self, hooks: &mut H) -> ControlFlow<Exit<H::Stop>> {
        let address = self.cpu.rip();
        let decoded;
        let inst = if let Some(inst) = self.cache.find(address, &mut self.space) {
            inst
        } else {
            decoded = match exec::fetch(&self.cpu, &self.space, &self.decoder) {
                Ok(inst) => inst,
                Err(error) => return ControlFlow::Break(error.into()),
            };
            self.decoded = self.decoded.saturating_add(1);
            self.cache.store(address, &mut self.space, decoded);
            &decoded
        };
        if H::EVENTS.contains(Events::BEFORE) {
            let event = Before {
                address,
                inst: *inst,
            };
            // It is noted only when the run stops here, because this is done
            // for every instruction and the event is not small.
            if (matches!(self.pending, Pending::Nothing)
                || self.pending != Pending::Announced(event))
                && let ControlFlow::Break(stop) = hooks.before(&event)
            {
                self.pending = Pending::Announced(event);
                return ControlFlow::Break(Exit::Hook(stop));
            }
        }
        let mut write = None;
        let wanted = H::EVENTS.contains(Events::WRITE).then_some(&mut write);
        let effect = match exec::perform(&mut self.cpu, &mut self.space, inst, wanted) {
            Ok(effect) => effect,
            Err(error) => {
                if H::EVENTS.contains(Events::BEFORE) {
                    let inst = *inst;
                    self.pending = Pending::Announced(Before { address, inst });
                }
                return ControlFlow::Break(error.into());
            }
        };
        self.pending = Pending::Nothing;
        self.executed = self.executed.saturating_add(1);

        let mut stop = None;
        if let Some(event) = write {
            keep(&mut stop, hooks.write(&event));
        }
        if H::EVENTS.contains(Events::TRANSFER) && effect.jumped {
            let event = Transfer {
                from: address,
                length: inst.length(),
                to: self.cpu.rip(),
                kind: match inst.mnemonic() {
                    Mnemonic::Call => TransferKind::Call,
                    Mnemonic::Ret => TransferKind::Return,
                    Mnemonic::Jcc(_) => TransferKind::Conditional,
                    _ => TransferKind::Jump,
                },
            };
            keep(&mut stop, hooks.transfer(&event));
        }
        if H::EVENTS.contains(Events::AFTER) {
            let event = After {
                address,
                inst: *inst,
                step: effect.step,
            };
            keep(&mut stop, hooks.after(&event));
        }
        match (stop, effect.step) {
            (Some(stop), _) => {
                if effect.step == Step::Syscall {
                    self.pending = Pending::Syscall;
                }
                ControlFlow::Break(Exit::Hook(stop))
            }
            (None, Step::Syscall) => ControlFlow::Break(Exit::Syscall),
            (None, Step::Finished | Step::Repeating) => ControlFlow::Continue(()),
        }
    }
}
