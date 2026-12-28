/*
 * @file both.rs
 * @brief Two observers of one run.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief Two observers of one run.

use core::fmt;
use core::ops::ControlFlow;

use super::hooks::{After, Before, Events, Hooks, Transfer, Write};

/// @brief One of the observers of a [`Both`] asked for a stop. [`Both::take`]
/// has what it said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Stopped;

/// @brief Joins two observers in one.
///
/// The events are those that either wants, and each one receives only its own,
/// as if it were alone. The code for an event that neither wants is not
/// compiled, so joining with `()` costs nothing.
///
/// Both receive an event before the run stops for one of them, so none misses it
/// or gets it twice. Since both can ask for a stop in the same instruction, the
/// exit only says that there was one:
///
/// ```
/// use core::ops::ControlFlow;
/// use tailjump_core::machine::{Both, Events, Hooks, Transfer};
///
/// /// Stops at every branch.
/// struct Branches;
///
/// impl Hooks for Branches {
///     type Stop = u64;
///     const EVENTS: Events = Events::TRANSFER;
///
///     fn transfer(&mut self, event: &Transfer) -> ControlFlow<u64> {
///         ControlFlow::Break(event.to)
///     }
/// }
///
/// let (mut first, mut second) = (Branches, ());
/// let both = Both::new(&mut first, &mut second);
/// // machine.run(&mut budget, &mut both) gives Exit::Hook(Stopped), and then:
/// let (first, second) = both.take();
/// # assert_eq!((first, second), (None, None));
/// ```
pub struct Both<'a, A: Hooks, B: Hooks> {
    /// @brief The one that receives each event first.
    first: &'a mut A,
    /// @brief The other one.
    second: &'a mut B,
    /// @brief The first answer of each one that asked for a stop.
    said: (Option<A::Stop>, Option<B::Stop>),
}

impl<A: Hooks, B: Hooks> fmt::Debug for Both<'_, A, B> {
    /// @brief Writes whether each one asked for a stop.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Both")
            .field("first", &self.said.0.is_some())
            .field("second", &self.said.1.is_some())
            .finish_non_exhaustive()
    }
}

impl<'a, A: Hooks, B: Hooks> Both<'a, A, B> {
    /// @brief Joins two observers.
    ///
    /// @param first The one that receives each event first.
    ///
    /// @param second The other one.
    ///
    /// @return Both.
    pub const fn new(first: &'a mut A, second: &'a mut B) -> Self {
        Self {
            first,
            second,
            said: (None, None),
        }
    }

    /// @brief Gives what the observers said when they asked for the last stop.
    ///
    /// @return The answer of each one, or `None` if it wanted to continue.
    pub fn take(self) -> (Option<A::Stop>, Option<B::Stop>) {
        self.said
    }

    /// @brief Gives an event to those that want it.
    ///
    /// @param event Which one it is.
    ///
    /// @param first Gives it to the first one.
    ///
    /// @param second Gives it to the second one.
    ///
    /// @return Whether both want to continue.
    #[inline]
    fn tell(
        &mut self,
        event: Events,
        first: impl FnOnce(&mut A) -> ControlFlow<A::Stop>,
        second: impl FnOnce(&mut B) -> ControlFlow<B::Stop>,
    ) -> ControlFlow<Stopped> {
        let mut answer = ControlFlow::Continue(());
        if A::EVENTS.contains(event)
            && let ControlFlow::Break(said) = first(self.first)
        {
            self.said.0.get_or_insert(said);
            answer = ControlFlow::Break(Stopped);
        }
        if B::EVENTS.contains(event)
            && let ControlFlow::Break(said) = second(self.second)
        {
            self.said.1.get_or_insert(said);
            answer = ControlFlow::Break(Stopped);
        }
        answer
    }
}

impl<A: Hooks, B: Hooks> Hooks for Both<'_, A, B> {
    type Stop = Stopped;
    const EVENTS: Events = A::EVENTS.union(B::EVENTS);

    /// @brief Gives the event to those that want it.
    ///
    /// @param event Which one.
    ///
    /// @return Whether both want to continue.
    #[inline]
    fn before(&mut self, event: &Before) -> ControlFlow<Stopped> {
        self.tell(Events::BEFORE, |a| a.before(event), |b| b.before(event))
    }

    /// @brief Gives the event to those that want it.
    ///
    /// @param event Where.
    ///
    /// @return Whether both want to continue.
    #[inline]
    fn write(&mut self, event: &Write) -> ControlFlow<Stopped> {
        self.tell(Events::WRITE, |a| a.write(event), |b| b.write(event))
    }

    /// @brief Gives the event to those that want it.
    ///
    /// @param event From where to where.
    ///
    /// @return Whether both want to continue.
    #[inline]
    fn transfer(&mut self, event: &Transfer) -> ControlFlow<Stopped> {
        self.tell(
            Events::TRANSFER,
            |a| a.transfer(event),
            |b| b.transfer(event),
        )
    }

    /// @brief Gives the event to those that want it.
    ///
    /// @param event Which one.
    ///
    /// @return Whether both want to continue.
    #[inline]
    fn after(&mut self, event: &After) -> ControlFlow<Stopped> {
        self.tell(Events::AFTER, |a| a.after(event), |b| b.after(event))
    }
}
