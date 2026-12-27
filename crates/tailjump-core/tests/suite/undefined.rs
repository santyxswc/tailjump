/*
 * @file undefined.rs
 * @brief What is undefined, and what is produced for it.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief What is undefined, and what is produced for it.

use tailjump_core::cpu::Flags;
use tailjump_core::exec::{Undefined, undefined};
use tailjump_core::inst::Width::{self, W8, W16, W32, W64};
use tailjump_core::inst::{Gpr, Mnemonic, Operand};

use crate::machine::{DATA, Machine, fixed, inst, reg};

const NONE: Flags = Flags::NONE;
const CF: Flags = Flags::CF;
const AF: Flags = Flags::AF;
const OF: Flags = Flags::OF;
const STATUS: Flags = Flags::STATUS;

/// @brief Asks what is undefined after an instruction, and executes it.
///
/// @param machine Where.
///
/// @param mnemonic The operation.
///
/// @param width The size.
///
/// @param operands The operands.
///
/// @return The undefined flags, whether the destination is undefined, and the
/// machine after it.
fn after(
    mut machine: Machine,
    mnemonic: Mnemonic,
    width: Width,
    operands: &[Operand],
) -> (Flags, bool, Machine) {
    let inst = inst(mnemonic, width, operands);
    let Undefined { flags, destination } = undefined(&inst, &machine.cpu, &machine.space);
    machine.run(&inst);
    (flags, destination, machine)
}

#[test]
fn shifts_depend_on_the_count() {
    use Mnemonic::{Rol, Ror, Sar, Shl, Shld, Shr, Shrd};
    let (rax, rbx, cl) = (reg(Gpr::Rax, W64), reg(Gpr::Rbx, W64), reg(Gpr::Rcx, W8));
    for (name, width, count, flags, destination) in [
        (Shl, W8, 0, NONE, false),
        (Shl, W8, 1, AF, false),
        (Shl, W8, 7, AF | OF, false),
        (Shl, W8, 8, AF | OF | CF, false),
        (Shr, W16, 16, AF | OF | CF, false),
        (Shr, W32, 31, AF | OF, false),
        (Shr, W32, 32, NONE, false),
        (Shr, W32, 33, AF, false),
        (Shl, W64, 63, AF | OF, false),
        (Shl, W64, 64, NONE, false),
        (Sar, W8, 1, AF, false),
        (Sar, W8, 31, AF | OF, false),
        (Rol, W8, 0, NONE, false),
        (Rol, W8, 1, NONE, false),
        (Ror, W8, 9, OF, false),
        (Ror, W64, 63, OF, false),
        (Shld, W16, 0, NONE, false),
        (Shld, W16, 1, AF, false),
        (Shrd, W16, 16, AF | OF, false),
        (Shrd, W16, 17, STATUS, true),
        (Shld, W16, 31, STATUS, true),
        (Shld, W32, 31, AF | OF, false),
        (Shrd, W64, 63, AF | OF, false),
        (Shrd, W64, 65, AF, false),
    ] {
        let double = matches!(name, Shld | Shrd);
        for by in [cl, Operand::Imm(count)] {
            let operands = if double {
                vec![rax, rbx, by]
            } else {
                vec![rax, by]
            };
            let machine = Machine::new().with(&[(Gpr::Rcx, count.cast_unsigned())]);
            let got = undefined(&inst(name, width, &operands), &machine.cpu, &machine.space);
            let expected = Undefined { flags, destination };
            assert_eq!(got, expected, "{name} {width:?} {count}");
        }
    }
}

#[test]
fn the_other_instructions() {
    let (rax, rcx) = (reg(Gpr::Rax, W64), reg(Gpr::Rcx, W64));
    let sources = STATUS.without(Flags::ZF);
    for (name, width, operands, flags, destination) in [
        (Mnemonic::And, W64, vec![rax, rcx], AF, false),
        (Mnemonic::Or, W64, vec![rax, rcx], AF, false),
        (Mnemonic::Xor, W64, vec![rax, rcx], AF, false),
        (Mnemonic::Test, W64, vec![rax, rcx], AF, false),
        (
            Mnemonic::Mul,
            W64,
            vec![rcx],
            STATUS.without(CF | OF),
            false,
        ),
        (
            Mnemonic::Imul,
            W64,
            vec![rax, rcx],
            STATUS.without(CF | OF),
            false,
        ),
        (Mnemonic::Div, W64, vec![rcx], STATUS, false),
        (Mnemonic::Idiv, W64, vec![rcx], STATUS, false),
        (
            Mnemonic::Btr,
            W64,
            vec![rax, rcx],
            sources.without(CF),
            false,
        ),
        (
            Mnemonic::Bsr,
            W64,
            vec![rax, fixed(DATA, W64)],
            sources,
            true,
        ),
        (Mnemonic::Cmpxchg, W64, vec![rax, rcx], NONE, false),
        (Mnemonic::Xadd, W64, vec![rax, rcx], NONE, false),
        (
            Mnemonic::Bt,
            W64,
            vec![rax, rcx],
            sources.without(CF),
            false,
        ),
        (Mnemonic::Bsf, W64, vec![rax, rcx], sources, false),
        (
            Mnemonic::Bsf,
            W64,
            vec![rax, fixed(DATA, W64)],
            sources,
            true,
        ),
        // It faults, so there is nothing to say about the destination.
        (Mnemonic::Bsf, W64, vec![rax, fixed(8, W64)], sources, false),
        (Mnemonic::Bswap, W16, vec![reg(Gpr::Rax, W16)], NONE, true),
        (Mnemonic::Bswap, W32, vec![reg(Gpr::Rax, W32)], NONE, false),
        (Mnemonic::Add, W64, vec![rax, rcx], NONE, false),
        (Mnemonic::Not, W64, vec![rax], NONE, false),
        (
            Mnemonic::Scas,
            W64,
            vec![rax, fixed(DATA, W64)],
            NONE,
            false,
        ),
    ] {
        let machine = Machine::new();
        let got = undefined(&inst(name, width, &operands), &machine.cpu, &machine.space);
        assert_eq!(got, Undefined { flags, destination }, "{name} {width:?}");
    }
    assert_eq!(Undefined::default(), Undefined::NOTHING);
}

#[test]
fn undefined_flags_are_those_that_were_measured() {
    let (rax, rbx) = (reg(Gpr::Rax, W64), reg(Gpr::Rbx, W64));
    let start = Machine::new().with(&[(Gpr::Rax, 0x4000_0000_0000_0001), (Gpr::Rbx, 1)]);
    let kept = Flags::PF | AF | Flags::ZF | Flags::SF;
    for before in [NONE, STATUS] {
        for (name, operands, produced) in [
            (Mnemonic::And, vec![rax, rbx], NONE),
            (Mnemonic::Shl, vec![rax, Operand::Imm(2)], AF | OF),
            (Mnemonic::Shl, vec![rax, Operand::Imm(3)], AF),
            (Mnemonic::Shr, vec![rax, Operand::Imm(2)], AF),
            (Mnemonic::Sar, vec![rax, Operand::Imm(2)], AF),
            (Mnemonic::Shld, vec![rax, rbx, Operand::Imm(2)], AF | OF),
            (Mnemonic::Shrd, vec![rax, rbx, Operand::Imm(2)], AF | OF),
            (Mnemonic::Mul, vec![rbx], before.without(CF | OF)),
            (
                Mnemonic::Bt,
                vec![rax, Operand::Imm(1)],
                before.without(CF | Flags::ZF),
            ),
            (Mnemonic::Bsf, vec![rax, rbx], before.without(Flags::ZF)),
        ] {
            let machine = start.clone().with_flags(before);
            let (mask, _, machine) = after(machine, name, W64, &operands);
            let got = Flags::from_bits(machine.cpu.flags().bits() & mask.bits());
            assert_eq!(got, produced, "{name} from {before}");
        }
        let machine = start.clone().with_flags(before).with(&[(Gpr::Rdx, 0)]);
        let (_, _, machine) = after(machine, Mnemonic::Div, W64, &[rbx]);
        assert_eq!(machine.cpu.flags(), before.without(kept) | AF);
    }
}

#[test]
fn a_double_shift_beyond_the_width_uses_its_source_twice() {
    let (ax, bx) = (reg(Gpr::Rax, W16), reg(Gpr::Rbx, W16));
    for (name, count, result) in [
        (Mnemonic::Shld, 20, 0x5678 << 4 & 0xffff | 0x5),
        (Mnemonic::Shrd, 20, 0x5678 >> 4 | 0x8000),
    ] {
        let machine = Machine::new().with(&[(Gpr::Rax, 0x1234), (Gpr::Rbx, 0x5678)]);
        let operands = [ax, bx, Operand::Imm(count)];
        let (_, destination, machine) = after(machine, name, W16, &operands);
        assert!(destination);
        assert_eq!(machine.gpr(Gpr::Rax), result);
        let flags = machine.cpu.flags();
        assert!(flags.contains(AF) && !flags.contains(CF), "{flags}");
        assert_eq!(flags.contains(OF), name == Mnemonic::Shrd);
    }
}
