/*
 * @file processor.rs
 * @brief What the processor says about itself, and its clock.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief What the processor says about itself, and its clock.

use tailjump_core::cpu::Flags;
use tailjump_core::cpu::cpuid::{FEATURES, cpuid};
use tailjump_core::exec::Step;
use tailjump_core::inst::Width::{W8, W32, W64};
use tailjump_core::inst::{Gpr, Mnemonic, Operand, Repeat};

use crate::machine::{DATA, Machine, at, inst, reg};

#[test]
fn cpuid_answers_for_the_lower_halves() {
    let instruction = inst(Mnemonic::Cpuid, W32, &[]);
    for function in [0, 1, 0x8000_0001, 0x7] {
        let dirty = 0xffff_ffff_0000_0000 | u64::from(function);
        let mut machine = Machine::new()
            .with(&[(Gpr::Rax, dirty), (Gpr::Rcx, u64::MAX)])
            .with_flags(Flags::ALL);
        machine.run(&instruction);
        let leaf = cpuid(function, 0);
        let got = [Gpr::Rax, Gpr::Rbx, Gpr::Rcx, Gpr::Rdx].map(|gpr| machine.gpr(gpr));
        assert_eq!(got, [leaf.eax, leaf.ebx, leaf.ecx, leaf.edx].map(u64::from));
        assert_eq!(machine.cpu.flags(), Flags::ALL);
    }
    let mut machine = Machine::new().with(&[(Gpr::Rax, 1)]);
    machine.run(&instruction);
    assert_eq!(machine.gpr(Gpr::Rdx), FEATURES.into());
}

#[test]
fn the_clock_counts_instructions() {
    let rdtsc = inst(Mnemonic::Rdtsc, W32, &[]);
    let nop = inst(Mnemonic::Nop, W32, &[]);
    let mut machine = Machine::new().with(&[(Gpr::Rax, u64::MAX), (Gpr::Rdx, u64::MAX)]);
    machine.cpu.set_time_stamp(0x7_ffff_fffe);
    machine.run(&rdtsc);
    assert_eq!(machine.gpr(Gpr::Rax), 0xffff_fffe);
    assert_eq!(machine.gpr(Gpr::Rdx), 7);
    machine.run(&nop);
    machine.run(&rdtsc);
    assert_eq!((machine.gpr(Gpr::Rax), machine.gpr(Gpr::Rdx)), (0, 8));
    assert_eq!(machine.cpu.time_stamp(), 0x8_0000_0001);
}

#[test]
fn the_clock_counts_iterations_and_not_failures() {
    let to = Operand::Mem(at(Gpr::Rdi, W8));
    let stos = inst(Mnemonic::Stos, W8, &[to, reg(Gpr::Rax, W8)]).with_repeat(Repeat::Rep);
    let mut machine = Machine::new().with(&[(Gpr::Rdi, DATA), (Gpr::Rcx, 3)]);
    while machine.execute(&stos) == Ok(Step::Repeating) {}
    assert_eq!(machine.cpu.time_stamp(), 3);
    // `refuse` asserts that nothing changed, and the clock is part of it.
    machine.refuse(&inst(Mnemonic::Ud2, W64, &[]));
    assert_eq!(machine.cpu.time_stamp(), 3);
}
