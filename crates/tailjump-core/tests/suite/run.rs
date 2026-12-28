/*
 * @file run.rs
 * @brief When a run returns, what it says and what it leaves.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief When a run returns, what it says and what it leaves.
//!
//! The programs are lists of decoded instructions. Those with real bytes are in
//! the tests of the decoder.

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::ops::ControlFlow;
use std::rc::Rc;

use tailjump_core::cpu::{Cpu, Flags};
use tailjump_core::exec::{Exception, Step};
use tailjump_core::inst::{
    Condition, DecodeError, Decoder, Gpr, Inst, Mnemonic, Operand, Repeat, Width,
};
use tailjump_core::machine::{
    After, Before, Both, Budget, Events, Exhausted, Exit, Hooks, Machine, Stopped, Transfer,
    TransferKind, Write,
};
use tailjump_core::mem::{Limit, Limits, PageId, Permissions};

use crate::machine::{DATA, LENGTH, at, fixed, inst, reg};
use crate::support::{LIMITS, PAGE, RW, map_anonymous, space_with, unmapped};

/// @brief Address of the first instruction.
const START: u64 = 0x70_0000;

/// @brief Distance between two instructions.
const NEXT: u64 = LENGTH as u64;

/// @brief A decoder that looks for the answer in a list, by the address. The
/// test can change the list.
#[derive(Clone)]
struct Listing(Rc<RefCell<Vec<Inst>>>);

impl Decoder for Listing {
    /// @brief Gives an instruction of the list.
    ///
    /// @param _bytes Not used.
    ///
    /// @param ip The address.
    ///
    /// @return The instruction.
    ///
    /// @retval `Err(DecodeError)` After the end of the list.
    fn decode(&self, _bytes: &[u8], ip: u64) -> Result<Inst, DecodeError> {
        let index = usize::try_from((ip - START) / NEXT).expect("it is small");
        self.0
            .borrow()
            .get(index)
            .copied()
            .ok_or(DecodeError::Unsupported {
                length: 2,
                mnemonic: "emms".to_owned(),
            })
    }
}

/// @brief Makes a machine with a program at [`START`] and two pages at [`DATA`].
///
/// @param program The instructions.
///
/// @param limits The limits of the memory.
///
/// @return The machine and its program.
fn machine_with(program: &[Inst], limits: Limits) -> (Machine<Listing>, Listing) {
    let mut space = space_with(limits);
    map_anonymous(&mut space, START, 1, Permissions::EXECUTE);
    map_anonymous(&mut space, DATA, 2, RW);
    let mut cpu = Cpu::new();
    cpu.set_rip(START);
    cpu.set_gpr(Gpr::Rsp, DATA + PAGE);
    let listing = Listing(Rc::new(RefCell::new(program.to_vec())));
    (Machine::new(cpu, space, listing.clone()), listing)
}

/// @brief The same with the usual limits.
///
/// @param program The instructions.
///
/// @return The machine.
fn machine(program: &[Inst]) -> Machine<Listing> {
    machine_with(program, LIMITS).0
}

/// @brief `nop`.
///
/// @return The instruction.
fn nop() -> Inst {
    inst(Mnemonic::Nop, Width::W64, &[])
}

/// @brief `syscall`.
///
/// @return The instruction.
fn syscall() -> Inst {
    inst(Mnemonic::Syscall, Width::W64, &[])
}

/// @brief `call`.
///
/// @param to The address.
///
/// @return The instruction.
fn call(to: u64) -> Inst {
    inst(Mnemonic::Call, Width::W64, &[Operand::Target(to)])
}

/// @brief `mov` of AL to memory.
///
/// @param address The address.
///
/// @return The instruction.
fn store(address: u64) -> Inst {
    let operands = [fixed(address, Width::W8), reg(Gpr::Rax, Width::W8)];
    inst(Mnemonic::Mov, Width::W8, &operands)
}

/// @brief Hooks that write down the events, and ask for a stop at some.
struct Watch {
    /// @brief The events at which to stop.
    stops: Events,
    /// @brief A letter for each event and its address: `b`, `w`, `t` or `a`.
    seen: Vec<(char, u64)>,
}

impl Watch {
    /// @brief Hooks that have seen nothing.
    ///
    /// @param stops The events at which to stop.
    ///
    /// @return The hooks.
    fn new(stops: Events) -> Self {
        let seen = Vec::new();
        Self { stops, seen }
    }

    /// @brief Writes down an event.
    ///
    /// @param kind Its set.
    ///
    /// @param letter Its letter.
    ///
    /// @param address Address of the instruction.
    ///
    /// @return Whether to continue. A stop has the letter.
    fn see(&mut self, kind: Events, letter: char, address: u64) -> ControlFlow<char> {
        self.seen.push((letter, address - START));
        if self.stops.contains(kind) {
            ControlFlow::Break(letter)
        } else {
            ControlFlow::Continue(())
        }
    }

    /// @brief The letters of the events, and forgets them.
    ///
    /// @return The letters in order.
    fn letters(&mut self) -> String {
        self.seen.drain(..).map(|(letter, _)| letter).collect()
    }
}

impl Hooks for Watch {
    type Stop = char;

    /// @brief Writes it down.
    ///
    /// @param event The event.
    ///
    /// @return Whether to continue.
    fn before(&mut self, event: &Before) -> ControlFlow<char> {
        self.see(Events::BEFORE, 'b', event.address)
    }

    /// @brief Writes it down.
    ///
    /// @param event The event.
    ///
    /// @return Whether to continue.
    fn write(&mut self, event: &Write) -> ControlFlow<char> {
        self.see(Events::WRITE, 'w', event.instruction)
    }

    /// @brief Writes it down.
    ///
    /// @param event The event.
    ///
    /// @return Whether to continue.
    fn transfer(&mut self, event: &Transfer) -> ControlFlow<char> {
        self.see(Events::TRANSFER, 't', event.from)
    }

    /// @brief Writes it down.
    ///
    /// @param event The event.
    ///
    /// @return Whether to continue.
    fn after(&mut self, event: &After) -> ControlFlow<char> {
        self.see(Events::AFTER, 'a', event.address)
    }
}

/// @brief A budget that no test exhausts.
///
/// @return The budget.
fn plenty() -> Budget {
    Budget::new(1000)
}

#[test]
fn a_run_ends_at_the_budget_or_at_the_slice() {
    let mut machine = machine(&[nop(); 20]);
    let slice = NonZeroU64::new(4).expect("not zero");
    let mut budget = Budget {
        instructions: 10,
        slice,
    };
    for (exit, executed, left) in [
        (Exit::Slice, 4, 6),
        (Exit::Slice, 8, 2),
        (Exit::Limit(Exhausted::Instructions), 10, 0),
        (Exit::Limit(Exhausted::Instructions), 10, 0),
    ] {
        assert_eq!(machine.run(&mut budget, &mut ()), exit);
        assert_eq!((machine.executed(), budget.instructions), (executed, left));
        assert_eq!(machine.cpu().rip(), START + NEXT * executed);
    }
    // Both at once: there is nothing left to continue with.
    budget.instructions = 4;
    let exit = machine.run(&mut budget, &mut ());
    assert_eq!(exit, Exit::Limit(Exhausted::Instructions));
}

#[test]
fn each_reason_to_return_is_told_apart() {
    let mut budget = plenty();
    let mut program = machine(&[nop(), syscall(), nop()]);
    assert_eq!(program.run(&mut budget, &mut ()), Exit::Syscall);
    assert_eq!(program.cpu().rip(), START + 2 * NEXT);
    // The list ends. What fails is not counted, and fails again.
    for _ in 0..2 {
        let unsupported = Exit::Unsupported {
            length: 2,
            mnemonic: "emms".to_owned(),
        };
        assert_eq!(program.run(&mut budget, &mut ()), unsupported);
        assert_eq!(program.cpu().rip(), START + 3 * NEXT);
        assert_eq!((program.executed(), budget.instructions), (3, 997));
    }

    let mut faulty = machine(&[store(0x10_0000)]);
    let fault = Exception::PageFault(unmapped(0x10_0000));
    assert_eq!(faulty.run(&mut budget, &mut ()), Exit::Exception(fault));

    let limits = Limits { pages: 0, ..LIMITS };
    let (mut poor, _) = machine_with(&[store(DATA)], limits);
    assert_eq!(
        poor.run(&mut budget, &mut ()),
        Exit::Limit(Exhausted::Memory(Limit::Pages))
    );
}

#[test]
fn a_stop_before_an_instruction_leaves_it_for_later() {
    let mut machine = machine(&[store(DATA), nop()]);
    let mut watch = Watch::new(Events::BEFORE);
    let mut budget = plenty();
    let before = machine.cpu().clone();
    assert_eq!(machine.run(&mut budget, &mut watch), Exit::Hook('b'));
    assert_eq!(machine.cpu(), &before);
    assert_eq!((machine.executed(), budget.instructions), (0, 1000));

    // It is executed now, and what stops the run is the next one.
    let snapshot = machine.clone();
    for mut machine in [machine, snapshot] {
        let mut watch = Watch::new(Events::BEFORE);
        assert_eq!(machine.run(&mut budget, &mut watch), Exit::Hook('b'));
        assert_eq!(watch.seen, [('w', 0), ('a', 0), ('b', NEXT)]);
        // Whoever continues, continues at the instruction.
        let exit = machine.run(&mut Budget::new(1), &mut ());
        assert_eq!(exit, Exit::Limit(Exhausted::Instructions));
        assert_eq!(machine.executed(), 2);
    }
}

#[test]
fn an_instruction_is_announced_again_if_it_is_another_one() {
    let (mut machine, listing) = machine_with(&[nop(), nop(), nop()], LIMITS);
    let mut watch = Watch::new(Events::BEFORE);
    let mut budget = plenty();
    let _ = machine.run(&mut budget, &mut watch);
    // Another one takes its place. The access to the memory tells the machine.
    listing.0.borrow_mut()[0] = syscall();
    let _ = machine.space_mut();
    assert_eq!(machine.run(&mut budget, &mut watch), Exit::Hook('b'));
    assert_eq!(watch.seen, [('b', 0), ('b', 0)]);

    // The caller goes somewhere else, executes something there and comes back.
    machine.cpu_mut().set_rip(START + NEXT);
    let _ = machine.run(&mut Budget::new(1), &mut ());
    machine.cpu_mut().set_rip(START);
    watch.seen.clear();
    assert_eq!(machine.run(&mut budget, &mut watch), Exit::Hook('b'));
    assert_eq!(watch.seen, [('b', 0)]);
}

#[test]
fn an_instruction_that_fails_is_announced_once() {
    let mut machine = machine(&[store(0x10_0000), nop()]);
    let mut watch = Watch::new(Events::NONE);
    let mut budget = plenty();
    let fault = Exit::Exception(Exception::PageFault(unmapped(0x10_0000)));
    assert_eq!(machine.run(&mut budget, &mut watch), fault);
    assert_eq!(watch.letters(), "b");
    // Whoever handles the fault can repair its cause.
    map_anonymous(machine.space_mut(), 0x10_0000, 1, RW);
    let _ = machine.run(&mut Budget::new(1), &mut watch);
    assert_eq!(watch.letters(), "wa");
}

#[test]
fn a_stop_after_an_instruction_waits_for_its_other_events() {
    let events = Events::WRITE.union(Events::TRANSFER).union(Events::AFTER);
    for (stops, said) in [
        (events, 'w'),
        (Events::TRANSFER.union(Events::AFTER), 't'),
        (Events::AFTER, 'a'),
    ] {
        let to = START + 2 * NEXT;
        let mut machine = machine(&[call(to), nop(), nop()]);
        let mut watch = Watch::new(stops);
        let exit = machine.run(&mut plenty(), &mut watch);
        assert_eq!(exit, Exit::Hook(said));
        assert_eq!(watch.letters(), "bwta");
        assert_eq!((machine.executed(), machine.cpu().rip()), (1, to));
    }
}

#[test]
fn a_stop_at_a_system_call_does_not_lose_it() {
    let mut machine = machine(&[syscall(), nop()]);
    let mut watch = Watch::new(Events::AFTER);
    let mut budget = Budget::new(1);
    assert_eq!(machine.run(&mut budget, &mut watch), Exit::Hook('a'));
    let snapshot = machine.clone();
    // It was already paid for, so it needs no budget.
    for mut machine in [machine, snapshot] {
        assert_eq!(machine.run(&mut budget, &mut watch), Exit::Syscall);
        assert_eq!(machine.executed(), 1);
        let exit = machine.run(&mut budget, &mut watch);
        assert_eq!(exit, Exit::Limit(Exhausted::Instructions));
    }
    assert_eq!(watch.letters(), "ba");
}

/// @brief Hooks that only want the branches.
#[derive(Default)]
struct Branches(Vec<Transfer>);

impl Hooks for Branches {
    type Stop = ();
    const EVENTS: Events = Events::TRANSFER;

    /// @brief It is not wanted, so it is not called.
    ///
    /// @param event The event.
    ///
    /// @return Never.
    fn before(&mut self, event: &Before) -> ControlFlow<()> {
        panic!("{event:?} was not wanted");
    }

    /// @brief Writes it down.
    ///
    /// @param event The event.
    ///
    /// @return Always to continue.
    fn transfer(&mut self, event: &Transfer) -> ControlFlow<()> {
        self.0.push(*event);
        ControlFlow::Continue(())
    }
}

#[test]
fn a_transfer_is_a_branch_that_is_taken() {
    let next = |index: u64| START + index * NEXT;
    let branch = |condition, to| {
        let mnemonic = Mnemonic::Jcc(condition);
        inst(mnemonic, Width::W64, &[Operand::Target(to)])
    };
    let mut machine = machine(&[
        // ZF is clear. The second one is taken to where it would go anyway.
        branch(Condition::Equal, next(5)),
        branch(Condition::NotEqual, next(2)),
        call(next(4)),
        syscall(),
        inst(Mnemonic::Ret, Width::W64, &[]),
    ]);
    machine.cpu_mut().set_flags(Flags::NONE);
    let mut branches = Branches::default();
    let exit = machine.run(&mut plenty(), &mut branches);
    assert_eq!(exit, Exit::Syscall);
    let seen: Vec<_> = branches
        .0
        .iter()
        .map(|it| (it.from, it.to, it.kind))
        .collect();
    let expected = [
        (next(1), next(2), TransferKind::Conditional),
        (next(2), next(4), TransferKind::Call),
        (next(4), next(3), TransferKind::Return),
    ];
    assert_eq!(seen, expected);
}

/// @brief Hooks that stop at a write and say where it went.
struct Writes;

impl Hooks for Writes {
    type Stop = Write;
    const EVENTS: Events = Events::WRITE;

    /// @brief Stops.
    ///
    /// @param event The event.
    ///
    /// @return The event.
    fn write(&mut self, event: &Write) -> ControlFlow<Write> {
        ControlFlow::Break(*event)
    }
}

#[test]
fn a_write_tells_which_pages_it_reached() {
    let address = DATA + PAGE - 3;
    let operands = [fixed(address, Width::W64), reg(Gpr::Rax, Width::W64)];
    let mut machine = machine(&[inst(Mnemonic::Mov, Width::W64, &operands), store(DATA)]);
    let Exit::Hook(write) = machine.run(&mut plenty(), &mut Writes) else {
        panic!("it has to stop");
    };
    assert_eq!((write.instruction, write.address), (START, address));
    assert_eq!(write.length, 8);
    let parts = write.spans.map(|span| {
        let span = span.expect("there are two");
        assert_eq!(span.copied_from, Some(PageId::Zero));
        (span.offset, span.length, span.version)
    });
    let version = |address| machine.space().page_at(address).expect("it is mapped");
    let expected = [(4093, 3, version(DATA)), (0, 5, version(DATA + PAGE))];
    assert_eq!(parts, expected);

    let Exit::Hook(write) = machine.run(&mut plenty(), &mut Writes) else {
        panic!("it has to stop");
    };
    assert_eq!(write.length, 1);
    let [Some(span), None] = write.spans else {
        panic!("there is one");
    };
    assert_eq!((span.offset, span.length, span.copied_from), (0, 1, None));
}

/// @brief Hooks that want everything and have no method of their own.
struct Silent;

impl Hooks for Silent {
    type Stop = ();
}

#[test]
fn hooks_continue_unless_they_say_something_else() {
    let mut machine = machine(&[call(START + NEXT), syscall()]);
    let exit = machine.run(&mut plenty(), &mut Silent);
    assert_eq!(exit, Exit::Syscall);
    assert_eq!(machine.executed(), 2);
}

#[test]
fn every_iteration_is_an_instruction_for_the_budget_and_the_hooks() {
    let operands = [
        Operand::Mem(at(Gpr::Rdi, Width::W8)),
        reg(Gpr::Rax, Width::W8),
    ];
    let stos = inst(Mnemonic::Stos, Width::W8, &operands).with_repeat(Repeat::Rep);
    let mut machine = machine(&[stos, syscall()]);
    machine.cpu_mut().set_gpr(Gpr::Rdi, DATA);
    machine.cpu_mut().set_gpr(Gpr::Rcx, 5);
    let mut watch = Watch::new(Events::NONE);
    let exit = machine.run(&mut Budget::new(3), &mut watch);
    assert_eq!(exit, Exit::Limit(Exhausted::Instructions));
    assert_eq!(watch.letters(), "bwabwabwa");
    assert_eq!((machine.cpu().rip(), machine.executed()), (START, 3));
    assert_eq!(machine.cpu().gpr(Gpr::Rcx), 2);
    let exit = machine.run(&mut plenty(), &mut watch);
    assert_eq!(exit, Exit::Syscall);
    assert_eq!(watch.letters(), "bwabwaba");
    assert_eq!(machine.cpu().gpr(Gpr::Rdi), DATA + 5);
}

#[test]
fn a_step_is_a_part_of_what_a_hook_is_told() {
    /// @brief Hooks that stop after each instruction and say how it ended.
    struct Steps;

    impl Hooks for Steps {
        type Stop = Step;

        /// @brief Stops.
        ///
        /// @param event The event.
        ///
        /// @return How the instruction ended.
        fn after(&mut self, event: &After) -> ControlFlow<Step> {
            ControlFlow::Break(event.step)
        }
    }

    let mut machine = machine(&[nop(), syscall()]);
    for step in [Step::Finished, Step::Syscall] {
        let exit = machine.run(&mut plenty(), &mut Steps);
        assert_eq!(exit, Exit::Hook(step));
    }
}

#[test]
fn a_machine_is_described_without_its_content() {
    let mut machine = machine(&[nop()]);
    let _ = machine.run(&mut Budget::new(1), &mut ());
    let text = format!("{machine:?}");
    assert!(text.contains("executed: 1"), "{text}");
}

#[test]
fn two_observers_see_what_each_one_would_see_alone() {
    let to = START + 2 * NEXT;
    let program = [call(to), nop(), store(DATA), syscall()];
    let mut alone = Watch::new(Events::NONE);
    assert_eq!(
        machine(&program).run(&mut plenty(), &mut alone),
        Exit::Syscall
    );

    // The second one does not want the other events, and panics if it gets one.
    let (mut watch, mut branches) = (Watch::new(Events::NONE), Branches::default());
    let mut both = Both::new(&mut watch, &mut branches);
    let exit = machine(&program).run(&mut plenty(), &mut both);
    assert_eq!(exit, Exit::Syscall);
    assert_eq!(both.take(), (None, None));
    assert_eq!(watch.seen, alone.seen);
    assert_eq!(branches.0.len(), 1);
    assert_eq!(u64::from(branches.0[0].length), NEXT);
}

#[test]
fn the_events_of_two_observers_are_those_of_either() {
    type Pair<'a, A, B> = Both<'a, A, B>;
    assert_eq!(<Pair<'_, (), ()> as Hooks>::EVENTS, Events::NONE);
    assert_eq!(<Pair<'_, Branches, ()> as Hooks>::EVENTS, Events::TRANSFER);
    assert_eq!(<Pair<'_, (), Branches> as Hooks>::EVENTS, Events::TRANSFER);
    assert_eq!(<Pair<'_, Branches, Watch> as Hooks>::EVENTS, Events::ALL);
}

#[test]
fn a_stop_of_one_observer_does_not_hide_the_event_from_the_other() {
    let mut machine = machine(&[store(DATA), nop()]);
    let mut first = Watch::new(Events::BEFORE.union(Events::WRITE));
    let mut second = Watch::new(Events::AFTER);
    let mut budget = plenty();

    let mut both = Both::new(&mut first, &mut second);
    assert_eq!(machine.run(&mut budget, &mut both), Exit::Hook(Stopped));
    assert_eq!(both.take(), (Some('b'), None));
    assert_eq!(
        (first.letters(), second.letters()),
        ("b".into(), "b".into())
    );

    // Both ask for a stop in one instruction, at different events of it. It is
    // not announced again to any of them.
    let mut both = Both::new(&mut first, &mut second);
    assert_eq!(machine.run(&mut budget, &mut both), Exit::Hook(Stopped));
    assert_eq!(both.take(), (Some('w'), Some('a')));
    assert_eq!(
        (first.letters(), second.letters()),
        ("wa".into(), "wa".into())
    );
}
