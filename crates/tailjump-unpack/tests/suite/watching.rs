/*
 * @file watching.rs
 * @brief Tests of looking at a program while it is analysed.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief Tests of looking at a program while it is analysed.

use std::num::NonZeroU64;
use std::ops::ControlFlow;

use tailjump_core::cpu::Cpu;
use tailjump_core::inst::Gpr;
use tailjump_core::machine::{Before, Budget, Events, Exit, Hooks, Transfer, Write};
use tailjump_core::mem::AddressSpace;
use tailjump_unpack::{Config, Pause, Session, System, Watcher};

use crate::kernel::Kernel;
use crate::machine::{analyse, machine};
use crate::programs::{code, one_layer};

/// @brief Keeps everything that it is told, and asks for a stop from time to
/// time.
#[derive(Debug, Default, PartialEq)]
struct Diary {
    /// @brief Every event.
    events: Vec<(char, u64)>,
    /// @brief How many events there were.
    count: u64,
    /// @brief After how many it asks for a stop. Never if it is zero.
    every: u64,
}

impl Diary {
    /// @brief Keeps an event.
    ///
    /// @param kind Its kind.
    ///
    /// @param address Where.
    ///
    /// @return Whether to continue.
    fn keep(&mut self, kind: char, address: u64) -> ControlFlow<u64> {
        self.events.push((kind, address));
        self.count += 1;
        if self.every != 0 && self.count.is_multiple_of(self.every) {
            return ControlFlow::Break(self.count);
        }
        ControlFlow::Continue(())
    }
}

impl Hooks for Diary {
    type Stop = u64;
    const EVENTS: Events = Events::BEFORE.union(Events::WRITE).union(Events::TRANSFER);

    /// @brief Keeps an instruction.
    ///
    /// @param event The instruction.
    ///
    /// @return Whether to continue.
    fn before(&mut self, event: &Before) -> ControlFlow<u64> {
        self.keep('b', event.address)
    }

    /// @brief Keeps a write.
    ///
    /// @param event The write.
    ///
    /// @return Whether to continue.
    fn write(&mut self, event: &Write) -> ControlFlow<u64> {
        self.keep('w', event.address)
    }

    /// @brief Keeps a branch.
    ///
    /// @param event The branch.
    ///
    /// @return Whether to continue.
    fn transfer(&mut self, event: &Transfer) -> ControlFlow<u64> {
        self.keep('t', event.to)
    }
}

impl<S> Watcher<S> for Diary {
    /// @brief Checks that the stop is its own.
    ///
    /// @param stop The stop.
    ///
    /// @param _cpu Not used.
    ///
    /// @param _space Not used.
    fn stopped(&mut self, stop: u64, _cpu: &Cpu, _space: &AddressSpace) {
        assert_eq!(stop, self.count);
    }

    /// @brief Keeps the number of a call.
    ///
    /// @param cpu The registers.
    ///
    /// @param _space Not used.
    ///
    /// @param _system Not used.
    fn calling(&mut self, cpu: &Cpu, _space: &AddressSpace, _system: &mut S) {
        self.events.push(('c', cpu.gpr(Gpr::Rax)));
    }

    /// @brief Keeps the end of a call.
    ///
    /// @param _cpu Not used.
    ///
    /// @param _system Not used.
    ///
    /// @param ended Whether it is the last one.
    fn called(&mut self, _cpu: &Cpu, _system: &mut S, ended: bool) {
        self.events.push(('r', u64::from(ended)));
    }
}

/// @brief Runs a program without the engine.
///
/// @param program The program.
///
/// @return What was seen.
fn alone(program: &[u8]) -> Diary {
    let mut machine = machine(program, 1000);
    let mut diary = Diary::default();
    let mut kernel = Kernel::default();
    let mut budget = Budget::new(1_000_000);
    loop {
        let exit = machine.run(&mut budget, &mut diary);
        assert_eq!(exit, Exit::Syscall);
        let (cpu, space) = machine.parts_mut();
        Watcher::<Kernel>::calling(&mut diary, cpu, space, &mut kernel);
        let answer = kernel.call(cpu, space, &mut tailjump_unpack::Effects::default());
        diary.called(cpu, &mut kernel, answer.is_break());
        if answer.is_break() {
            return diary;
        }
    }
}

#[test]
fn whoever_looks_sees_the_program_as_without_the_engine() {
    let program = one_layer();
    let expected = alone(&program);
    assert!(expected.events.len() > 40);
    let (report, _) = analyse(machine(&program, 1000), Config::default(), 1_000_000, 1000);
    for every in [0, 1, 7] {
        let system = Kernel::default();
        let mut session = Session::new(machine(&program, 1000), system, Config::default()).start();
        let mut diary = Diary {
            every,
            ..Diary::default()
        };
        let mut budget = Budget {
            instructions: 1_000_000,
            slice: NonZeroU64::new(10).expect("not zero"),
        };
        while session.run_with(&mut budget, &mut diary) == Pause::Slice {}
        assert_eq!(diary.events, expected.events);
        // And the engine finds the same.
        let (watched, entry) = session.conclude();
        assert_eq!(format!("{watched:?}"), format!("{report:?}"));
        assert!(entry.is_some());
    }
}

#[test]
fn a_program_that_fails_was_seen_until_then() {
    // The last instruction is not one.
    let program = code().nops(3).raw(b"\x0f\x0b").0;
    let mut session = Session::new(
        machine(&program, 1000),
        Kernel::default(),
        Config::default(),
    )
    .start();
    let mut diary = Diary::default();
    assert_eq!(
        session.run_with(&mut Budget::new(100), &mut diary),
        Pause::Over
    );
    let seen = diary.events.iter().filter(|(kind, _)| *kind == 'b').count();
    assert!((3..=4).contains(&seen), "{seen}");
}
