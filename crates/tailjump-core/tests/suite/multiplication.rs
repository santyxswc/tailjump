/*
 * @file multiplication.rs
 * @brief Multiplication and division.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Multiplication and division.

use tailjump_core::cpu::Flags;
use tailjump_core::exec::{Exception, StepError};
use tailjump_core::inst::Width::{self, W8, W16, W32, W64};
use tailjump_core::inst::{Gpr, Mnemonic, Operand};

use crate::machine::{DATA, Machine, at, inst, reg};
use crate::random::Random;

/// @brief CF and OF, which a multiplication sets together.
const BOTH: Flags = Flags::CF.union(Flags::OF);

#[test]
fn products_fill_a_pair_of_registers() {
    let ones = u64::MAX;
    for (name, width, a, b, rax, rdx, overflow) in [
        (Mnemonic::Mul, W8, 0xff, 0xff, 0xfe01, 0, true),
        (Mnemonic::Mul, W8, 15, 17, 0x00ff, 0, false),
        (Mnemonic::Mul, W16, 0xffff, 2, 0xfffe, 1, true),
        (
            Mnemonic::Mul,
            W32,
            0xffff_ffff,
            0xffff_ffff,
            1,
            0xffff_fffe,
            true,
        ),
        (Mnemonic::Mul, W32, 3, 4, 12, 0, false),
        (Mnemonic::Mul, W64, ones, ones, 1, ones - 1, true),
        (Mnemonic::Mul, W64, 1 << 63, 2, 0, 1, true),
        (Mnemonic::Imul, W8, 0xff, 0xff, 1, 0, false),
        (Mnemonic::Imul, W8, 0x80, 0xff, 0x0080, 0, true),
        (Mnemonic::Imul, W8, 0x80, 1, 0xff80, 0, false),
        (Mnemonic::Imul, W16, 0xffff, 5, 0xfffb, 0xffff, false),
        (
            Mnemonic::Imul,
            W32,
            0x8000_0000,
            0x8000_0000,
            0,
            0x4000_0000,
            true,
        ),
        (Mnemonic::Imul, W64, ones, 1, ones, ones, false),
        (Mnemonic::Imul, W64, 1 << 63, 1 << 63, 0, 1 << 62, true),
    ] {
        let mut machine = Machine::new()
            .with(&[(Gpr::Rax, a), (Gpr::Rdx, 0), (Gpr::Rbx, DATA)])
            .with_memory(DATA, b)
            .with_flags(Flags::ALL.without(BOTH));
        machine.run(&inst(name, width, &[Operand::Mem(at(Gpr::Rbx, width))]));
        let got = (machine.gpr(Gpr::Rax), machine.gpr(Gpr::Rdx));
        assert_eq!(got, (rax, rdx), "{name} {width:?} {a:#x}, {b:#x}");
        // The others are undefined and stay as they were.
        let flags = Flags::ALL.without(BOTH) | BOTH.when(overflow);
        assert_eq!(machine.cpu.flags(), flags, "{name} {width:?} {a:#x}");
    }
}

#[test]
fn results_keep_or_clear_the_rest_of_the_registers() {
    let ones = u64::MAX;
    let values = [(Gpr::Rax, ones), (Gpr::Rdx, ones), (Gpr::Rcx, 0)];
    for (width, rax, rdx) in [
        (W8, 0xffff_ffff_ffff_0000, ones),
        (W16, 0xffff_ffff_ffff_0000, 0xffff_ffff_ffff_0000),
        (W32, 0, 0),
        (W64, 0, 0),
    ] {
        for name in [Mnemonic::Mul, Mnemonic::Imul] {
            let mut machine = Machine::new().with(&values);
            machine.run(&inst(name, width, &[reg(Gpr::Rcx, width)]));
            assert_eq!(machine.gpr(Gpr::Rax), rax, "{name} {width:?}");
            assert_eq!(machine.gpr(Gpr::Rdx), rdx, "{name} {width:?}");
        }
    }
}

#[test]
fn imul_with_a_destination_is_truncated() {
    for (width, a, b, result, overflow) in [
        (W16, 0x7fff, 2, 0xfffe, true),
        (W16, 0xffff, 0xffff, 1, false),
        (W32, 0x10000, 0x10000, 0, true),
        (W32, 0xffff_ffff, 7, 0xffff_fff9, false),
        (W64, 1 << 62, 2, 1 << 63, true),
        (W64, u64::MAX, 3, u64::MAX - 2, false),
    ] {
        let machine = Machine::new().with(&[(Gpr::Rcx, a), (Gpr::Rdx, b)]);
        let (to, from) = (reg(Gpr::Rcx, width), reg(Gpr::Rdx, width));
        let mut two = machine.clone();
        two.run(&inst(Mnemonic::Imul, width, &[to, from]));
        let mut three = machine.clone();
        let by = Operand::Imm(match width {
            W16 => i64::from(u16::try_from(b).expect("it fits").cast_signed()),
            _ => b.cast_signed(),
        });
        three.run(&inst(Mnemonic::Imul, width, &[reg(Gpr::R8, width), to, by]));
        assert_eq!(two.gpr(Gpr::Rcx) & width.mask(), result);
        assert_eq!(three.gpr(Gpr::R8) & width.mask(), result);
        assert_eq!(three.gpr(Gpr::Rcx), a, "it is only read");
        for flags in [two.cpu.flags(), three.cpu.flags()] {
            assert_eq!(flags, BOTH.when(overflow), "{width:?} {a:#x} * {b:#x}");
        }
    }
}

/// @brief Puts a dividend and a divisor where `div` expects them.
///
/// @param width The size.
///
/// @param high The upper half of the dividend.
///
/// @param low The lower half.
///
/// @param divisor The divisor, for RCX.
///
/// @return The machine.
fn dividing(width: Width, high: u64, low: u64, divisor: u64) -> Machine {
    let (rax, rdx) = match width {
        W8 => (high << 8 | low, 0x77),
        _ => (low, high),
    };
    Machine::new().with(&[(Gpr::Rax, rax), (Gpr::Rdx, rdx), (Gpr::Rcx, divisor)])
}

#[test]
fn a_division_undoes_a_multiplication() {
    let mut random = Random::new(0x6469_7600_0000_0001);
    for width in Width::ALL {
        for _ in 0..500 {
            let shift = random.next() % u64::from(width.bits());
            let divisor = ((random.next() & width.mask()) >> shift).max(1);
            let quotient = random.next() & width.mask();
            let remainder = random.next() % divisor;
            let dividend = u128::from(quotient) * u128::from(divisor) + u128::from(remainder);
            let half = |value: u128| u64::try_from(value & u128::from(width.mask())).expect("cut");
            let (high, low) = (half(dividend >> width.bits()), half(dividend));
            let mut machine = dividing(width, high, low, divisor).with_flags(Flags::ALL);
            machine.run(&inst(Mnemonic::Div, width, &[reg(Gpr::Rcx, width)]));
            let (rax, rdx) = (machine.gpr(Gpr::Rax), machine.gpr(Gpr::Rdx));
            let got = match width {
                W8 => {
                    assert_eq!(rdx, 0x77, "it is not used");
                    (rax & 0xff, rax >> 8)
                }
                _ => (rax, rdx),
            };
            assert_eq!(got, (quotient, remainder), "{width:?}");
            let kept = Flags::CF | Flags::OF | Flags::DF;
            assert_eq!(machine.cpu.flags(), kept | Flags::AF);
        }
    }
}

#[test]
fn a_quotient_that_does_not_fit_is_a_divide_error() {
    for width in Width::ALL {
        let max = width.mask();
        let div = inst(Mnemonic::Div, width, &[reg(Gpr::Rcx, width)]);
        for (high, low, divisor) in [(0, 1, 0), (1, 0, 1), (5, 0, 5), (max, max, max)] {
            let error = dividing(width, high, low, divisor).refuse(&div);
            assert_eq!(error, StepError::Exception(Exception::DivideError));
        }
        // The largest dividend that is possible.
        let mut machine = dividing(width, max - 1, max, max);
        machine.run(&div);
    }
}

#[test]
fn a_division_with_sign_truncates_towards_zero() {
    let mut random = Random::new(0x6964_6976_0000_0001);
    for width in Width::ALL {
        let bits = width.bits();
        let extended = |value: u64| i128::from((value << (64 - bits)).cast_signed() >> (64 - bits));
        let half = |value: i128| {
            let cut = value.cast_unsigned() & u128::from(width.mask());
            u64::try_from(cut).expect("cut")
        };
        for _ in 0..500 {
            let shift = random.next() % u64::from(bits - 1);
            let divisor = match extended((random.next() & width.mask()) >> shift) {
                0 => -3,
                other => other,
            };
            let quotient = extended(random.next() & width.mask());
            let size = i128::from(random.next()) % divisor.abs();
            // The remainder has the sign of the dividend.
            let negative = (quotient < 0) != (divisor < 0);
            let remainder = if negative { -size } else { size };
            if quotient == 0 {
                continue;
            }
            let dividend = quotient * divisor + remainder;
            let (high, low) = (half(dividend >> bits), half(dividend));
            let mut machine = dividing(width, high, low, half(divisor));
            machine.run(&inst(Mnemonic::Idiv, width, &[reg(Gpr::Rcx, width)]));
            let (rax, rdx) = (machine.gpr(Gpr::Rax), machine.gpr(Gpr::Rdx));
            let got = match width {
                W8 => (rax & 0xff, rax >> 8),
                _ => (rax, rdx),
            };
            let expected = (half(quotient), half(remainder));
            assert_eq!(got, expected, "{width:?} {dividend} / {divisor}");
        }
    }
}

#[test]
fn a_quotient_with_sign_that_does_not_fit_is_a_divide_error() {
    for width in Width::ALL {
        let max = width.mask();
        let lowest = 1 << (width.bits() - 1);
        let idiv = inst(Mnemonic::Idiv, width, &[reg(Gpr::Rcx, width)]);
        for (high, low, divisor) in [
            (0, 1, 0),
            // The lowest number of the size, and of twice the size, by -1.
            (max, lowest, max),
            (lowest, 0, max),
            (0, lowest, 1),
            (1, 0, 1),
        ] {
            let error = dividing(width, high, low, divisor).refuse(&idiv);
            assert_eq!(error, StepError::Exception(Exception::DivideError));
        }
        // The lowest quotient that fits.
        dividing(width, max, lowest, 1).run(&idiv);
        dividing(width, 0, lowest, max).run(&idiv);
    }
}

#[test]
fn cqo_copies_the_sign() {
    for (width, sign, rdx) in [
        (W16, 0x8000, 0x7777_7777_7777_ffff),
        (W32, 0x8000_0000, 0xffff_ffff),
        (W64, 1 << 63, u64::MAX),
    ] {
        let empty = if width == W16 {
            0x7777_7777_7777_0000
        } else {
            0
        };
        for (rax, rdx) in [(sign, rdx), (sign - 1, empty)] {
            let values = [(Gpr::Rax, rax), (Gpr::Rdx, 0x7777_7777_7777_7777)];
            let mut machine = Machine::new().with(&values).with_flags(Flags::ALL);
            machine.run(&inst(Mnemonic::Cqo, width, &[]));
            assert_eq!(machine.gpr(Gpr::Rdx), rdx, "{width:?} {rax:#x}");
            assert_eq!(machine.gpr(Gpr::Rax), rax);
            assert_eq!(machine.cpu.flags(), Flags::ALL);
        }
    }
}
