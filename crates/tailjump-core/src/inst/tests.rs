/*
 * @file tests.rs
 * @brief Tests of the instruction representation.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Tests of the instruction representation.

#![allow(clippy::expect_used)]

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::mem::size_of;

use super::{
    Condition, DecodeError, Gpr, Inst, Mem, Mnemonic, Operand, Reg, RegPart, Repeat, Scale, Width,
};

#[test]
fn an_instruction_fits_in_a_cache_line() {
    assert_eq!(size_of::<Mem>(), 16);
    assert!(size_of::<Inst>() <= 64, "{} bytes", size_of::<Inst>());
}

#[test]
fn an_instruction_keeps_what_it_is_given() {
    let operands = [
        Operand::Reg(Reg::new(Gpr::Rdx, Width::W32)),
        Operand::Mem(Mem::absolute(u64::MAX, Width::W32)),
        Operand::Imm(-2),
    ];
    let inst = Inst::new(Mnemonic::Imul, Width::W32, 11, &operands).expect("valid");
    assert_eq!(inst.mnemonic(), Mnemonic::Imul);
    assert_eq!((inst.width(), inst.length()), (Width::W32, 11));
    assert_eq!(inst.operands(), operands);
    assert_eq!((inst.repeat(), inst.lock()), (Repeat::Once, false));

    let changed = inst.with_repeat(Repeat::Repne).with_lock(true);
    assert_eq!((changed.repeat(), changed.lock()), (Repeat::Repne, true));
    assert_ne!(changed, inst);
}

#[test]
fn an_impossible_instruction_is_refused() {
    let new = |length, operands: &[Operand]| Inst::new(Mnemonic::Nop, Width::W64, length, operands);
    assert!(new(1, &[]).is_some_and(|inst| inst.operands().is_empty()));
    assert!(new(15, &[Operand::Imm(0); 3]).is_some());
    assert_eq!(new(0, &[]), None);
    assert_eq!(new(16, &[]), None);
    assert_eq!(new(1, &[Operand::Imm(0); 4]), None);
    assert_eq!(new(1, &[Operand::Imm(0); 256]), None);
}

#[test]
fn every_mnemonic_is_listed_once() {
    let written: Vec<String> = Mnemonic::ALL.iter().map(ToString::to_string).collect();
    let mut unique = written.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), written.len());

    let mut names: Vec<&str> = Mnemonic::ALL.iter().map(|m| m.name()).collect();
    // Entries with the same name are together, so this leaves one of each.
    names.dedup();
    assert_eq!(names.len(), 97);
    assert_eq!(written.len(), 94 + 3 * Condition::ALL.len());
}

#[test]
fn a_condition_is_part_of_what_is_written() {
    let written = |mnemonic: Mnemonic| mnemonic.to_string();
    assert_eq!(written(Mnemonic::Jcc(Condition::NotEqual)), "jne");
    assert_eq!(written(Mnemonic::Setcc(Condition::Greater)), "setg");
    assert_eq!(written(Mnemonic::Cmovcc(Condition::AboveOrEqual)), "cmovae");
    assert_eq!(written(Mnemonic::Xor), "xor");
    assert_eq!(Mnemonic::Jcc(Condition::NotEqual).name(), "jcc");
}

#[test]
fn only_four_registers_have_a_high_byte() {
    for (number, gpr) in Gpr::ALL.into_iter().enumerate() {
        assert_eq!(usize::from(gpr.number()), number);
        let high = Reg::high_byte(gpr);
        assert_eq!(high.is_some(), number < 4);
        if let Some(high) = high {
            assert_eq!((high.gpr(), high.width()), (gpr, Width::W8));
            assert_eq!(high.part(), RegPart::HighByte);
            assert_ne!(high, Reg::new(gpr, Width::W8));
        }
    }
    assert_eq!(
        Reg::new(Gpr::R8, Width::W16).part(),
        RegPart::Low(Width::W16)
    );
}

#[test]
fn sizes_and_factors_are_powers_of_two() {
    assert_eq!(Width::ALL.map(Width::bytes), [1, 2, 4, 8]);
    for width in Width::ALL {
        assert_eq!(width.bits(), 8 * u32::from(width.bytes()));
        assert_eq!(width.mask().trailing_ones(), width.bits());
        assert_eq!(width.mask().count_ones(), width.bits());
    }
    assert_eq!((Width::W128.bytes(), Width::W128.bits()), (16, 128));
    assert_eq!(Width::W128.mask(), u64::MAX);
    let scales = [Scale::One, Scale::Two, Scale::Four, Scale::Eight];
    assert_eq!(scales.map(Scale::factor), [1, 2, 4, 8]);
}

#[test]
fn an_error_says_what_happened() {
    assert!(DecodeError::NeedMoreBytes.to_string().contains("end"));
    assert!(DecodeError::Invalid.to_string().contains("not a valid"));
    let unsupported = DecodeError::Unsupported {
        length: 2,
        mnemonic: String::from("emms"),
    };
    assert_eq!(
        unsupported.to_string(),
        "this form of `emms` (2 bytes) is not supported"
    );
}
