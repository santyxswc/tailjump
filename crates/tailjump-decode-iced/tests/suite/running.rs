/*
 * @file running.rs
 * @brief What holds for every run, whatever the state and the bytes are.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief What holds for every run, whatever the state and the bytes are.
//!
//! A run ends in the same state, with the same events on the way, whoever
//! observes it, however it is cut and with any cache. What it is compared with
//! is a loop over `step`, which has none of the three.
//!
//! The module only names types of `tailjump-core`, so that the fuzz target can
//! use it, next to `state`.

use std::num::NonZeroU64;
use std::ops::ControlFlow;

use tailjump_core::cpu::Cpu;
use tailjump_core::exec::{Step, StepError, step};
use tailjump_core::inst::Decoder;
use tailjump_core::machine::{
    After, Before, Budget, Exhausted, Exit, Hooks, Machine, Transfer, Write,
};
use tailjump_core::mem::PageVersion;

use crate::state::State;

/// @brief Something that a hook was told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// @brief An instruction was about to be executed.
    Before(Before),
    /// @brief It wrote to memory.
    Write(Write),
    /// @brief It was a branch that was taken.
    Transfer(Transfer),
    /// @brief It was executed.
    After(After),
}

/// @brief Hooks that write down every event.
#[derive(Default)]
pub struct Recorder {
    /// @brief The events.
    pub trace: Vec<Event>,
    /// @brief Whether to ask for a stop at each one.
    pub stops: bool,
}

impl Recorder {
    /// @brief Writes down an event.
    ///
    /// @param event The event.
    ///
    /// @return Whether to continue. A stop says which event asked for it.
    fn record(&mut self, event: Event) -> ControlFlow<Event> {
        self.trace.push(event);
        if self.stops {
            ControlFlow::Break(event)
        } else {
            ControlFlow::Continue(())
        }
    }
}

impl Hooks for Recorder {
    type Stop = Event;

    /// @brief Writes it down.
    ///
    /// @param event The event.
    ///
    /// @return Whether to continue.
    fn before(&mut self, event: &Before) -> ControlFlow<Event> {
        self.record(Event::Before(*event))
    }

    /// @brief Writes it down.
    ///
    /// @param event The event.
    ///
    /// @return Whether to continue.
    fn write(&mut self, event: &Write) -> ControlFlow<Event> {
        self.record(Event::Write(*event))
    }

    /// @brief Writes it down.
    ///
    /// @param event The event.
    ///
    /// @return Whether to continue.
    fn transfer(&mut self, event: &Transfer) -> ControlFlow<Event> {
        self.record(Event::Transfer(*event))
    }

    /// @brief Writes it down.
    ///
    /// @param event The event.
    ///
    /// @return Whether to continue.
    fn after(&mut self, event: &After) -> ControlFlow<Event> {
        self.record(Event::After(*event))
    }
}

/// @brief What can be compared after a run.
#[derive(Debug, PartialEq, Eq)]
pub struct Outcome {
    /// @brief The processor.
    pub cpu: Cpu,
    /// @brief The content, identity and generation of each page.
    pub memory: Vec<(Vec<u8>, PageVersion)>,
    /// @brief Instructions executed.
    pub executed: u64,
    /// @brief System calls among them.
    pub syscalls: u64,
    /// @brief What ended it.
    pub end: Exit<()>,
}

/// @brief Runs with a loop over `step`. A system call does nothing.
///
/// @param decoder The decoder.
///
/// @param state Where to start.
///
/// @param limit The most instructions to execute.
///
/// @return What there is at the end.
fn reference<D: Decoder>(decoder: &D, mut state: State, limit: u64) -> Outcome {
    let (mut executed, mut syscalls) = (0, 0);
    let mut end = Exit::Limit(Exhausted::Instructions);
    while executed < limit {
        match step(&mut state.cpu, &mut state.space, decoder) {
            Ok(done) => {
                executed += 1;
                syscalls += u64::from(done == Step::Syscall);
            }
            Err(error) => {
                end = match error {
                    StepError::Exception(exception) => Exit::Exception(exception),
                    StepError::Unsupported { length, mnemonic } => {
                        Exit::Unsupported { length, mnemonic }
                    }
                    StepError::Limit(limit) => Exit::Limit(Exhausted::Memory(limit)),
                };
                break;
            }
        }
    }
    Outcome {
        memory: state.memory(),
        cpu: state.cpu,
        executed,
        syscalls,
        end,
    }
}

/// @brief Runs a machine to its end. A system call does nothing, and a slice or
/// a hook that stops only interrupts.
///
/// @param decoder The decoder.
///
/// @param state Where to start.
///
/// @param cache Size of the cache.
///
/// @param budget How long the run can be, and how it is cut.
///
/// @param hooks Who observes.
///
/// @return What there is at the end.
pub fn run<D: Decoder, H: Hooks>(
    decoder: &D,
    state: State,
    cache: usize,
    mut budget: Budget,
    hooks: &mut H,
) -> Outcome {
    let limit = budget.instructions;
    let mut machine = Machine::new(state.cpu, state.space, decoder);
    machine.set_cache(cache);
    let mut syscalls = 0;
    let mut exits = 0;
    let end = loop {
        // Two stops for each instruction, its system call, and the end. A stop
        // that comes back would never let the run continue.
        assert!(exits <= 3 * limit + 1, "it does not advance");
        exits += 1;
        match machine.run(&mut budget, hooks) {
            Exit::Syscall => syscalls += 1,
            Exit::Hook(_) | Exit::Slice => {}
            Exit::Exception(exception) => break Exit::Exception(exception),
            Exit::Unsupported { length, mnemonic } => {
                break Exit::Unsupported { length, mnemonic };
            }
            Exit::Limit(limit) => break Exit::Limit(limit),
        }
    };
    assert_eq!(machine.executed(), limit - budget.instructions);
    let state = State {
        cpu: machine.cpu().clone(),
        space: machine.space().clone(),
    };
    Outcome {
        memory: state.memory(),
        cpu: state.cpu,
        executed: machine.executed(),
        syscalls,
        end,
    }
}

/// @brief Runs from one state in several ways, and asserts that all of them are
/// the same.
///
/// @param decoder The decoder.
///
/// @param start Makes the state. Clones would share the budget of pages.
///
/// @param limit The most instructions to execute.
///
/// @return The outcome and the events.
pub fn check<D: Decoder>(
    decoder: &D,
    start: impl Fn() -> State,
    limit: u64,
) -> (Outcome, Vec<Event>) {
    let expected = reference(decoder, start(), limit);
    let whole = Budget::new(limit);
    let slices = |length| Budget {
        slice: NonZeroU64::new(length).expect("not zero"),
        ..whole
    };

    // The size of the cache: a few places, one for everything, and none.
    for (cache, budget) in [
        (64, whole),
        (0, whole),
        (64, slices(1)),
        (1, slices(7)),
        (64, slices(1000)),
    ] {
        let outcome = run(decoder, start(), cache, budget, &mut ());
        assert_eq!(outcome, expected, "cache {cache}, {budget:?}");
    }

    let traces = [
        (64, whole, false),
        (0, whole, false),
        (64, slices(7), false),
        (64, whole, true),
    ]
    .map(|(cache, budget, stops)| {
        let mut recorder = Recorder {
            stops,
            ..Recorder::default()
        };
        let outcome = run(decoder, start(), cache, budget, &mut recorder);
        assert_eq!(outcome, expected, "cache {cache}, {budget:?}, {stops}");
        recorder.trace
    });
    let [trace, others @ ..] = traces;
    for other in others {
        assert_eq!(other, trace);
    }
    check_order(&trace, &expected);
    (expected, trace)
}

/// @brief Asserts that the events of each instruction are complete and in order.
///
/// @param trace The events.
///
/// @param outcome How the run ended.
fn check_order(trace: &[Event], outcome: &Outcome) {
    let mut current: Option<Before> = None;
    let mut finished = 0;
    for event in trace {
        match event {
            Event::Before(before) => {
                assert_eq!(current, None, "{before:?}");
                current = Some(*before);
            }
            Event::Write(write) => {
                assert_eq!(current.map(|it| it.address), Some(write.instruction));
                let spans = write.spans.iter().flatten();
                let length: usize = spans.map(|span| span.length).sum();
                assert_eq!(length, usize::from(write.length));
            }
            Event::Transfer(transfer) => {
                assert_eq!(current.map(|it| it.address), Some(transfer.from));
            }
            Event::After(after) => {
                let After { address, inst, .. } = *after;
                assert_eq!(current.take(), Some(Before { address, inst }));
                finished += 1;
            }
        }
    }
    assert_eq!(finished, outcome.executed);
    // One that was announced and not executed is the one that failed.
    let failed = outcome.end != Exit::Limit(Exhausted::Instructions);
    assert!(current.is_none() || failed);
}
