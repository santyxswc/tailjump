/*
 * @file hooks.rs
 * @brief The events of a run, and the trait of whoever observes them.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The events of a run, and the trait of whoever observes them.

use core::convert::Infallible;
use core::ops::ControlFlow;

use crate::exec::Step;
use crate::inst::Inst;
use crate::mem::PageSpan;

/// @brief A set of events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Events(u8);

impl Events {
    /// @brief No event.
    pub const NONE: Self = Self(0);
    /// @brief [`Hooks::before`].
    pub const BEFORE: Self = Self(1);
    /// @brief [`Hooks::write`].
    pub const WRITE: Self = Self(1 << 1);
    /// @brief [`Hooks::transfer`].
    pub const TRANSFER: Self = Self(1 << 2);
    /// @brief [`Hooks::after`].
    pub const AFTER: Self = Self(1 << 3);
    /// @brief Every event.
    pub const ALL: Self = Self::BEFORE
        .union(Self::WRITE)
        .union(Self::TRANSFER)
        .union(Self::AFTER);

    /// @brief Joins two sets.
    ///
    /// @param other The other set.
    ///
    /// @return The events that are in either.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// @brief Tells whether every event of another set is in this one.
    ///
    /// @param other The other set.
    ///
    /// @return `true` if none is missing.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

/// @brief An instruction is about to be executed, or one iteration of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Before {
    /// @brief Address of the instruction.
    pub address: u64,
    /// @brief The instruction.
    pub inst: Inst,
}

/// @brief An instruction wrote to memory. None writes more than once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Write {
    /// @brief Address of the instruction.
    pub instruction: u64,
    /// @brief Address of the first byte written.
    pub address: u64,
    /// @brief Number of bytes, from 1 to 16.
    pub length: u8,
    /// @brief The pages that were reached, in order. The second one is there
    /// only if the write crosses into another page.
    pub spans: [Option<PageSpan>; 2],
}

/// @brief What made execution go somewhere else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransferKind {
    /// @brief `jmp`.
    Jump,
    /// @brief `call`.
    Call,
    /// @brief `ret`.
    Return,
    /// @brief `jcc`, with a condition that holds.
    Conditional,
}

/// @brief A branch was taken.
///
/// A system call is not one: the program continues at the next instruction
/// unless the kernel decides something else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Transfer {
    /// @brief Address of the branch.
    pub from: u64,
    /// @brief Size of the branch in bytes. What was executed in a row ends
    /// where it does.
    pub length: u8,
    /// @brief Address of the instruction that comes now. Nothing says yet that
    /// it can be executed.
    pub to: u64,
    /// @brief What kind of branch it was.
    pub kind: TransferKind,
}

/// @brief An instruction was executed, or one iteration of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct After {
    /// @brief Address of the instruction.
    pub address: u64,
    /// @brief The instruction.
    pub inst: Inst,
    /// @brief What it left to do.
    pub step: Step,
}

/// @brief Observes a run.
///
/// There is a method for each event, called when it happens. It receives a
/// description and never the machine, so it cannot change it. It answers
/// whether to continue. To look at the machine, stop: [`Machine::run`] then
/// returns [`Exit::Hook`] with what the hook said, and continues when it is
/// called again.
///
/// # Order
///
/// The events of an instruction come in the order of the methods: `before`,
/// `write`, `transfer`, `after`. An iteration of a repeated string instruction
/// counts as an instruction. One that fails has `before` and nothing else, and
/// one that cannot be fetched or decoded has nothing.
///
/// # When a stop takes effect
///
/// * From `before`, at once. The instruction has not been executed. When the
///   run continues it is executed without being announced again, unless in the
///   meantime another instruction took its place or was executed.
/// * From the others, once the instruction is complete and its other events have
///   been delivered. If several ask for a stop, the exit has the first answer.
///
/// ```
/// use core::ops::ControlFlow;
/// use tailjump_core::machine::{Events, Hooks, Transfer};
///
/// /// Stops when execution goes to a range of addresses.
/// struct Watch(core::ops::Range<u64>);
///
/// impl Hooks for Watch {
///     type Stop = Transfer;
///     const EVENTS: Events = Events::TRANSFER;
///
///     fn transfer(&mut self, event: &Transfer) -> ControlFlow<Transfer> {
///         if self.0.contains(&event.to) {
///             return ControlFlow::Break(*event);
///         }
///         ControlFlow::Continue(())
///     }
/// }
/// ```
///
/// [`Machine::run`]: super::Machine::run
/// [`Exit::Hook`]: super::Exit::Hook
pub trait Hooks {
    /// @brief What a hook says when it asks for a stop.
    type Stop;

    /// @brief The events that are wanted. The code that would produce the
    /// others is not even compiled, and their methods are never called.
    const EVENTS: Events = Events::ALL;

    /// @brief An instruction is about to be executed.
    ///
    /// @param event Which one.
    ///
    /// @return Whether to continue.
    fn before(&mut self, event: &Before) -> ControlFlow<Self::Stop> {
        let _ = event;
        ControlFlow::Continue(())
    }

    /// @brief An instruction wrote to memory.
    ///
    /// @param event Where.
    ///
    /// @return Whether to continue.
    fn write(&mut self, event: &Write) -> ControlFlow<Self::Stop> {
        let _ = event;
        ControlFlow::Continue(())
    }

    /// @brief A branch was taken.
    ///
    /// @param event From where to where.
    ///
    /// @return Whether to continue.
    fn transfer(&mut self, event: &Transfer) -> ControlFlow<Self::Stop> {
        let _ = event;
        ControlFlow::Continue(())
    }

    /// @brief An instruction was executed.
    ///
    /// @param event Which one.
    ///
    /// @return Whether to continue.
    fn after(&mut self, event: &After) -> ControlFlow<Self::Stop> {
        let _ = event;
        ControlFlow::Continue(())
    }
}

/// @brief Nobody observes.
impl Hooks for () {
    type Stop = Infallible;
    const EVENTS: Events = Events::NONE;
}
