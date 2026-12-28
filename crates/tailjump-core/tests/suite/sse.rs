/*
 * @file sse.rs
 * @brief The instructions with vector registers.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The instructions with vector registers.

use tailjump_core::cpu::Flags;
use tailjump_core::exec::{Exception, Protection, StepError};
use tailjump_core::inst::Width::{W32, W64, W128};
use tailjump_core::inst::{Gpr, Mnemonic, Operand, Reg, Width, Xmm};
use tailjump_core::mem::Access;

use crate::machine::{DATA, Machine, ROM, at, fixed, inst, page_fault, protection, stack_fault};
use crate::support::{HOLE, PAGE, denied, unmapped};

/// @brief A register with a different value in each byte.
const A: u128 = 0x0f0e_0d0c_0b0a_0908_0706_0504_0302_0100;
/// @brief Another one, which shares no byte with it.
const B: u128 = 0x1f1e_1d1c_1b1a_1918_1716_1514_1312_1110;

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

/// @brief A machine with [`A`] in XMM1 and [`B`] in XMM2, and all the flags set,
/// because no instruction of these changes one.
///
/// @return The machine.
fn machine() -> Machine {
    let mut machine = Machine::new().with_flags(Flags::ALL);
    machine.cpu.set_xmm(xmm(1), A);
    machine.cpu.set_xmm(xmm(2), B);
    machine
}

/// @brief Writes 16 bytes.
///
/// @param machine Where.
///
/// @param address The address.
///
/// @param value The bytes, the lowest first.
fn poke(machine: &mut Machine, address: u64, value: u128) {
    machine
        .space
        .write(address, &value.to_le_bytes())
        .expect("it is writable");
}

/// @brief Reads 16 bytes.
///
/// @param machine Where.
///
/// @param address The address.
///
/// @return The bytes, the lowest first.
fn peek(machine: &Machine, address: u64) -> u128 {
    u128::from(machine.peek(address + 8)) << 64 | u128::from(machine.peek(address))
}

/// @brief A general protection fault for an address that is not aligned.
///
/// @param address The address.
///
/// @return The error.
fn misaligned(address: u64) -> StepError {
    let cause = Protection::Misaligned { address };
    StepError::Exception(Exception::GeneralProtection(cause))
}

#[test]
fn there_are_16_registers_that_share_nothing() {
    let mut machine = Machine::new();
    assert_eq!(Xmm::new(16), None);
    for number in 0..16 {
        assert_eq!(machine.cpu.xmm(xmm(number)), 0);
        machine.cpu.set_xmm(xmm(number), A + u128::from(number));
    }
    for number in 0..16 {
        assert_eq!(xmm(number).number(), number);
        assert_eq!(machine.cpu.xmm(xmm(number)), A + u128::from(number));
    }
    assert_eq!(machine.cpu.mxcsr(), 0x1f80);
    machine.cpu.set_mxcsr(0x1fa0);
    assert_eq!(machine.cpu.mxcsr(), 0x1fa0);
}

#[test]
fn operations_on_two_vectors() {
    use Mnemonic::{
        Paddd, Pand, Pcmpeqb, Pcmpeqd, Por, Psubb, Punpckhbw, Punpckhdq, Punpckhwd, Punpcklbw,
        Punpckldq, Punpcklqdq, Punpcklwd, Pxor,
    };
    let top = 0x7fff_ffff_ffff_ffff_0000_0001_8000_0000;
    let one = 0x0000_0001_0000_0001_0000_0001_8000_0000;
    for (name, a, b, result) in [
        // No element carries into the next one.
        (Paddd, top, one, 0x8000_0000_0000_0000_0000_0002_0000_0000),
        (
            Psubb,
            0x0001_0203_0000_0000_0000_0000_0000_ff80,
            0x0101_0101_0000_0000_0000_0000_0000_0001,
            0xff00_0102_0000_0000_0000_0000_0000_ff7f,
        ),
        (Pand, A, 0xff << 40, 0x05 << 40),
        (Por, A, 0xf0 << 40, A | 0xf0 << 40),
        (Pxor, A, B, 0x1010_1010_1010_1010_1010_1010_1010_1010),
        (Pcmpeqb, A, A ^ 0x0100_0000, !0xff00_0000),
        (Pcmpeqd, A, A ^ 0x0100_0000, !0xffff_ffff),
        (Punpcklbw, A, B, 0x1707_1606_1505_1404_1303_1202_1101_1000),
        (Punpcklwd, A, B, 0x1716_0706_1514_0504_1312_0302_1110_0100),
        (Punpckldq, A, B, 0x1716_1514_0706_0504_1312_1110_0302_0100),
        (Punpcklqdq, A, B, 0x1716_1514_1312_1110_0706_0504_0302_0100),
        (Punpckhbw, A, B, 0x1f0f_1e0e_1d0d_1c0c_1b0b_1a0a_1909_1808),
        (Punpckhwd, A, B, 0x1f1e_0f0e_1d1c_0d0c_1b1a_0b0a_1918_0908),
        (Punpckhdq, A, B, 0x1f1e_1d1c_0f0e_0d0c_1b1a_1918_0b0a_0908),
    ] {
        let mut start = machine();
        start.cpu.set_xmm(xmm(9), a);
        start.cpu.set_xmm(xmm(10), b);
        poke(&mut start, DATA + 16, b);
        for from in [vector(10), fixed(DATA + 16, W128)] {
            let mut machine = start.clone();
            machine.run(&inst(name, W128, &[vector(9), from]));
            assert_eq!(machine.cpu.xmm(xmm(9)), result, "{name}");
            assert_eq!(machine.cpu.xmm(xmm(10)), b, "{name}");
            assert_eq!(machine.cpu.flags(), Flags::ALL, "{name}");
        }
    }
    // The same register twice.
    for (name, result) in [(Pxor, 0), (Pcmpeqd, u128::MAX)] {
        let mut machine = machine();
        machine.run(&inst(name, W128, &[vector(1), vector(1)]));
        assert_eq!(machine.cpu.xmm(xmm(1)), result, "{name}");
    }
}

#[test]
fn operations_with_a_constant() {
    use Mnemonic::{Pshufd, Pslldq, Psrldq, Shufps};
    for (name, order, result) in [
        (Pshufd, 0b11_10_01_00, B),
        (Pshufd, 0, 0x1312_1110_1312_1110_1312_1110_1312_1110),
        (
            Pshufd,
            0b00_01_10_11,
            0x1312_1110_1716_1514_1b1a_1918_1f1e_1d1c,
        ),
        // The lower half comes from the destination.
        (
            Shufps,
            0b00_01_10_11,
            0x1312_1110_1716_1514_0b0a_0908_0f0e_0d0c,
        ),
        (
            Shufps,
            0b11_10_11_10,
            0x1f1e_1d1c_1b1a_1918_0f0e_0d0c_0b0a_0908,
        ),
    ] {
        let mut machine = machine();
        poke(&mut machine, DATA, B);
        let mut from_memory = machine.clone();
        let order = Operand::Imm(order);
        machine.run(&inst(name, W128, &[vector(1), vector(2), order]));
        assert_eq!(machine.cpu.xmm(xmm(1)), result, "{name} {order:?}");
        from_memory.run(&inst(name, W128, &[vector(1), fixed(DATA, W128), order]));
        assert_eq!(from_memory.cpu.xmm(xmm(1)), result, "{name} {order:?}");
    }
    for (name, count, result) in [
        (Psrldq, 0, A),
        (Psrldq, 3, 0x000f_0e0d_0c0b_0a09_0807_0605_0403),
        (Psrldq, 15, 0x0f),
        (Psrldq, 16, 0),
        (Psrldq, 255, 0),
        (Pslldq, 0, A),
        (Pslldq, 3, 0x0c0b_0a09_0807_0605_0403_0201_0000_0000),
        (Pslldq, 15, 0),
        (Pslldq, 16, 0),
        (Pslldq, 255, 0),
    ] {
        let mut machine = machine();
        machine.run(&inst(name, W128, &[vector(1), Operand::Imm(count)]));
        assert_eq!(machine.cpu.xmm(xmm(1)), result, "{name} {count}");
    }
}

#[test]
fn shifts_of_each_element() {
    use Mnemonic::{Pslld, Psrld};
    for (name, count, result) in [
        (Pslld, 0, A),
        (Pslld, 8, 0x0e0d_0c00_0a09_0800_0605_0400_0201_0000),
        (Pslld, 32, 0),
        (Pslld, 255, 0),
        (Psrld, 0, A),
        (Psrld, 8, 0x000f_0e0d_000b_0a09_0007_0605_0003_0201),
        (Psrld, 32, 0),
        (Psrld, 255, 0),
    ] {
        let mut machine = machine();
        machine.run(&inst(name, W128, &[vector(1), Operand::Imm(count)]));
        assert_eq!(machine.cpu.xmm(xmm(1)), result, "{name} {count}");
        // The number is the lower half, and the rest does not matter.
        let by = u128::from(count.unsigned_abs());
        poke(&mut machine, DATA, by | 7 << 64);
        machine.cpu.set_xmm(xmm(1), A);
        machine.run(&inst(name, W128, &[vector(1), fixed(DATA, W128)]));
        assert_eq!(machine.cpu.xmm(xmm(1)), result, "{name} {count}");
        // All of its 64 bits count.
        machine.cpu.set_xmm(xmm(3), 1 << 32);
        machine.run(&inst(name, W128, &[vector(1), vector(3)]));
        assert_eq!(machine.cpu.xmm(xmm(1)), 0);
    }
}

#[test]
fn copies_of_128_bits() {
    for name in [Mnemonic::Movdqa, Mnemonic::Movdqu] {
        let mut machine = machine();
        machine.run(&inst(name, W128, &[vector(15), vector(2)]));
        assert_eq!(machine.cpu.xmm(xmm(15)), B);
        machine.run(&inst(name, W128, &[fixed(DATA + 32, W128), vector(1)]));
        assert_eq!(peek(&machine, DATA + 32), A);
        machine.run(&inst(name, W128, &[vector(2), fixed(DATA + 32, W128)]));
        assert_eq!(machine.cpu.xmm(xmm(2)), A);
        assert_eq!(machine.cpu.flags(), Flags::ALL);
    }
    // From one page to the next.
    let place = fixed(DATA + PAGE - 7, W128);
    let mut machine = machine();
    machine.run(&inst(Mnemonic::Movdqu, W128, &[place, vector(1)]));
    machine.run(&inst(Mnemonic::Movdqu, W128, &[vector(3), place]));
    assert_eq!(machine.cpu.xmm(xmm(3)), A);
}

#[test]
fn movd_clears_what_it_does_not_load() {
    let low = 0x0706_0504_0302_0100;
    for (width, value) in [(W32, low & 0xffff_ffff), (W64, low)] {
        let rax = Operand::Reg(Reg::new(Gpr::Rax, width));
        let mut machine = machine().with(&[(Gpr::Rax, u64::MAX)]);
        machine.run(&inst(Mnemonic::Movd, width, &[rax, vector(1)]));
        assert_eq!(machine.gpr(Gpr::Rax), value);
        machine.run(&inst(Mnemonic::Movd, width, &[vector(2), rax]));
        assert_eq!(machine.cpu.xmm(xmm(2)), value.into());
        machine.run(&inst(
            Mnemonic::Movd,
            width,
            &[fixed(DATA, width), vector(1)],
        ));
        assert_eq!(machine.peek(DATA), value);
        machine.cpu.set_xmm(xmm(2), u128::MAX);
        machine.run(&inst(
            Mnemonic::Movd,
            width,
            &[vector(2), fixed(DATA, width)],
        ));
        assert_eq!(machine.cpu.xmm(xmm(2)), value.into());
    }
    let mut machine = machine();
    machine.run(&inst(Mnemonic::Movd, W64, &[vector(2), vector(1)]));
    assert_eq!(machine.cpu.xmm(xmm(2)), low.into());
}

#[test]
fn halves_are_loaded_and_stored_alone() {
    let new = 0xf7f6_f5f4_f3f2_f1f0;
    for (name, loaded, stored) in [
        (
            Mnemonic::Movhps,
            0xf7f6_f5f4_f3f2_f1f0_0706_0504_0302_0100,
            0x0f0e_0d0c_0b0a_0908,
        ),
        (
            Mnemonic::Movlps,
            0x0f0e_0d0c_0b0a_0908_f7f6_f5f4_f3f2_f1f0,
            0x0706_0504_0302_0100,
        ),
    ] {
        // Eight bytes do not have to be aligned.
        let place = fixed(DATA + 3, W64);
        let mut machine = machine().with_memory(DATA + 3, new);
        let mut other = machine.clone();
        machine.run(&inst(name, W64, &[vector(1), place]));
        assert_eq!(machine.cpu.xmm(xmm(1)), loaded, "{name}");
        other.run(&inst(name, W64, &[place, vector(1)]));
        assert_eq!(other.peek(DATA + 3), stored, "{name}");
        assert_eq!(other.peek(DATA + 11), 0, "{name}");
    }
}

#[test]
fn pmovmskb_takes_the_highest_bits() {
    let to = Operand::Reg(Reg::new(Gpr::Rax, W32));
    for (value, mask) in [
        (0, 0),
        (u128::MAX, 0xffff),
        (0x7f << 120 | 0x80, 1),
        (0x80 << 120 | 0x80 << 8, 0x8002),
    ] {
        let mut machine = machine().with(&[(Gpr::Rax, u64::MAX)]);
        machine.cpu.set_xmm(xmm(3), value);
        machine.run(&inst(Mnemonic::Pmovmskb, W32, &[to, vector(3)]));
        assert_eq!(machine.gpr(Gpr::Rax), mask, "{value:#x}");
    }
}

#[test]
fn an_operand_that_is_not_aligned_is_a_protection_fault() {
    let order = Operand::Imm(0);
    for address in [DATA + 1, DATA + 8, DATA + 15, HOLE - 8, HOLE + 8, 0x66_0001] {
        let place = fixed(address, W128);
        for (name, operands) in [
            (Mnemonic::Movdqa, vec![vector(1), place]),
            (Mnemonic::Movdqa, vec![place, vector(1)]),
            (Mnemonic::Pxor, vec![vector(1), place]),
            (Mnemonic::Pshufd, vec![vector(1), place, order]),
        ] {
            // Before the page or the address are looked at.
            let error = machine().refuse(&inst(name, W128, &operands));
            assert_eq!(error, misaligned(address), "{name}");
        }
    }
    let text = misaligned(0x1234).to_string();
    assert!(text.contains("0x1234"), "{text}");
}

#[test]
fn a_vector_that_cannot_be_accessed_changes_nothing() {
    let end = ROM + PAGE;
    for (name, address, store, error) in [
        (
            Mnemonic::Movdqa,
            ROM,
            true,
            page_fault(denied(ROM, Access::Write)),
        ),
        // The first bytes could be written, and are not.
        (
            Mnemonic::Movdqu,
            ROM - 9,
            true,
            page_fault(denied(ROM, Access::Write)),
        ),
        (Mnemonic::Movdqu, end - 9, false, page_fault(unmapped(end))),
        (Mnemonic::Movdqa, end, false, page_fault(unmapped(end))),
        (Mnemonic::Pxor, end, false, page_fault(unmapped(end))),
        (Mnemonic::Pxor, HOLE, false, protection(HOLE)),
        (Mnemonic::Movdqu, HOLE - 1, false, protection(HOLE)),
        (Mnemonic::Movdqu, HOLE, true, protection(HOLE)),
    ] {
        let place = Operand::Mem(at(Gpr::Rbx, W128));
        let operands = if store {
            [place, vector(1)]
        } else {
            [vector(1), place]
        };
        let mut machine = machine().with(&[(Gpr::Rbx, address)]);
        let got = machine.refuse(&inst(name, W128, &operands));
        assert_eq!(got, error, "{name} {address:#x}");
    }
    let place = Operand::Mem(at(Gpr::Rsp, W128));
    let mut machine = machine().with(&[(Gpr::Rsp, HOLE)]);
    let got = machine.refuse(&inst(Mnemonic::Movdqa, W128, &[vector(1), place]));
    assert_eq!(got, stack_fault(HOLE));
    for name in [Mnemonic::Movhps, Mnemonic::Movlps, Mnemonic::Movd] {
        let to = fixed(ROM - 4, W64);
        let got = machine.refuse(&inst(name, W64, &[to, vector(1)]));
        assert_eq!(got, page_fault(denied(ROM, Access::Write)), "{name}");
        let got = machine.refuse(&inst(name, W64, &[vector(1), fixed(end, W64)]));
        assert_eq!(got, page_fault(unmapped(end)), "{name}");
    }
}

#[test]
fn a_vector_in_the_wrong_place_is_not_supported() {
    let rax = |width: Width| Operand::Reg(Reg::new(Gpr::Rax, width));
    let small = fixed(DATA, W64);
    let imm = Operand::Imm(0);
    for (name, width, operands) in [
        (Mnemonic::Add, W64, vec![vector(1), rax(W64)]),
        (Mnemonic::Mov, W64, vec![vector(1), rax(W64)]),
        (Mnemonic::Mov, W64, vec![fixed(DATA, W128), rax(W64)]),
        (Mnemonic::Movdqa, W128, vec![vector(1), small]),
        (Mnemonic::Movdqa, W128, vec![small, vector(1)]),
        (Mnemonic::Pxor, W128, vec![vector(1), rax(W64)]),
        (Mnemonic::Pxor, W128, vec![small, vector(1)]),
        (Mnemonic::Pmovmskb, W32, vec![vector(1), rax(W32)]),
        (Mnemonic::Movhps, W64, vec![vector(1), vector(2)]),
        (Mnemonic::Pshufd, W128, vec![vector(1), vector(2)]),
        (Mnemonic::Psrldq, W128, vec![small, imm]),
        (Mnemonic::Pslld, W128, vec![small, imm]),
        (Mnemonic::Psrld, W128, vec![vector(1), small]),
    ] {
        let error = machine().refuse(&inst(name, width, &operands));
        assert!(matches!(error, StepError::Unsupported { .. }), "{name}");
    }
}
