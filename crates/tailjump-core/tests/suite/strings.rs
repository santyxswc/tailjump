/*
 * @file strings.rs
 * @brief String instructions, one element at a time.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief String instructions, one element at a time.

use tailjump_core::cpu::Flags;
use tailjump_core::exec::Step;
use tailjump_core::inst::Width::{self, W8, W16, W32, W64};
use tailjump_core::inst::{Gpr, Inst, Mem, Mnemonic, Operand, Repeat, Segment};

use crate::machine::{CODE, DATA, Machine, ROM, at, inst, page_fault, reg};
use crate::support::{denied, unmapped};
use tailjump_core::mem::Access;

/// @brief A string instruction as a decoder gives it.
///
/// @param mnemonic The operation.
///
/// @param width Size of the element.
///
/// @param address_width Size of the pointers and of the counter.
///
/// @param repeat The prefix.
///
/// @return The instruction.
fn string(mnemonic: Mnemonic, width: Width, address_width: Width, repeat: Repeat) -> Inst {
    let element = |base| {
        Operand::Mem(Mem {
            address_width,
            ..at(base, width)
        })
    };
    let (to, from) = (element(Gpr::Rdi), element(Gpr::Rsi));
    let accumulator = reg(Gpr::Rax, width);
    let operands = match mnemonic {
        Mnemonic::Movs => [to, from],
        Mnemonic::Stos => [to, accumulator],
        Mnemonic::Lods => [accumulator, from],
        Mnemonic::Cmps => [from, to],
        _ => [accumulator, to],
    };
    inst(mnemonic, width, &operands).with_repeat(repeat)
}

/// @brief RCX, RSI and RDI.
///
/// @param machine The machine.
///
/// @return The three values.
fn counters(machine: &Machine) -> [u64; 3] {
    [Gpr::Rcx, Gpr::Rsi, Gpr::Rdi].map(|gpr| machine.gpr(gpr))
}

#[test]
fn one_element_in_both_directions() {
    const VALUE: u64 = 0x8877_6655_4433_2211;
    let (source, target) = (DATA + 0x100, DATA + 0x200);
    for width in Width::ALL {
        for (flags, step) in [(Flags::NONE, 1), (Flags::DF, -1)] {
            let step = step * i64::from(width.bytes());
            let start = Machine::new()
                .with(&[
                    (Gpr::Rcx, 5),
                    (Gpr::Rsi, source),
                    (Gpr::Rdi, target),
                    (Gpr::Rax, u64::MAX),
                ])
                .with_memory(source, VALUE)
                .with_flags(flags);
            let moved = |address: u64| address.wrapping_add_signed(step);
            let element = VALUE & width.mask();
            for (name, pointers, memory, rax) in [
                (
                    Mnemonic::Movs,
                    [moved(source), moved(target)],
                    element,
                    u64::MAX,
                ),
                (
                    Mnemonic::Stos,
                    [source, moved(target)],
                    width.mask(),
                    u64::MAX,
                ),
                (Mnemonic::Scas, [source, moved(target)], 0, u64::MAX),
                (Mnemonic::Cmps, [moved(source), moved(target)], 0, u64::MAX),
                (Mnemonic::Lods, [moved(source), target], 0, {
                    let kept = if width == W32 { 0 } else { !width.mask() };
                    kept | element
                }),
            ] {
                let mut machine = start.clone();
                machine.run(&string(name, width, W64, Repeat::Once));
                assert_eq!(counters(&machine), [5, pointers[0], pointers[1]]);
                assert_eq!(machine.peek(target), memory, "{name} {width:?}");
                assert_eq!(machine.gpr(Gpr::Rax), rax, "{name} {width:?}");
                if !matches!(name, Mnemonic::Cmps | Mnemonic::Scas) {
                    assert_eq!(machine.cpu.flags(), flags);
                }
            }
        }
    }
}

#[test]
fn a_repetition_does_one_element_for_each_call() {
    for repeat in [Repeat::Rep, Repeat::Repne] {
        let movs = string(Mnemonic::Movs, W16, W64, repeat);
        let mut machine = Machine::new()
            .with(&[(Gpr::Rcx, 3), (Gpr::Rsi, DATA), (Gpr::Rdi, DATA + 0x100)])
            .with_memory(DATA, 0x4444_3333_2222_1111);
        for (step, rip, count, copied) in [
            (Step::Repeating, CODE, 2, 0x1111),
            (Step::Repeating, CODE, 1, 0x2222_1111),
            (Step::Finished, CODE + 3, 0, 0x3333_2222_1111),
        ] {
            assert_eq!(machine.execute(&movs), Ok(step));
            assert_eq!(machine.cpu.rip(), rip);
            assert_eq!(machine.gpr(Gpr::Rcx), count);
            assert_eq!(machine.peek(DATA + 0x100), copied);
        }
        assert_eq!(counters(&machine), [0, DATA + 6, DATA + 0x106]);
    }
}

#[test]
fn a_count_of_zero_does_nothing() {
    for name in [
        Mnemonic::Movs,
        Mnemonic::Stos,
        Mnemonic::Lods,
        Mnemonic::Cmps,
        Mnemonic::Scas,
    ] {
        for (width, count) in [(W64, 0), (W32, 0xffff_ffff_0000_0000)] {
            // The pointers are not valid, and nothing looks at them.
            let mut machine = Machine::new()
                .with(&[(Gpr::Rcx, count), (Gpr::Rsi, 1), (Gpr::Rdi, 1)])
                .with_flags(Flags::ALL);
            let mut expected = machine.cpu.clone();
            machine.run(&string(name, W8, width, Repeat::Rep));
            expected.set_rip(machine.cpu.rip());
            expected.set_time_stamp(1);
            assert_eq!(machine.cpu, expected);
        }
    }
}

#[test]
fn the_prefix_67_uses_the_lower_halves() {
    let above = 0xabcd_0000_0000_0000;
    let mut machine = Machine::new().with(&[
        (Gpr::Rcx, above | 2),
        (Gpr::Rsi, above | DATA),
        (Gpr::Rdi, above | (DATA + 0x100)),
    ]);
    let movs = string(Mnemonic::Movs, W64, W32, Repeat::Rep);
    assert_eq!(machine.execute(&movs), Ok(Step::Repeating));
    assert_eq!(counters(&machine), [1, DATA + 8, DATA + 0x108]);
    assert_eq!(machine.execute(&movs), Ok(Step::Finished));

    // A pointer wraps inside its 32 bits.
    let mut machine = Machine::new().with(&[(Gpr::Rdi, 0)]).with_flags(Flags::DF);
    machine.cpu.set_segment_base(Segment::Gs, DATA);
    let from = Mem {
        segment: Some(Segment::Gs),
        address_width: W32,
        ..at(Gpr::Rsi, W8)
    };
    let lods = inst(Mnemonic::Lods, W8, &[reg(Gpr::Rax, W8), Operand::Mem(from)]);
    machine.cpu.set_gpr(Gpr::Rsi, 0);
    machine.run(&lods);
    assert_eq!(machine.gpr(Gpr::Rsi), 0xffff_ffff);
}

#[test]
fn scas_stops_at_the_condition() {
    // al is 7, and the string is 7 7 9 7.
    let start = Machine::new()
        .with(&[(Gpr::Rcx, 4), (Gpr::Rdi, DATA), (Gpr::Rax, 7)])
        .with_memory(DATA, 0x0709_0707);
    for (repeat, start_at, steps, count) in [
        (Repeat::Rep, 0, 3, 1),
        (Repeat::Repne, 0, 1, 3),
        (Repeat::Repne, 2, 2, 2),
        (Repeat::Rep, 3, 2, 2),
    ] {
        let mut machine = start.clone().with(&[(Gpr::Rdi, DATA + start_at)]);
        let scas = string(Mnemonic::Scas, W8, W64, repeat);
        for _ in 1..steps {
            assert_eq!(machine.execute(&scas), Ok(Step::Repeating));
        }
        machine.run(&scas);
        assert_eq!(counters(&machine)[0], count, "{repeat:?} {start_at}");
        assert_eq!(counters(&machine)[2], DATA + start_at + steps);
        let equal = machine.cpu.flags().contains(Flags::ZF);
        assert_eq!(equal, repeat == Repeat::Repne);
    }
    // The count can end it first, with the condition still true.
    let mut machine = start.with(&[(Gpr::Rcx, 1)]);
    machine.run(&string(Mnemonic::Scas, W8, W64, Repeat::Rep));
    assert!(machine.cpu.flags().contains(Flags::ZF));
}

#[test]
fn cmps_subtracts_the_second_string_from_the_first() {
    // 7 7 9 and 7 7 8.
    let start = Machine::new()
        .with(&[(Gpr::Rcx, 3), (Gpr::Rsi, DATA), (Gpr::Rdi, DATA + 8)])
        .with_memory(DATA, 0x0009_0707)
        .with_memory(DATA + 8, 0x0008_0707);
    let mut machine = start.clone();
    let equal = string(Mnemonic::Cmps, W8, W64, Repeat::Rep);
    assert_eq!(machine.execute(&equal), Ok(Step::Repeating));
    assert_eq!(machine.execute(&equal), Ok(Step::Repeating));
    machine.run(&equal);
    assert_eq!(counters(&machine), [0, DATA + 3, DATA + 11]);
    let flags = machine.cpu.flags();
    assert!(!flags.contains(Flags::ZF) && !flags.contains(Flags::CF));

    // The other way round there is a borrow.
    let mut machine = start.with(&[(Gpr::Rsi, DATA + 10), (Gpr::Rdi, DATA + 2)]);
    let different = string(Mnemonic::Cmps, W8, W64, Repeat::Repne);
    assert_eq!(machine.execute(&different), Ok(Step::Repeating));
    assert!(machine.cpu.flags().contains(Flags::CF));
    // What follows both is equal, and that stops this one.
    machine.run(&different);
    assert_eq!(counters(&machine)[0], 1);

    // Each side can fault. If both do, the exception is about the second one.
    let start = Machine::new().with(&[(Gpr::Rcx, 1)]);
    for (rsi, rdi) in [(DATA - 1, DATA), (DATA, DATA - 1), (DATA - 2, DATA - 1)] {
        let mut machine = start.clone().with(&[(Gpr::Rsi, rsi), (Gpr::Rdi, rdi)]);
        assert_eq!(machine.refuse(&equal), page_fault(unmapped(DATA - 1)));
    }
}

#[test]
fn a_fault_in_the_middle_keeps_the_elements_before_it() {
    let last = ROM - 4;
    let mut machine = Machine::new().with(&[(Gpr::Rcx, 3), (Gpr::Rdi, last), (Gpr::Rax, 9)]);
    let stos = string(Mnemonic::Stos, W32, W64, Repeat::Rep);
    assert_eq!(machine.execute(&stos), Ok(Step::Repeating));
    let error = machine.refuse(&stos);
    assert_eq!(error, page_fault(denied(ROM, Access::Write)));
    assert_eq!(counters(&machine)[0], 2);
    assert_eq!((machine.gpr(Gpr::Rdi), machine.cpu.rip()), (ROM, CODE));
    assert_eq!(machine.peek(last) & 0xffff_ffff, 9);
}

#[test]
fn each_side_of_a_copy_can_fault() {
    let start = Machine::new().with(&[(Gpr::Rcx, 3)]);
    let movs = string(Mnemonic::Movs, W64, W64, Repeat::Rep);
    for (rsi, rdi, fault) in [
        (DATA, ROM, denied(ROM, Access::Write)),
        (DATA, ROM - 4, denied(ROM, Access::Write)),
        (DATA - 4, DATA, unmapped(DATA - 4)),
        (ROM + 0xffc, DATA, unmapped(ROM + 0x1000)),
    ] {
        let mut machine = start.clone().with(&[(Gpr::Rsi, rsi), (Gpr::Rdi, rdi)]);
        assert_eq!(machine.refuse(&movs), page_fault(fault));
    }
}
