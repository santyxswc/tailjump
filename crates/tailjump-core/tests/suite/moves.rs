/*
 * @file moves.rs
 * @brief Copies, exchanges, addresses and conditions.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Copies, exchanges, addresses and conditions.

use tailjump_core::cpu::Flags;
use tailjump_core::inst::Width::{W8, W16, W32, W64};
use tailjump_core::inst::{Condition, Gpr, Mem, Mnemonic, Operand, Scale, Segment};

use crate::machine::{DATA, Machine, at, fixed, high, inst, reg};

const VALUE: u64 = 0x8182_8384_8586_8788;

#[test]
fn mov_copies_between_places() {
    for (width, register, memory) in [
        (W8, 0xffff_ffff_ffff_ff88, 0xffff_ffff_ffff_ff88),
        (W16, 0xffff_ffff_ffff_8788, 0xffff_ffff_ffff_8788),
        (W32, 0x8586_8788, 0xffff_ffff_8586_8788),
        (W64, VALUE, VALUE),
    ] {
        let mut machine = Machine::new()
            .with(&[
                (Gpr::Rcx, VALUE),
                (Gpr::Rax, u64::MAX),
                (Gpr::Rdx, u64::MAX),
            ])
            .with_memory(DATA, u64::MAX)
            .with_flags(Flags::ALL);
        let mov = |to, from| inst(Mnemonic::Mov, width, &[to, from]);
        machine.run(&mov(reg(Gpr::Rax, width), reg(Gpr::Rcx, width)));
        machine.run(&mov(fixed(DATA, width), reg(Gpr::Rcx, width)));
        machine.run(&mov(reg(Gpr::Rdx, width), fixed(DATA, width)));
        assert_eq!(machine.gpr(Gpr::Rax), register);
        assert_eq!(machine.gpr(Gpr::Rdx), register);
        assert_eq!(machine.peek(DATA), memory);
        machine.run(&mov(fixed(DATA, width), Operand::Imm(0)));
        assert_eq!(machine.peek(DATA), memory & !width.mask());
        assert_eq!(machine.cpu.flags(), Flags::ALL);
    }
    let mut machine = Machine::new().with(&[(Gpr::Rax, 0), (Gpr::Rcx, 0xff)]);
    machine.run(&inst(
        Mnemonic::Mov,
        W32,
        &[reg(Gpr::Rcx, W32), Operand::Imm(-1)],
    ));
    assert_eq!(
        machine.gpr(Gpr::Rcx),
        0xffff_ffff,
        "not extended to 64 bits"
    );
    machine.run(&inst(Mnemonic::Mov, W8, &[high(Gpr::Rax), high(Gpr::Rcx)]));
    assert_eq!(machine.gpr(Gpr::Rax), 0xff00);
}

#[test]
fn extensions() {
    let ones = u64::MAX;
    for (name, to, from, result) in [
        (Mnemonic::Movzx, W16, W8, 0xffff_ffff_ffff_0088),
        (Mnemonic::Movzx, W32, W8, 0x88),
        (Mnemonic::Movzx, W64, W16, 0x8788),
        (Mnemonic::Movsx, W16, W8, 0xffff_ffff_ffff_ff88),
        (Mnemonic::Movsx, W32, W8, 0xffff_ff88),
        (Mnemonic::Movsx, W64, W8, 0xffff_ffff_ffff_ff88),
        (Mnemonic::Movsx, W64, W16, 0xffff_ffff_ffff_8788),
        (Mnemonic::Movsx, W64, W32, 0xffff_ffff_8586_8788),
        (Mnemonic::Movsx, W32, W32, 0x8586_8788),
    ] {
        let machine = Machine::new()
            .with(&[(Gpr::Rcx, VALUE), (Gpr::Rax, ones)])
            .with_memory(DATA, VALUE);
        for source in [reg(Gpr::Rcx, from), fixed(DATA, from)] {
            let mut machine = machine.clone();
            machine.run(&inst(name, to, &[reg(Gpr::Rax, to), source]));
            assert_eq!(machine.gpr(Gpr::Rax), result, "{name} {to:?} {from:?}");
        }
    }
    for (width, before, after) in [
        (W16, 0xffff_ffff_ffff_0080, 0xffff_ffff_ffff_ff80),
        (W32, 0xffff_ffff_0000_8000, 0xffff_8000),
        (W32, 0xffff_ffff_ffff_7fff, 0x7fff),
        (W64, 0x8000_0000, 0xffff_ffff_8000_0000),
        (W64, 0xffff_ffff_7fff_ffff, 0x7fff_ffff),
    ] {
        let mut machine = Machine::new().with(&[(Gpr::Rax, before)]);
        machine.run(&inst(Mnemonic::Cdqe, width, &[]));
        assert_eq!(machine.gpr(Gpr::Rax), after);
    }
}

#[test]
fn bswap_reverses_the_bytes() {
    for (width, after) in [
        (W64, 0x8887_8685_8483_8281),
        (W32, 0x8887_8685),
        // Undefined, and what the processors that were measured do.
        (W16, 0x8182_8384_8586_0000),
    ] {
        let mut machine = Machine::new().with(&[(Gpr::R9, VALUE)]);
        machine.run(&inst(Mnemonic::Bswap, width, &[reg(Gpr::R9, width)]));
        assert_eq!(machine.gpr(Gpr::R9), after);
    }
}

#[test]
fn xchg_moves_both_ways() {
    let mut machine = Machine::new()
        .with(&[(Gpr::Rax, 1), (Gpr::Rcx, VALUE)])
        .with_memory(DATA, 7);
    machine.run(&inst(
        Mnemonic::Xchg,
        W64,
        &[fixed(DATA, W64), reg(Gpr::Rax, W64)],
    ));
    assert_eq!((machine.gpr(Gpr::Rax), machine.peek(DATA)), (7, 1));
    machine.run(&inst(
        Mnemonic::Xchg,
        W32,
        &[reg(Gpr::Rcx, W32), reg(Gpr::Rax, W32)],
    ));
    assert_eq!(machine.gpr(Gpr::Rax), 0x8586_8788);
    assert_eq!(machine.gpr(Gpr::Rcx), 7);
    machine.run(&inst(
        Mnemonic::Xchg,
        W8,
        &[high(Gpr::Rax), reg(Gpr::Rax, W8)],
    ));
    assert_eq!(machine.gpr(Gpr::Rax), 0x8586_8887);
    // With itself it only clears the upper half.
    let mut machine = Machine::new().with(&[(Gpr::Rax, VALUE)]);
    machine.run(&inst(
        Mnemonic::Xchg,
        W32,
        &[reg(Gpr::Rax, W32), reg(Gpr::Rax, W32)],
    ));
    assert_eq!(machine.gpr(Gpr::Rax), 0x8586_8788);
}

#[test]
fn an_address_is_computed_with_its_own_width() {
    let mem = Mem {
        index: Some(Gpr::Rcx),
        scale: Scale::Eight,
        displacement: -16,
        ..at(Gpr::Rbx, W64)
    };
    let short = Mem {
        address_width: W32,
        ..mem
    };
    let with_segment = |mem| Mem {
        segment: Some(Segment::Fs),
        ..mem
    };
    let base = 0x1_ffff_fff0;
    for (mem, width, address) in [
        (mem, W64, base + 0x20 - 16),
        (mem, W32, 0),
        (mem, W16, 0xffff_ffff_ffff_0000),
        (short, W64, 0),
        // The base of a segment is not part of what lea computes.
        (with_segment(mem), W64, base + 0x20 - 16),
        (at(Gpr::Rbx, W64), W64, base),
        (Mem::absolute(u64::MAX, W64), W64, u64::MAX),
    ] {
        let mut machine = Machine::new().with(&[
            (Gpr::Rax, u64::MAX),
            (Gpr::Rbx, base),
            (Gpr::Rcx, 0xffff_0000_0000_0004),
        ]);
        let expected = match (mem.address_width, mem.index, width) {
            // The index has bits above the lower half.
            (W64, Some(_), W64) => address + (0xffff_0000_0000_0000_u64 << 3),
            _ => address,
        };
        machine.cpu.set_segment_base(Segment::Fs, 0x1000);
        machine.run(&inst(
            Mnemonic::Lea,
            width,
            &[reg(Gpr::Rax, width), Operand::Mem(mem)],
        ));
        assert_eq!(machine.gpr(Gpr::Rax), expected, "{mem:?} {width:?}");
    }
}

#[test]
fn an_access_adds_the_base_of_the_segment() {
    for segment in [Segment::Fs, Segment::Gs] {
        let mut machine = Machine::new()
            .with(&[(Gpr::Rbx, 0xffff_ffff_0000_0008)])
            .with_memory(DATA + 8, VALUE);
        machine.cpu.set_segment_base(segment, DATA);
        let mem = Mem {
            segment: Some(segment),
            address_width: W32,
            ..at(Gpr::Rbx, W64)
        };
        machine.run(&inst(
            Mnemonic::Mov,
            W64,
            &[reg(Gpr::Rax, W64), Operand::Mem(mem)],
        ));
        assert_eq!(machine.gpr(Gpr::Rax), VALUE);
        // The sum of both wraps at 64 bits, whatever the size of the address.
        machine
            .cpu
            .set_segment_base(segment, DATA.wrapping_sub(0xffff_fff8));
        let mem = Mem {
            displacement: -16,
            ..mem
        };
        machine.run(&inst(
            Mnemonic::Mov,
            W8,
            &[reg(Gpr::Rcx, W8), Operand::Mem(mem)],
        ));
        assert_eq!(machine.gpr(Gpr::Rcx) & 0xff, 0);
    }
}

#[test]
fn conditions_choose() {
    for condition in Condition::ALL {
        for flags in [Flags::NONE, Flags::ALL, Flags::SF, Flags::OF, Flags::ZF] {
            let holds = flags.holds(condition);
            let start = Machine::new()
                .with(&[(Gpr::Rax, u64::MAX), (Gpr::Rcx, 5)])
                .with_flags(flags);

            let mut machine = start.clone();
            machine.run(&inst(Mnemonic::Setcc(condition), W8, &[reg(Gpr::Rax, W8)]));
            assert_eq!(machine.gpr(Gpr::Rax), !0xff | u64::from(holds));

            // 32 bits clear the upper half in both cases.
            for (width, kept) in [(W16, u64::MAX), (W32, 0xffff_ffff), (W64, u64::MAX)] {
                let mut machine = start.clone();
                let operands = [reg(Gpr::Rax, width), reg(Gpr::Rcx, width)];
                machine.run(&inst(Mnemonic::Cmovcc(condition), width, &operands));
                let moved = kept & !width.mask() | 5;
                let after = if holds { moved } else { kept };
                assert_eq!(machine.gpr(Gpr::Rax), after, "{condition:?} {width:?}");
                assert_eq!(machine.cpu.flags(), flags);
            }
        }
    }
}

#[test]
fn flags_and_nothing() {
    let start = Machine::new().with_flags(Flags::STATUS);
    for (name, flags) in [
        (Mnemonic::Std, Flags::ALL),
        (Mnemonic::Cld, Flags::STATUS),
        (Mnemonic::Nop, Flags::STATUS),
        (Mnemonic::Endbr64, Flags::STATUS),
    ] {
        let mut machine = start.clone();
        machine.run(&inst(name, W64, &[]));
        assert_eq!(machine.cpu.flags(), flags);
        assert!(
            Gpr::ALL
                .iter()
                .all(|gpr| machine.gpr(*gpr) == start.gpr(*gpr))
        );
    }
}
