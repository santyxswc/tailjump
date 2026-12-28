/*
 * @file float.rs
 * @brief The floating-point instructions, their rounding and their exceptions.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The floating-point instructions, their rounding and their exceptions.
//!
//! The numbers of the tables were checked with a processor: they are among the
//! cases of the differential. Here they say what each rule is for.

use tailjump_core::cpu::Flags;
use tailjump_core::exec::{Exception, StepError};
use tailjump_core::inst::Width::{self, W32, W64, W128};
use tailjump_core::inst::{Gpr, Mnemonic, Operand, Xmm};

use crate::machine::{DATA, Machine, ROM, fixed, inst, page_fault, reg};
use crate::random::Random;
use crate::support::{PAGE, unmapped};

/// @brief MXCSR of a new program: to the nearest, and every exception masked.
const NEAREST: u32 = 0x1f80;
/// @brief The same, towards minus infinity.
const DOWN: u32 = NEAREST | 1 << 13;
/// @brief The same, towards plus infinity.
const UP: u32 = NEAREST | 2 << 13;
/// @brief The same, towards zero.
const CHOP: u32 = NEAREST | 3 << 13;
/// @brief Results that would be denormal are zero.
const FLUSH: u32 = NEAREST | 1 << 15;
/// @brief Denormal operands are zero.
const ZEROS: u32 = NEAREST | 1 << 6;

/// @brief An operand that is not valid.
const IE: u32 = 1;
/// @brief A denormal operand.
const DE: u32 = 1 << 1;
/// @brief A division by zero.
const ZE: u32 = 1 << 2;
/// @brief A result that is too large.
const OE: u32 = 1 << 3;
/// @brief A result that is too small.
const UE: u32 = 1 << 4;
/// @brief A result that was rounded.
const PE: u32 = 1 << 5;

/// @brief What the rest of a vector register has, which has to stay.
const REST: u128 = 0xaaaa_bbbb_cccc_dddd_eeee_ffff_1111_2222;

/// @brief 1.0 with 32 bits.
const ONE: u64 = 0x3f80_0000;
/// @brief The smallest normal number with 32 bits.
const SMALLEST: u64 = 0x0080_0000;
/// @brief The largest number with 32 bits.
const LARGEST: u64 = 0x7f7f_ffff;
/// @brief Infinity with 32 bits.
const INFINITY: u64 = 0x7f80_0000;
/// @brief The sign with 32 bits.
const MINUS: u64 = 0x8000_0000;
/// @brief The NaN of an operation without a result, with 32 bits.
const INDEFINITE: u64 = 0xffc0_0000;

/// @brief A vector register.
///
/// @param number Its number.
///
/// @return The register.
fn xmm(number: u8) -> Xmm {
    Xmm::new(number).expect("one of the 16")
}

/// @brief A vector register as an operand.
///
/// @param number Its number.
///
/// @return The operand.
fn vector(number: u8) -> Operand {
    Operand::Xmm(xmm(number))
}

/// @brief A machine with two numbers in XMM1 and XMM2, and the second one in
/// memory too, at an address that is not aligned.
///
/// @param a The first number.
///
/// @param b The second one.
///
/// @param width Their size.
///
/// @param mxcsr MXCSR.
///
/// @return The machine, with all the flags set.
fn machine(a: u64, b: u64, width: Width, mxcsr: u32) -> Machine {
    let mut machine = Machine::new()
        .with_flags(Flags::ALL)
        .with_memory(DATA + 3, b);
    for (number, value) in [(1, a), (2, b)] {
        let rest = REST & !u128::from(width.mask());
        machine.cpu.set_xmm(xmm(number), rest | u128::from(value));
    }
    machine.cpu.set_mxcsr(mxcsr);
    machine
}

/// @brief Divides, with the divisor in a register and in memory.
///
/// @param a The dividend.
///
/// @param b The divisor.
///
/// @param width Their size.
///
/// @param mxcsr MXCSR.
///
/// @return The quotient and the exceptions, or `None` and the exceptions if the
/// instruction failed.
fn divide(a: u64, b: u64, width: Width, mxcsr: u32) -> (Option<u64>, u32) {
    let [first, second] = [vector(2), fixed(DATA + 3, width)].map(|from| {
        let mut machine = machine(a, b, width, mxcsr);
        let before = machine.clone();
        let result = machine.execute(&inst(Mnemonic::Divss, width, &[vector(1), from]));
        let mask = u128::from(width.mask());
        let value = machine.cpu.xmm(xmm(1));
        let found = machine.cpu.mxcsr() ^ mxcsr;
        assert_eq!(found & !0x3f, 0);
        assert_eq!(value & !mask, REST & !mask);
        assert_eq!(machine.cpu.flags(), Flags::ALL);
        if let Err(error) = result {
            assert_eq!(error, StepError::Exception(Exception::FloatingPoint));
            assert_eq!(value, before.cpu.xmm(xmm(1)));
            assert_eq!(machine.cpu.rip(), before.cpu.rip());
            (None, found)
        } else {
            (Some(u64::try_from(value & mask).expect("masked")), found)
        }
    });
    assert_eq!(first, second);
    first
}

#[test]
fn a_quotient_is_rounded_as_mxcsr_says() {
    let (one, three) = (1.0_f64.to_bits(), 3.0_f64.to_bits());
    let (below, above) = (0x3fd5_5555_5555_5555, 0x3fd5_5555_5555_5556);
    let minus = 1 << 63;
    for (mxcsr, positive, negative) in [
        (NEAREST, below, below),
        (DOWN, below, above),
        (UP, above, below),
        (CHOP, below, below),
    ] {
        assert_eq!(divide(one, three, W64, mxcsr), (Some(positive), PE));
        let quotient = Some(minus | negative);
        assert_eq!(divide(minus | one, three, W64, mxcsr), (quotient, PE));
        assert_eq!(divide(three, one, W64, mxcsr), (Some(three), 0));
    }
    // The first bit that is dropped is one, or all of them are zero, and only the
    // rest of the division says that the quotient is not exact.
    for (a, b, quotient) in [
        (
            0x3ff2_be92_6f24_bfc7,
            0x3ff0_c65d_7101_3584,
            0x3ff1_e0ea_ad68_ea3f,
        ),
        (
            0x3ff3_0e52_5e58_07f6,
            0x3fff_fd80_fb97_4b20,
            0x3fe3_0fcf_04a6_45ce,
        ),
    ] {
        assert_eq!(divide(a, b, W64, NEAREST), (Some(quotient), PE));
    }
}

#[test]
fn a_quotient_that_is_too_large_or_too_small() {
    let half = 0x3f00_0000;
    for (a, b, mxcsr, quotient, found) in [
        // Too large.
        (LARGEST, half, NEAREST, INFINITY, OE | PE),
        (LARGEST, half, DOWN, LARGEST, OE | PE),
        (LARGEST, half, UP, INFINITY, OE | PE),
        (LARGEST, half, CHOP, LARGEST, OE | PE),
        // Exactly the power of two after the largest number.
        (LARGEST, 0x3f7f_ffff, NEAREST, INFINITY, OE | PE),
        (LARGEST, 0x3f7f_ffff, CHOP, LARGEST, OE | PE),
        (LARGEST, half | MINUS, DOWN, INFINITY | MINUS, OE | PE),
        (LARGEST, half | MINUS, UP, LARGEST | MINUS, OE | PE),
        // Denormal: an exact one is not an exception.
        (SMALLEST, 0x4000_0000, NEAREST, 0x0040_0000, 0),
        (SMALLEST, 0x4000_0000, FLUSH, 0, UE | PE),
        (SMALLEST | MINUS, 0x4000_0000, FLUSH, MINUS, UE | PE),
        (SMALLEST, 0x4040_0000, NEAREST, 0x002a_aaab, UE | PE),
        (SMALLEST, 0x4040_0000, CHOP, 0x002a_aaaa, UE | PE),
        // Half of the smallest denormal: to the even one, which is zero.
        (1, 0x4000_0000, NEAREST, 0, DE | UE | PE),
        (3, 0x4000_0000, NEAREST, 2, DE | UE | PE),
        (1, 0x4000_0000, UP, 1, DE | UE | PE),
        (1, LARGEST, UP, 1, DE | UE | PE),
        // Too small, although with fewer digits it is rounded up to a normal one.
        (0x00ff_ffff, 0x4000_0000, NEAREST, SMALLEST, UE | PE),
        (SMALLEST, 0x3f80_0001, NEAREST, 0x007f_ffff, UE | PE),
        (SMALLEST, 0x3f80_0001, UP, SMALLEST, UE | PE),
    ] {
        let expected = (Some(quotient), found);
        let got = divide(a, b, W32, mxcsr);
        assert_eq!(got, expected, "{a:#x} / {b:#x} with {mxcsr:#x}: {got:#x?}");
    }
}

#[test]
fn operands_that_are_not_ordinary_numbers() {
    let (signalling, quiet) = (0x7f80_0001, 0x7fc0_0001);
    let other = 0xffc0_0002;
    for (a, b, mxcsr, quotient, found) in [
        (ONE, 0, NEAREST, INFINITY, ZE),
        (ONE, MINUS, NEAREST, INFINITY | MINUS, ZE),
        (0, 0, NEAREST, INDEFINITE, IE),
        (INFINITY, INFINITY, NEAREST, INDEFINITE, IE),
        (INFINITY, 0, NEAREST, INFINITY, 0),
        (0, ONE | MINUS, NEAREST, MINUS, 0),
        (ONE, INFINITY | MINUS, NEAREST, MINUS, 0),
        // The first NaN, made quiet.
        (quiet, other, NEAREST, quiet, 0),
        (other, quiet, NEAREST, other, 0),
        (quiet, signalling, NEAREST, quiet, IE),
        (signalling, other, NEAREST, quiet, IE),
        (ONE, signalling, NEAREST, quiet, IE),
        // A denormal next to something that is not a number does not count.
        (1, other, NEAREST, other, 0),
        (1, 0, NEAREST, INFINITY, ZE),
        (1, INFINITY, NEAREST, 0, DE),
        (0, 1, NEAREST, 0, DE),
        (1, 1, NEAREST, ONE, DE),
        (1, 1, ZEROS, INDEFINITE, IE),
        (ONE, 1 | MINUS, ZEROS, INFINITY | MINUS, ZE),
    ] {
        let expected = (Some(quotient), found);
        let got = divide(a, b, W32, mxcsr);
        assert_eq!(got, expected, "{a:#x} / {b:#x} with {mxcsr:#x}: {got:#x?}");
    }
}

#[test]
fn an_exception_that_is_not_masked_stops_the_instruction() {
    let half = 0x3f00_0000;
    for (a, b, exception, found) in [
        (0, 0, IE, IE),
        (1, ONE, DE, DE),
        // The operands are looked at first, so the result is not known.
        (1, 0x4000_0000, DE, DE),
        (ONE, 0, ZE, ZE),
        (LARGEST, half, OE, OE),
        (LARGEST, 0x3eaa_aaab, OE, OE | PE),
        // Not masked, an exact one that is too small is an exception.
        (SMALLEST, 0x4000_0000, UE, UE),
        (SMALLEST, 0x4040_0000, UE, UE | PE),
        (ONE, 0x4040_0000, PE, PE),
    ] {
        let mxcsr = NEAREST & !(exception << 7);
        for mxcsr in [mxcsr, mxcsr | 1 << 15] {
            let got = divide(a, b, W32, mxcsr);
            assert_eq!(got, (None, found), "{a:#x} / {b:#x} with {mxcsr:#x}");
        }
    }
    // One that was already there is not an exception of this instruction.
    let mxcsr = NEAREST & !(ZE << 7) | ZE;
    assert_eq!(divide(ONE, ONE, W32, mxcsr), (Some(ONE), 0));
}

#[test]
fn quotients_are_those_of_the_language() {
    let mut random = Random::new(0x666c_6f61_7401);
    let mut finite = 0;
    for _ in 0..20_000 {
        let (a, b) = (random.next(), random.next());
        // Numbers of a similar size half of the time.
        let near = |value: u64| value & 0x800f_ffff_ffff_ffff | 0x3ff << 52;
        let (a, b) = if a & 1 == 0 {
            (near(a), near(b))
        } else {
            (a, b)
        };
        let double = f64::from_bits(a) / f64::from_bits(b);
        if !double.is_nan() {
            assert_eq!(divide(a, b, W64, NEAREST).0, Some(double.to_bits()));
        }
        let [a, b] = [a, b].map(|value| u32::try_from(value >> 32).expect("32 bits"));
        let single = f32::from_bits(a) / f32::from_bits(b);
        if !single.is_nan() {
            let expected = Some(single.to_bits().into());
            assert_eq!(divide(a.into(), b.into(), W32, NEAREST).0, expected);
        }
        finite += usize::from(double.is_finite() && single.is_finite());
    }
    assert!(finite > 10_000, "{finite}");
}

#[test]
fn a_comparison_leaves_its_answer_in_three_flags() {
    let nan = 0x7fc0_0000;
    let unordered = Flags::ZF | Flags::PF | Flags::CF;
    for (a, b, mxcsr, flags, found) in [
        (ONE, ONE, NEAREST, Flags::ZF, 0),
        (0, MINUS, NEAREST, Flags::ZF, 0),
        (ONE, 0x4000_0000, NEAREST, Flags::CF, 0),
        (0x4000_0000, ONE, NEAREST, Flags::NONE, 0),
        (ONE | MINUS, ONE, NEAREST, Flags::CF, 0),
        (ONE | MINUS, 0xc000_0000, NEAREST, Flags::NONE, 0),
        (INFINITY, LARGEST, NEAREST, Flags::NONE, 0),
        (nan, nan, NEAREST, unordered, 0),
        (ONE, nan, NEAREST, unordered, 0),
        (ONE, 0x7f80_0001, NEAREST, unordered, IE),
        (1, 0, NEAREST, Flags::NONE, DE),
        (1, 0, ZEROS, Flags::ZF, 0),
        (1, nan, NEAREST, unordered, 0),
    ] {
        for from in [vector(2), fixed(DATA + 3, W32)] {
            let mut machine = machine(a, b, W32, mxcsr);
            machine.run(&inst(Mnemonic::Ucomiss, W32, &[vector(1), from]));
            assert_eq!(machine.cpu.flags(), Flags::DF | flags, "{a:#x} {b:#x}");
            assert_eq!(machine.cpu.mxcsr(), mxcsr | found, "{a:#x} {b:#x}");
        }
    }
    // With 64 bits, and without the mask: the flags stay as they were.
    let mxcsr = NEAREST & !(IE << 7);
    let mut machine = machine(0x7ff0_0000_0000_0001, 0, W64, mxcsr);
    let compare = inst(Mnemonic::Ucomiss, W64, &[vector(1), vector(2)]);
    let error = machine.execute(&compare).expect_err("it is not masked");
    assert_eq!(error, StepError::Exception(Exception::FloatingPoint));
    assert_eq!(machine.cpu.flags(), Flags::ALL);
    assert_eq!(machine.cpu.mxcsr(), mxcsr | IE);
}

#[test]
fn an_integer_becomes_the_nearest_number() {
    let single = |value: f32| u64::from(value.to_bits());
    let long = (1_i64 << 53) + 1;
    for (value, from, to, mxcsr, number, found) in [
        (0, W64, W64, DOWN, 0, 0),
        (-1, W32, W64, NEAREST, (-1.0_f64).to_bits(), 0),
        (
            i64::from(i32::MIN),
            W32,
            W32,
            NEAREST,
            single(-2_147_483_648.0),
            0,
        ),
        (0x0100_0001, W32, W32, NEAREST, single(16_777_216.0), PE),
        (0x0100_0003, W32, W32, NEAREST, single(16_777_220.0), PE),
        (0x0100_0001, W32, W32, UP, single(16_777_218.0), PE),
        (-0x0100_0001, W32, W32, UP, single(-16_777_216.0), PE),
        (-0x0100_0001, W32, W32, DOWN, single(-16_777_218.0), PE),
        (long, W64, W64, NEAREST, 0x4340_0000_0000_0000, PE),
        (long, W64, W64, UP, 0x4340_0000_0000_0001, PE),
        (i64::MIN, W64, W64, NEAREST, 0xc3e0_0000_0000_0000, 0),
        (i64::MAX, W64, W64, NEAREST, 0x43e0_0000_0000_0000, PE),
        (i64::MAX, W64, W32, CHOP, 0x5eff_ffff, PE),
    ] {
        let bits = value.cast_unsigned();
        for operand in [reg(Gpr::Rax, from), fixed(DATA + 3, from)] {
            // A register of 32 bits does not count more than that.
            let mut machine = machine(0, bits, to, mxcsr).with(&[(Gpr::Rax, bits)]);
            machine.cpu.set_xmm(xmm(1), REST);
            machine.run(&inst(Mnemonic::Cvtsi2ss, to, &[vector(1), operand]));
            let mask = u128::from(to.mask());
            let expected = REST & !mask | u128::from(number);
            assert_eq!(machine.cpu.xmm(xmm(1)), expected, "{value} {from:?} {to:?}");
            assert_eq!(
                machine.cpu.mxcsr(),
                mxcsr | found,
                "{value} {from:?} {to:?}"
            );
        }
    }
    let mut machine = machine(0, 0, W32, NEAREST & !(PE << 7)).with(&[(Gpr::Rax, 0x0100_0001)]);
    let convert = inst(Mnemonic::Cvtsi2ss, W32, &[vector(1), reg(Gpr::Rax, W64)]);
    assert!(machine.execute(&convert).is_err());
    assert_eq!(machine.cpu.mxcsr(), NEAREST & !(PE << 7) | PE);
}

#[test]
fn a_copy_changes_no_bit_and_raises_nothing() {
    for (width, signalling) in [(W32, 0x7f80_0001), (W64, 0x7ff0_0000_0000_0001)] {
        let mask = u128::from(width.mask());
        // Nothing is masked, and none of these is an operation.
        let start = machine(1, signalling, width, 0);
        let mut from_register = start.clone();
        from_register.cpu.set_xmm(xmm(1), !REST);
        from_register.run(&inst(Mnemonic::Movss, width, &[vector(1), vector(2)]));
        let kept = !REST & !mask | u128::from(signalling);
        assert_eq!(from_register.cpu.xmm(xmm(1)), kept);

        let mut from_memory = start.clone();
        let place = fixed(DATA + 3, width);
        from_memory.run(&inst(Mnemonic::Movss, width, &[vector(1), place]));
        assert_eq!(from_memory.cpu.xmm(xmm(1)), signalling.into());

        let mut to_memory = start.with_memory(DATA + 8, u64::MAX);
        let place = fixed(DATA + 8, width);
        to_memory.run(&inst(Mnemonic::Movss, width, &[place, vector(1)]));
        assert_eq!(to_memory.peek(DATA + 8), !width.mask() | 1);
        for machine in [from_register, from_memory, to_memory] {
            assert_eq!(machine.cpu.mxcsr(), 0);
            assert_eq!(machine.cpu.flags(), Flags::ALL);
        }
    }
}

#[test]
fn memory_is_read_before_the_operation() {
    // The dividend would be an exception.
    let place = fixed(ROM + PAGE, W32);
    for name in [
        Mnemonic::Divss,
        Mnemonic::Ucomiss,
        Mnemonic::Movss,
        Mnemonic::Cvtsi2ss,
    ] {
        let mut machine = machine(0x7f80_0001, 0, W32, 0);
        let error = machine.refuse(&inst(name, W32, &[vector(1), place]));
        assert_eq!(error, page_fault(unmapped(ROM + PAGE)), "{name}");
    }
}

#[test]
fn operands_that_no_encoding_has_are_not_supported() {
    let rax = reg(Gpr::Rax, W64);
    let place = fixed(DATA, W64);
    for (name, width, operands) in [
        (Mnemonic::Divss, W128, vec![vector(1), vector(2)]),
        (Mnemonic::Divss, W64, vec![place, vector(2)]),
        (Mnemonic::Ucomiss, W128, vec![vector(1), vector(2)]),
        (Mnemonic::Ucomiss, W64, vec![place, vector(2)]),
        (Mnemonic::Cvtsi2ss, W64, vec![vector(1), vector(2)]),
        (Mnemonic::Cvtsi2ss, W128, vec![vector(1), rax]),
        (Mnemonic::Cvtsi2ss, W64, vec![rax, vector(1)]),
        (Mnemonic::Movss, W64, vec![rax, vector(1)]),
        (Mnemonic::Movss, W64, vec![vector(1)]),
    ] {
        let error = machine(0, 0, W64, NEAREST).refuse(&inst(name, width, &operands));
        assert!(matches!(error, StepError::Unsupported { .. }), "{name}");
    }
}
