/*
 * @file arithmetic.rs
 * @brief Addition, subtraction and logic: results and flags.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Addition, subtraction and logic: results and flags.

use tailjump_core::cpu::Flags;
use tailjump_core::inst::Width::{self, W8, W16, W32, W64};
use tailjump_core::inst::{Gpr, Mnemonic, Operand};

use crate::machine::{DATA, Machine, at, high, inst, reg};

const NONE: Flags = Flags::NONE;
const CF: Flags = Flags::CF;
const PF: Flags = Flags::PF;
const AF: Flags = Flags::AF;
const ZF: Flags = Flags::ZF;
const SF: Flags = Flags::SF;
const OF: Flags = Flags::OF;

/// @brief Joins flags.
///
/// @param flags The flags.
///
/// @return The set.
fn set(flags: &[Flags]) -> Flags {
    flags.iter().fold(NONE, |all, flag| all | *flag)
}

/// @brief Executes `op a, b` with registers and with memory as destination.
///
/// @param mnemonic The operation.
///
/// @param width The size.
///
/// @param a The destination.
///
/// @param b The source.
///
/// @param before The flags before it.
///
/// @return The destination and the flags after it.
fn both(mnemonic: Mnemonic, width: Width, a: u64, b: u64, before: Flags) -> (u64, Flags) {
    let values = [(Gpr::Rax, a), (Gpr::Rbx, DATA), (Gpr::Rcx, b)];
    let mut machine = Machine::new().with(&values).with_flags(before);
    let mut other = machine.clone().with_memory(DATA, a);
    let from = reg(Gpr::Rcx, width);
    machine.run(&inst(mnemonic, width, &[reg(Gpr::Rax, width), from]));
    let memory = Operand::Mem(at(Gpr::Rbx, width));
    other.run(&inst(mnemonic, width, &[memory, from]));
    let result = machine.gpr(Gpr::Rax) & width.mask();
    assert_eq!(other.peek(DATA) & width.mask(), result);
    assert_eq!(other.cpu.flags(), machine.cpu.flags());
    (result, machine.cpu.flags())
}

#[test]
fn edges_of_each_width() {
    use Mnemonic::{Adc, Add, And, Cmp, Or, Sbb, Sub, Test, Xor};
    let borrow = set(&[CF, PF, AF, SF]);
    for width in Width::ALL {
        let max = width.mask();
        let (top, most) = (max ^ (max >> 1), max >> 1);
        for (name, a, b, before, result, after) in [
            (Add, 0, 0, Flags::STATUS, 0, set(&[PF, ZF])),
            (Add, max, 1, NONE, 0, set(&[CF, PF, AF, ZF])),
            (Add, most, 1, NONE, top, {
                // The low byte of the result is only odd when it is all of it.
                let parity = PF.when(width != W8);
                set(&[AF, SF, OF, parity])
            }),
            (Add, top, top, NONE, 0, set(&[CF, PF, ZF, OF])),
            (Add, 1, 2, CF, 3, PF),
            (Adc, 1, 2, NONE, 3, PF),
            (Adc, 1, 2, CF, 4, NONE),
            (Adc, max, 0, CF, 0, set(&[CF, PF, AF, ZF])),
            (Adc, max, max, CF, max, borrow),
            (Adc, 7, 8, CF, 16, AF),
            (Sub, 0, 1, NONE, max, borrow),
            (Sub, 5, 5, Flags::STATUS, 0, set(&[PF, ZF])),
            (
                Sub,
                top,
                1,
                NONE,
                most,
                set(&[PF.when(width != W8), AF, OF]),
            ),
            (Sub, 0x10, 1, NONE, 0xf, set(&[PF, AF])),
            (Sbb, 0, 0, CF, max, borrow),
            (Sbb, 0, max, CF, 0, set(&[CF, PF, AF, ZF])),
            (Sbb, 3, 1, CF, 1, NONE),
            (Sbb, 3, 1, NONE, 2, NONE),
            (Cmp, 0, 1, NONE, 0, borrow),
            (Cmp, 9, 9, CF, 9, set(&[PF, ZF])),
            (And, max, top, Flags::STATUS, top, SF | PF.when(width != W8)),
            (And, 0x0f, 0xf0 & most, NONE, 0, set(&[PF, ZF])),
            (Or, 0, 0, Flags::STATUS, 0, set(&[PF, ZF])),
            (Or, 1, 2, NONE, 3, PF),
            (Xor, max, max, Flags::STATUS, 0, set(&[PF, ZF])),
            (Xor, max, 0, NONE, max, set(&[PF, SF])),
            (Test, max, 1, CF, max, NONE),
            (Test, 1, 2, NONE, 1, set(&[PF, ZF])),
        ] {
            let got = both(name, width, a, b, before);
            assert_eq!(got, (result, after), "{name} {width:?} {a:#x}, {b:#x}");
        }
    }
}

/// @brief Computes an 8-bit sum or difference with numbers that do not wrap.
///
/// @param a The first number.
///
/// @param b The second one.
///
/// @param carry One or zero.
///
/// @param sign 1 to add, -1 to subtract.
///
/// @return The result and the flags, from their definitions.
fn naive(a: u8, b: u8, carry: bool, sign: i32) -> (u64, Flags) {
    let calculate = |a: i32, b: i32| a + sign * (b + i32::from(carry));
    let unsigned = calculate(a.into(), b.into());
    let signed = calculate(a.cast_signed().into(), b.cast_signed().into());
    let nibble = calculate((a & 15).into(), (b & 15).into());
    let result = u8::try_from(unsigned & 255).expect("one byte");
    let flags = set(&[
        CF.when(!(0..256).contains(&unsigned)),
        OF.when(!(-128..128).contains(&signed)),
        AF.when(!(0..16).contains(&nibble)),
        ZF.when(result == 0),
        SF.when(result.cast_signed() < 0),
        PF.when((0..8).filter(|bit| result >> bit & 1 == 1).count() % 2 == 0),
    ]);
    (result.into(), flags)
}

#[test]
fn every_sum_and_difference_of_a_byte() {
    let (al, cl) = (reg(Gpr::Rax, W8), reg(Gpr::Rcx, W8));
    let mut machine = Machine::new();
    let mut check = |name, a: u8, b: u8, carry: bool, expected: (u64, Flags)| {
        let pair = inst(name, W8, &[al, cl]);
        let one = inst(name, W8, &[al]);
        let single = matches!(name, Mnemonic::Neg | Mnemonic::Inc | Mnemonic::Dec);
        machine.cpu.set_gpr(Gpr::Rax, a.into());
        machine.cpu.set_gpr(Gpr::Rcx, b.into());
        machine.cpu.set_flags(CF.when(carry) | Flags::DF);
        machine.run(if single { &one } else { &pair });
        let got = (machine.gpr(Gpr::Rax), machine.cpu.flags());
        let expected = (expected.0, expected.1 | Flags::DF);
        assert_eq!(got, expected, "{name} {a:#x}, {b:#x}, {carry}");
    };
    for a in 0..=255 {
        for b in 0..=255 {
            for carry in [false, true] {
                check(Mnemonic::Add, a, b, carry, naive(a, b, false, 1));
                check(Mnemonic::Adc, a, b, carry, naive(a, b, carry, 1));
                check(Mnemonic::Sub, a, b, carry, naive(a, b, false, -1));
                check(Mnemonic::Sbb, a, b, carry, naive(a, b, carry, -1));
                let (_, flags) = naive(a, b, false, -1);
                check(Mnemonic::Cmp, a, b, carry, (a.into(), flags));
            }
        }
        for carry in [false, true] {
            check(Mnemonic::Neg, a, 0, carry, naive(0, a, false, -1));
            for (name, sign) in [(Mnemonic::Inc, 1), (Mnemonic::Dec, -1)] {
                let (result, flags) = naive(a, 1, false, sign);
                let flags = flags.without(CF) | CF.when(carry);
                check(name, a, 0, carry, (result, flags));
            }
        }
    }
}

#[test]
fn one_operand_in_each_width() {
    for width in Width::ALL {
        let max = width.mask();
        let top = max ^ (max >> 1);
        let parity = PF.when(width != W8);
        for (name, a, before, result, after) in [
            (Mnemonic::Inc, max, NONE, 0, set(&[PF, AF, ZF])),
            (Mnemonic::Inc, max, CF, 0, set(&[CF, PF, AF, ZF])),
            (
                Mnemonic::Inc,
                max >> 1,
                NONE,
                top,
                set(&[AF, SF, OF, parity]),
            ),
            (Mnemonic::Dec, 0, NONE, max, set(&[PF, AF, SF])),
            (Mnemonic::Dec, top, CF, max >> 1, set(&[CF, AF, OF, parity])),
            (Mnemonic::Neg, 0, CF, 0, set(&[PF, ZF])),
            (Mnemonic::Neg, 1, NONE, max, set(&[CF, PF, AF, SF])),
            (Mnemonic::Neg, top, NONE, top, set(&[CF, SF, OF, parity])),
            (Mnemonic::Not, 0, Flags::ALL, max, Flags::ALL),
            (Mnemonic::Not, max, NONE, 0, NONE),
        ] {
            let mut machine = Machine::new()
                .with(&[(Gpr::Rbx, DATA)])
                .with_memory(DATA, a)
                .with_flags(before);
            machine.run(&inst(name, width, &[Operand::Mem(at(Gpr::Rbx, width))]));
            let got = (machine.peek(DATA), machine.cpu.flags());
            assert_eq!(got, (result, after), "{name} {width:?} {a:#x}");
        }
    }
}

#[test]
fn the_rest_of_the_register_follows_the_width() {
    let ones = u64::MAX;
    for (to, width, after) in [
        (reg(Gpr::Rax, W8), W8, 0xffff_ffff_ffff_ff00),
        (high(Gpr::Rax), W8, 0xffff_ffff_ffff_00ff),
        (reg(Gpr::Rax, W16), W16, 0xffff_ffff_ffff_0000),
        (reg(Gpr::Rax, W32), W32, 0),
        (reg(Gpr::Rax, W64), W64, 0),
    ] {
        let mut machine = Machine::new().with(&[(Gpr::Rax, ones)]);
        machine.run(&inst(Mnemonic::Add, width, &[to, Operand::Imm(1)]));
        assert_eq!(machine.gpr(Gpr::Rax), after, "{to:?}");
        assert!(machine.cpu.flags().contains(CF | ZF));
    }
}

#[test]
fn an_immediate_is_extended_and_a_source_can_be_memory() {
    let mut machine = Machine::new().with(&[(Gpr::Rax, 5)]);
    let to = reg(Gpr::Rax, W64);
    machine.run(&inst(Mnemonic::Add, W64, &[to, Operand::Imm(-2)]));
    assert_eq!(machine.gpr(Gpr::Rax), 3);

    let mut machine = Machine::new()
        .with(&[(Gpr::Rbx, DATA), (Gpr::Rax, 0xff00)])
        .with_memory(DATA, 0x0ff0);
    let from = Operand::Mem(at(Gpr::Rbx, W16));
    machine.run(&inst(Mnemonic::Xor, W16, &[reg(Gpr::Rax, W16), from]));
    assert_eq!(machine.gpr(Gpr::Rax), 0xf0f0);
    // ah and al are different operands of one register.
    machine.run(&inst(
        Mnemonic::Sub,
        W8,
        &[high(Gpr::Rax), reg(Gpr::Rax, W8)],
    ));
    assert_eq!(machine.gpr(Gpr::Rax), 0x00f0);
}
