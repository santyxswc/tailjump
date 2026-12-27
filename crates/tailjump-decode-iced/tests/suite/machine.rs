/*
 * @file machine.rs
 * @brief Whole programs in a machine: the same result whatever is around the run.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Whole programs in a machine: the same result whatever is around the run.

use std::cell::Cell;

use tailjump_core::cpu::Cpu;
use tailjump_core::exec::Exception;
use tailjump_core::inst::{DecodeError, Decoder, Gpr, Inst};
use tailjump_core::machine::{Budget, Exhausted, Exit, Machine, TransferKind};
use tailjump_core::mem::{
    Access, AddressSpace, Backing, Bounds, Fault, FaultKind, Limits, Overlap, PAGE_SIZE, PageRange,
    Paging, Permissions,
};
use tailjump_decode_iced::IcedDecoder;

use crate::programs;
use crate::random::Random;
use crate::running::{self, Event, Recorder};
use crate::state::{CODE, DATA, State};

/// @brief Read, write and execute.
const RWX: Permissions = Permissions::READ
    .union(Permissions::WRITE)
    .union(Permissions::EXECUTE);

/// @brief Read and execute.
const RX: Permissions = Permissions::READ.union(Permissions::EXECUTE);

/// @brief A state with a program and zeros everywhere else.
///
/// @param code The program.
///
/// @return The state.
fn load(code: &[u8]) -> State {
    let mut state = State::new(&mut || 0, code);
    for gpr in Gpr::ALL {
        state.cpu.set_gpr(gpr, 0);
    }
    state
}

/// @brief Runs a program to its system call in every way.
///
/// @param code The program.
///
/// @param executed Instructions that it has.
///
/// @return The processor and the events.
fn run(code: &[u8], executed: u64) -> (Cpu, Vec<Event>) {
    let (outcome, trace) = running::check(&IcedDecoder, || load(code), executed);
    assert_eq!((outcome.executed, outcome.syscalls), (executed, 1));
    (outcome.cpu, trace)
}

#[test]
fn a_loop_is_the_same_however_it_runs() {
    let (cpu, trace) = run(&programs::counting_loop(), 602);
    assert_eq!(cpu.gpr(Gpr::Rax), 20_100);
    let taken = trace.iter().filter(|event| match event {
        Event::Transfer(transfer) => {
            assert_eq!(transfer.kind, TransferKind::Conditional);
            assert_eq!((transfer.from, transfer.to), (CODE + 9, CODE + 5));
            true
        }
        _ => false,
    });
    assert_eq!(taken.count(), 199);
}

#[test]
fn a_copy_is_the_same_however_it_runs() {
    let (cpu, trace) = run(&programs::copy(), 104);
    assert_eq!(cpu.gpr(Gpr::Rdi), DATA + 100);
    let written: Vec<u64> = trace
        .iter()
        .filter_map(|event| match event {
            Event::Write(write) => Some(write.address),
            _ => None,
        })
        .collect();
    assert_eq!(written, (DATA..DATA + 100).collect::<Vec<_>>());
}

#[test]
fn code_that_changes_itself_is_the_same_however_it_runs() {
    let (cpu, _) = run(&programs::patches_what_it_executed(), 23);
    assert_eq!(cpu.gpr(Gpr::Rax), 15);
    let (cpu, _) = run(&programs::patches_what_comes_next(), 19);
    assert_eq!(cpu.gpr(Gpr::Rdx), 6);
    // Three iterations, `nop`, `stosb` and the system call.
    let (cpu, _) = run(&programs::overwrites_itself_while_repeating(), 9);
    assert_eq!(cpu.gpr(Gpr::Rdi), CODE + 16);
}

#[test]
fn a_decryptor_is_the_same_however_it_runs() {
    let (cpu, trace) = run(&programs::decryptor(), 2 + 3 * 20 + 1 + 6);
    assert_eq!(cpu.gpr(Gpr::Rax), 43);
    let transfers: Vec<_> = trace
        .iter()
        .filter_map(|event| match event {
            Event::Transfer(transfer) if transfer.kind != TransferKind::Conditional => {
                Some((transfer.kind, transfer.from - CODE, transfer.to - CODE))
            }
            _ => None,
        })
        .collect();
    let expected = [
        (TransferKind::Jump, 21, 23),
        (TransferKind::Call, 33, 40),
        (TransferKind::Return, 42, 38),
    ];
    assert_eq!(transfers, expected);
}

#[test]
fn random_programs_are_the_same_however_they_run() {
    let mut random = Random::new(0x7275_6e00_0000_0001);
    let programs = programs::all();
    let (mut executed, mut events) = (0, 0);
    for round in 0..3_000 {
        let mut code = random.bytes::<48>().to_vec();
        if round % 2 == 0 {
            // A program with one byte changed gets further.
            code = programs[random.below(programs.len())].1.clone();
            let position = random.below(code.len());
            code[position] = random.bytes::<1>()[0];
        }
        let seed = random.next() | 1;
        let start = || {
            let mut random = Random::new(seed);
            State::new(&mut || random.bytes::<1>()[0], &code)
        };
        let (outcome, trace) = running::check(&IcedDecoder, start, 100);
        executed += outcome.executed;
        events += trace.len();
    }
    assert!(executed > 40_000 && events > 80_000, "{executed} {events}");
}

/// @brief A decoder that counts the questions.
#[derive(Default)]
struct Counting(Cell<usize>);

impl Decoder for Counting {
    /// @brief Decodes with the real decoder.
    ///
    /// @param bytes The code.
    ///
    /// @param ip Address of the first byte.
    ///
    /// @return The instruction.
    ///
    /// @retval `Err(DecodeError)` What the real decoder answers.
    fn decode(&self, bytes: &[u8], ip: u64) -> Result<Inst, DecodeError> {
        self.0.set(self.0.get() + 1);
        IcedDecoder.decode(bytes, ip)
    }
}

#[test]
fn the_cache_saves_the_decoding_and_only_that() {
    // The loop has five instructions and is executed 200 times. The second
    // program changes one of its instructions each time, so its page is another
    // one after each write.
    for (code, with, without) in [
        (programs::counting_loop(), 5, 602),
        (programs::patches_what_it_executed(), 23, 23),
    ] {
        for (size, expected) in [(4096, with), (0, without)] {
            let decoder = Counting::default();
            let state = load(&code);
            let mut machine = Machine::new(state.cpu, state.space, &decoder);
            machine.set_cache(size);
            assert_eq!(machine.run(&mut Budget::new(1000), &mut ()), Exit::Syscall);
            assert_eq!(decoder.0.get(), expected, "{size}");
        }
    }
}

/// @brief Address where the code of an object is written.
const WRITABLE: u64 = 0x60_0000;

/// @brief A range of one page.
///
/// @param start Its address.
///
/// @return The range.
fn page(start: u64) -> PageRange {
    PageRange::new(start, PAGE_SIZE).expect("a valid range")
}

/// @brief A machine with two mappings of one object, one to write and one to
/// execute, and RIP in the second one.
///
/// @param code What the object has.
///
/// @return The machine.
fn aliased(code: &[u8]) -> Machine<IcedDecoder> {
    let usable = PageRange::new(0x1_0000, 0x7fff_fffe_f000).expect("a valid range");
    let limits = Limits {
        pages: 16,
        mapping_size: 1 << 20,
        mappings: 8,
        object_size: 1 << 20,
        objects: 2,
    };
    let bounds = Bounds::new(Paging::FourLevel, usable).expect("a valid range");
    let mut space = AddressSpace::new(bounds, limits);
    let object = space.create_object(code).expect("there is room");
    let backing = Backing::Shared { object, offset: 0 };
    let writable = Permissions::READ | Permissions::WRITE;
    for (start, permissions) in [(WRITABLE, writable), (CODE, RX)] {
        space
            .map(page(start), permissions, backing, Overlap::Refuse)
            .expect("it is free");
    }
    let mut cpu = Cpu::new();
    cpu.set_rip(CODE);
    Machine::new(cpu, space, IcedDecoder)
}

/// @brief Runs from the start of the code to its system call.
///
/// @param machine The machine.
///
/// @return EAX.
fn answer(machine: &mut Machine<IcedDecoder>) -> u64 {
    machine.cpu_mut().set_rip(CODE);
    let exit = machine.run(&mut Budget::new(1000), &mut ());
    assert_eq!(exit, Exit::Syscall);
    machine.cpu().gpr(Gpr::Rax)
}

/// @brief `mov eax, 1` and a system call.
const ONE: [u8; 7] = [0xb8, 1, 0, 0, 0, 0x0f, 0x05];

#[test]
fn a_program_that_writes_through_an_alias_executes_what_it_wrote() {
    let mut machine = aliased(&[
        0xb8, 1, 0, 0, 0, // mov eax, 1
        0x01, 0xc2, // add edx, eax
        0xfe, 0x04, 0x25, 1, 0, 0x60, 0, // inc byte ptr [0x600001]: that 1
        0x83, 0xfa, 6, // cmp edx, 6
        0x75, 0xed, // jne to mov
        0x0f, 0x05, // syscall
    ]);
    // 1 + 2 + 3. An old instruction would add 1 each time.
    assert_eq!(answer(&mut machine), 3);
    assert_eq!(machine.executed(), 16);
}

#[test]
fn a_change_from_outside_is_seen() {
    let mut machine = aliased(&ONE);
    assert_eq!(answer(&mut machine), 1);
    let space = machine.space_mut();
    space.write(WRITABLE + 1, &[2]).expect("it is writable");
    assert_eq!(answer(&mut machine), 2);

    // Something else is mapped at the address.
    let space = machine.space_mut();
    space
        .map(page(CODE), RWX, Backing::Anonymous, Overlap::Replace)
        .expect("it is mapped");
    space.write(CODE, &ONE).expect("it is writable");
    space.write(CODE + 1, &[3]).expect("it is writable");
    assert_eq!(answer(&mut machine), 3);

    // The bytes are the same and cannot be executed.
    let space = machine.space_mut();
    space
        .protect(page(CODE), Permissions::READ)
        .expect("it is mapped");
    machine.cpu_mut().set_rip(CODE);
    let fault = Fault {
        address: CODE,
        kind: FaultKind::Protection {
            access: Access::Execute,
        },
    };
    assert_eq!(
        machine.run(&mut Budget::new(1), &mut ()),
        Exit::Exception(Exception::PageFault(fault))
    );
}

#[test]
fn both_pages_of_an_instruction_count() {
    let mut machine = aliased(&ONE);
    let start = CODE + 2 * PAGE_SIZE - 2;
    let space = machine.space_mut();
    let range = PageRange::new(CODE + PAGE_SIZE, 2 * PAGE_SIZE).expect("a valid range");
    space
        .map(range, RWX, Backing::Anonymous, Overlap::Refuse)
        .expect("it is free");
    // It writes to its second page, where the rest of its first instruction is.
    let code = [
        0xb8, 0, 1, 0, 0, // mov eax, 0x100
        0x01, 0xc2, // add edx, eax
        0xfe, 0x05, 0xf6, 0xff, 0xff, 0xff, // inc byte ptr [rip-10]
        0xff, 0xc9, // dec ecx
        0x75, 0xef, // jne to mov
        0x0f, 0x05, // syscall
    ];
    space.write(start, &code).expect("it is writable");
    machine.cpu_mut().set_rip(start);
    machine.cpu_mut().set_gpr(Gpr::Rcx, 3);
    let exit = machine.run(&mut Budget::new(100), &mut ());
    assert_eq!(exit, Exit::Syscall);
    // The byte that changes is the fourth one, bits 16 to 23.
    assert_eq!(machine.cpu().gpr(Gpr::Rdx), 0x3_0300);

    // The second page cannot be executed any more.
    let range = page(CODE + 2 * PAGE_SIZE);
    let space = machine.space_mut();
    space
        .protect(range, Permissions::READ)
        .expect("it is mapped");
    machine.cpu_mut().set_rip(start);
    let exit = machine.run(&mut Budget::new(100), &mut ());
    assert!(matches!(
        exit,
        Exit::Exception(Exception::PageFault(Fault { address, .. })) if address == range.start()
    ));
}

#[test]
fn a_change_in_another_page_is_seen() {
    let mut machine = aliased(&ONE);
    let start = CODE + PAGE_SIZE;
    let range = PageRange::new(start, 2 * PAGE_SIZE).expect("a valid range");
    let code = [
        0x88, 0x0d, 0xfb, 0x0f, 0, 0, // mov [rip+0xffb], cl: the 0 of the other page
        0xe9, 0xf5, 0x0f, 0, 0, // jmp to the other page
        0x01, 0xc2, // add edx, eax
        0xff, 0xc9, // dec ecx
        0x75, 0xef, // jne to mov
        0x0f, 0x05, // syscall
    ];
    // Nothing is written between the two pages, so both are looked for in the
    // same generation of the memory.
    let other = [
        0xb8, 0, 0, 0, 0, // mov eax, 0
        0xe9, 0x01, 0xf0, 0xff, 0xff, // jmp to add
    ];
    let space = machine.space_mut();
    space
        .map(range, RWX, Backing::Anonymous, Overlap::Refuse)
        .expect("it is free");
    space.write(start, &code).expect("it is writable");
    space
        .write(start + PAGE_SIZE, &other)
        .expect("it is writable");
    let cpu = machine.cpu_mut();
    cpu.set_rip(start);
    cpu.set_gpr(Gpr::Rcx, 3);
    let exit = machine.run(&mut Budget::new(100), &mut ());
    assert_eq!(exit, Exit::Syscall);
    assert_eq!(machine.cpu().gpr(Gpr::Rdx), 3 + 2 + 1);
}

#[test]
fn a_snapshot_continues_as_the_original_did() {
    for (name, code) in programs::all() {
        for before in [0, 1, 6, 15, 40] {
            let state = load(&code);
            let mut machine = Machine::new(state.cpu, state.space, IcedDecoder);
            let _ = machine.run(&mut Budget::new(before), &mut ());
            let snapshot = machine.clone();

            let mut ends = Vec::new();
            for _ in 0..2 {
                let mut recorder = Recorder::default();
                let exit = machine.run(&mut Budget::new(30), &mut recorder);
                let state = State {
                    cpu: machine.cpu().clone(),
                    space: machine.space().clone(),
                };
                let memory = state.memory();
                ends.push((exit, state.cpu, memory, machine.executed(), recorder.trace));
                machine = snapshot.clone();
            }
            assert_eq!(ends[0], ends[1], "{name}, {before}");
        }
    }
}

#[test]
fn a_snapshot_keeps_what_an_alias_showed() {
    let mut machine = aliased(&ONE);
    assert_eq!(answer(&mut machine), 1);
    let snapshot = machine.clone();
    let space = machine.space_mut();
    space.write(WRITABLE + 1, &[2]).expect("it is writable");
    assert_eq!(answer(&mut machine), 2);
    assert_eq!(answer(&mut snapshot.clone()), 1);

    // After the snapshot both histories write once, so the page has the same
    // identity and generation in both, and other bytes.
    let mut other = snapshot;
    let space = other.space_mut();
    space.write(WRITABLE + 1, &[3]).expect("it is writable");
    assert_eq!(machine.space().page_at(CODE), other.space().page_at(CODE));
    assert_eq!(answer(&mut other), 3);

    // Also if only the memory is put in the place of the other.
    *machine.space_mut() = other.space().clone();
    assert_eq!(answer(&mut machine), 3);
}

#[test]
fn an_endless_program_ends_with_the_budget() {
    let state = load(&[0xeb, 0xfe]); // jmp to itself
    let mut machine = Machine::new(state.cpu, state.space, IcedDecoder);
    let mut budget = Budget::new(5000);
    let exit = machine.run(&mut budget, &mut ());
    assert_eq!(exit, Exit::Limit(Exhausted::Instructions));
    assert_eq!((machine.executed(), budget.instructions), (5000, 0));
    assert_eq!(machine.cpu().rip(), CODE);
}

#[test]
fn a_huge_repetition_stops_and_resumes() {
    let state = load(&[0xf3, 0xa4]); // rep movsb
    let mut machine = Machine::new(state.cpu, state.space, IcedDecoder);
    let cpu = machine.cpu_mut();
    cpu.set_gpr(Gpr::Rcx, 1 << 62);
    cpu.set_gpr(Gpr::Rsi, CODE);
    cpu.set_gpr(Gpr::Rdi, DATA);
    for done in [1000, 2000, 3000] {
        let exit = machine.run(&mut Budget::new(1000), &mut ());
        assert_eq!(exit, Exit::Limit(Exhausted::Instructions));
        assert_eq!(machine.executed(), done);
        let cpu = machine.cpu();
        assert_eq!(cpu.rip(), CODE);
        assert_eq!(cpu.gpr(Gpr::Rcx), (1 << 62) - done);
        assert_eq!(cpu.gpr(Gpr::Rsi), CODE + done);
        assert_eq!(cpu.gpr(Gpr::Rdi), DATA + done);
    }
}
