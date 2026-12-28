/*
 * @file machine.rs
 * @brief What a recorder makes of the run of a machine.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief What a recorder makes of the run of a machine.

use std::fmt::Write as _;
use std::num::NonZeroU64;

use tailjump_core::cpu::Cpu;
use tailjump_core::inst::Gpr;
use tailjump_core::machine::{Budget, Exit, Machine};
use tailjump_core::mem::{
    AddressSpace, Backing, Bounds, Limits, Overlap, PageRange, Paging, Permissions,
};
use tailjump_decode_iced::IcedDecoder;
use tailjump_trace::{
    Branches, Coverage, Detail, Everything, Finished, Level, Quiet, Record, Recorder, Writer,
    decode,
};

use crate::support::{end, start};

/// @brief Address of the code.
const CODE: u64 = 0x40_0000;

/// @brief A loop that is executed three times, a copy, a branch that is not
/// taken, and a system call in the middle.
const PROGRAM: &[u8] = &[
    0xb9, 3, 0, 0, 0, // 00: mov ecx, 3
    0xff, 0xc9, // 05: dec ecx
    0x75, 0xfc, // 07: jnz 05
    0xbf, 0, 0x01, 0x40, 0, // 09: mov edi, 0x400100
    0xb9, 4, 0, 0, 0, // 0e: mov ecx, 4
    0xf3, 0xaa, // 13: rep stosb
    0x75, 0x01, // 15: jnz 18, which is not taken
    0x90, // 17: nop
    0x0f, 0x05, // 18: syscall
    0x50, // 1a: push rax
    0xc3, // 1b: ret
];

/// @brief A machine with the program and a page of stack.
///
/// @return The machine.
fn machine() -> Machine<IcedDecoder> {
    let limits = Limits {
        pages: 16,
        mapping_size: 1 << 20,
        mappings: 8,
        object_size: 0,
        objects: 0,
    };
    let usable = PageRange::new(0x1_0000, 0x1000_0000).expect("a range");
    let bounds = Bounds::new(Paging::FourLevel, usable).expect("bounds");
    let mut space = AddressSpace::new(bounds, limits);
    let all = Permissions::READ | Permissions::WRITE | Permissions::EXECUTE;
    let range = PageRange::new(CODE, 0x2000).expect("a range");
    space
        .map(range, all, Backing::Anonymous, Overlap::Refuse)
        .expect("room");
    space.write(CODE, PROGRAM).expect("it is mapped");
    let mut cpu = Cpu::new();
    cpu.set_rip(CODE);
    cpu.set_gpr(Gpr::Rsp, CODE + 0x2000);
    Machine::new(cpu, space, IcedDecoder)
}

/// @brief Runs the program with a recorder. Its system call returns the address
/// of the code, so that it starts again, and the second one ends the run.
///
/// @param detail How much the trace has.
///
/// @param limit The most bytes of the trace.
///
/// @param slice Instructions between two returns of the machine.
///
/// @return The records and the blocks, and what the recorder made.
fn run<L: Level>(detail: Detail, limit: u64, slice: u64) -> (Vec<Record>, Finished<Vec<u8>>) {
    record_with::<L>(machine(), detail, limit, slice)
}

/// @brief The same with a machine that is ready.
///
/// @param machine The machine.
///
/// @param detail How much the trace has.
///
/// @param limit The most bytes of the trace.
///
/// @param slice Instructions between two returns of the machine.
///
/// @return The records and the blocks, and what the recorder made.
fn record_with<L: Level>(
    mut machine: Machine<IcedDecoder>,
    detail: Detail,
    limit: u64,
    slice: u64,
) -> (Vec<Record>, Finished<Vec<u8>>) {
    let mut coverage = Coverage::default();
    coverage.program(b"program", CODE..CODE + 0x1000, CODE);
    let mut first = start();
    first.detail = detail;
    let writer = Writer::new(Vec::new(), limit, first);
    let mut recorder = Recorder::<_, L>::new(Some((writer, detail)), coverage, CODE);
    let mut budget = Budget {
        instructions: 1000,
        slice: NonZeroU64::new(slice).expect("not zero"),
    };
    let mut calls = 0;
    loop {
        match machine.run(&mut budget, &mut recorder) {
            Exit::Slice => {}
            Exit::Hook(_) => recorder.look(machine.cpu(), machine.space()),
            Exit::Syscall => {
                recorder.leave(machine.cpu());
                calls += 1;
                if calls == 2 {
                    break;
                }
                machine.cpu_mut().set_gpr(Gpr::Rax, CODE);
                recorder.resume(machine.cpu());
            }
            other => panic!("{other:?}"),
        }
    }
    let finished = recorder.finish(machine.cpu(), end());
    let Some(Ok((_, file))) = &finished.trace else {
        panic!("there is no trace");
    };
    let text = std::str::from_utf8(file).expect("ASCII");
    let records = text.lines().map(|line| decode(line).expect("a record"));
    (records.collect(), finished)
}

/// @brief The blocks of a trace: distance, size, what ended it and where it went.
///
/// @param records The records.
///
/// @return The blocks in order.
fn blocks(records: &[Record]) -> Vec<(u64, u64, &'static str, Option<u64>)> {
    let block = |record: &Record| match record {
        Record::Block(block) => Some((
            block.address - CODE,
            block.size,
            block.exit.name(),
            block.to.map(|to| to - CODE),
        )),
        _ => None,
    };
    records.iter().filter_map(block).collect()
}

/// @brief The blocks that the program has.
const BLOCKS: [(u64, u64, &str, Option<u64>); 4] = [
    (0, 9, "conditional", Some(5)),
    (5, 4, "conditional", Some(5)),
    (5, 0x15, "system_call", None),
    (0x1a, 2, "return", Some(0)),
];

#[test]
fn the_blocks_are_those_of_the_program() {
    let (records, finished) = run::<Branches>(Detail::Blocks, 1 << 20, 1000);
    assert_eq!(blocks(&records), BLOCKS);
    assert_eq!(records.len(), 2 + BLOCKS.len());
    let covered: Vec<_> = finished
        .coverage
        .blocks()
        .map(|(address, size)| (address - CODE, size))
        .collect();
    assert_eq!(covered, BLOCKS.map(|(address, size, ..)| (address, size)));
}

#[test]
fn what_is_not_observed_is_not_in_the_trace() {
    let (records, finished) = run::<Quiet>(Detail::Calls, 1 << 20, 1000);
    assert_eq!(records.len(), 2);
    assert_eq!(finished.coverage.blocks().count(), 0);
    // The coverage does not add blocks to a trace that has none.
    let (records, finished) = run::<Branches>(Detail::Calls, 1 << 20, 1000);
    assert_eq!(records.len(), 2);
    assert_eq!(finished.coverage.blocks().count(), BLOCKS.len());
}

/// @brief An instruction as text, to compare: its distance, its bytes, how many
/// times, what it wrote and the registers that it changed.
///
/// @param record The record.
///
/// @return The text. `None` if it is not an instruction.
fn instruction(record: &Record) -> Option<String> {
    let Record::Instruction(it) = record else {
        return None;
    };
    let mut text = format!(
        "{:02x} {:02x?} x{}",
        it.address - CODE,
        it.code.as_bytes(),
        it.times
    );
    if let Some(span) = it.write {
        write!(text, " [{:x}+{}]", span.address, span.length).expect("a String takes it");
    }
    for (name, value) in it.registers.iter() {
        write!(text, " {name}={value:x}").expect("a String takes it");
    }
    Some(text)
}

#[test]
fn each_instruction_has_what_it_changed() {
    let (records, _) = run::<Everything>(Detail::Instructions, 1 << 20, 1000);
    assert_eq!(blocks(&records), BLOCKS);
    let seen: Vec<_> = records.iter().filter_map(instruction).collect();
    let expected = [
        "00 [b9, 03, 00, 00, 00] x1 rcx=3",
        "05 [ff, c9] x1 rcx=2",
        "07 [75, fc] x1",
        "05 [ff, c9] x1 rcx=1",
        "07 [75, fc] x1",
        "05 [ff, c9] x1 rcx=0 rflags=246",
        "07 [75, fc] x1",
        "09 [bf, 00, 01, 40, 00] x1 rdi=400100",
        "0e [b9, 04, 00, 00, 00] x1 rcx=4",
        // The four iterations are one record.
        "13 [f3, aa] x4 [400100+4] rcx=0 rdi=400104",
        "15 [75, 01] x1",
        "17 [90] x1",
        "18 [0f, 05] x1 rcx=40001a r11=246",
        // What the kernel changed is not of the next instruction.
        "1a [50] x1 [401ff8+8] rsp=401ff8",
        "1b [c3] x1 rsp=402000",
        "00 [b9, 03, 00, 00, 00] x1 rcx=3",
    ];
    assert_eq!(seen[..expected.len()], expected);
    assert_eq!(seen.len(), 28);
    // A block comes after its last instruction.
    let position = |wanted: fn(&Record) -> bool| records.iter().position(wanted);
    let block = position(|record| matches!(record, Record::Block(_)));
    assert_eq!(block, Some(4));
}

#[test]
fn the_slices_do_not_change_a_trace() {
    let hash = |slice| {
        let (_, finished) = run::<Everything>(Detail::Instructions, 1 << 20, slice);
        let Some(Ok((written, _))) = finished.trace else {
            panic!("there is no trace");
        };
        written.hash
    };
    let usual = hash(1000);
    for slice in 1..8 {
        assert_eq!(hash(slice), usual, "{slice}");
    }
}

#[test]
fn the_coverage_is_whole_when_the_trace_is_cut() {
    let (records, finished) = run::<Everything>(Detail::Instructions, 1200, 1000);
    assert!(matches!(records.last(), Some(Record::Cut { limit: 1200 })));
    assert!(blocks(&records).len() < BLOCKS.len());
    assert_eq!(finished.coverage.blocks().count(), BLOCKS.len());
}

#[test]
fn the_cache_of_instructions_does_not_change_the_trace() {
    let without = || {
        let mut machine = machine();
        machine.set_cache(0);
        machine
    };
    let most = u64::MAX;
    for (one, other) in [
        (
            run::<Branches>(Detail::Blocks, most, most),
            record_with::<Branches>(without(), Detail::Blocks, most, 1),
        ),
        (
            run::<Everything>(Detail::Instructions, most, most),
            record_with::<Everything>(without(), Detail::Instructions, most, 1),
        ),
    ] {
        assert_eq!(one.0, other.0);
        let hash = |finished: Finished<Vec<u8>>| {
            let written = finished.trace.map(|trace| trace.expect("it was written").0);
            written.map(|written| written.hash)
        };
        assert_eq!(hash(one.1), hash(other.1));
    }
}

#[test]
fn an_instruction_shows_the_vector_register_that_it_changes() {
    // mov eax, 5; movd xmm3, eax; movd xmm3, eax; syscall; syscall
    let code = b"\xb8\x05\0\0\0\x66\x0f\x6e\xd8\x66\x0f\x6e\xd8\x0f\x05\x0f\x05";
    let mut machine = machine();
    machine.parts_mut().1.write(CODE, code).expect("mapped");
    let most = u64::MAX;
    let (records, _) = record_with::<Everything>(machine, Detail::Instructions, most, most);
    let vectors: Vec<Vec<_>> = records
        .iter()
        .filter_map(|record| match record {
            Record::Instruction(it) => Some(it.registers.vectors().collect()),
            _ => None,
        })
        .take(3)
        .collect();
    assert_eq!(vectors, [vec![], vec![("xmm3", 5)], vec![]]);
}
