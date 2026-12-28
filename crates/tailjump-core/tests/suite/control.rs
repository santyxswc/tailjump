/*
 * @file control.rs
 * @brief The stack, the branches and the system call.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The stack, the branches and the system call.

use tailjump_core::cpu::Flags;
use tailjump_core::exec::{Exception, Step};
use tailjump_core::inst::Mem;
use tailjump_core::inst::Width::{W16, W64};
use tailjump_core::inst::{Condition, Gpr, Mnemonic, Operand};

use crate::machine::{CODE, DATA, LENGTH, Machine, at, inst, reg};

/// @brief RSP of the machines of these tests.
const STACK: u64 = DATA + 0x800;

/// @brief Address of the instruction after the first one.
const NEXT: u64 = CODE + LENGTH as u64;

/// @brief A machine with RSP at [`STACK`].
///
/// @return The machine.
fn machine() -> Machine {
    Machine::new().with(&[(Gpr::Rsp, STACK)])
}

#[test]
fn push_and_pop_move_the_stack_by_their_width() {
    for (width, size, stored) in [(W64, 8, 0x3333_3333_3333_3333), (W16, 2, 0x3333)] {
        let mut machine = machine().with_memory(STACK - 8, 0);
        machine.run(&inst(Mnemonic::Push, width, &[reg(Gpr::Rbx, width)]));
        assert_eq!(machine.gpr(Gpr::Rsp), STACK - size);
        assert_eq!(machine.peek(STACK - size), stored);
        machine.run(&inst(Mnemonic::Pop, width, &[reg(Gpr::Rax, width)]));
        assert_eq!(machine.gpr(Gpr::Rsp), STACK);
        assert_eq!(machine.gpr(Gpr::Rax), stored);
        machine.run(&inst(Mnemonic::Push, width, &[Operand::Imm(-2)]));
        assert_eq!(machine.peek(STACK - size) & width.mask(), width.mask() - 1);
    }
}

#[test]
fn the_stack_pointer_is_also_an_operand() {
    let rsp = reg(Gpr::Rsp, W64);
    let mut machine = machine().with_memory(STACK, 0x1234);
    machine.run(&inst(Mnemonic::Push, W64, &[rsp]));
    assert_eq!(machine.peek(STACK - 8), STACK, "the value before the push");
    machine.run(&inst(
        Mnemonic::Push,
        W64,
        &[Operand::Mem(at(Gpr::Rsp, W64))],
    ));
    assert_eq!(machine.peek(STACK - 16), STACK);
    machine.run(&inst(Mnemonic::Pop, W64, &[rsp]));
    assert_eq!(machine.gpr(Gpr::Rsp), STACK, "the value and not the move");
    // The address of the destination is computed after the move.
    let mem = Mem {
        displacement: 8,
        ..at(Gpr::Rsp, W64)
    };
    machine.run(&inst(Mnemonic::Pop, W64, &[Operand::Mem(mem)]));
    assert_eq!(machine.peek(STACK + 16), 0x1234);
    assert_eq!(machine.gpr(Gpr::Rsp), STACK + 8);
}

#[test]
fn leave_discards_the_frame() {
    for (width, size, rbp) in [(W64, 8, 0xaaaa_bbbb), (W16, 2, STACK & !0xffff | 0xbbbb)] {
        let mut machine = machine()
            .with(&[(Gpr::Rsp, 0), (Gpr::Rbp, STACK)])
            .with_memory(STACK, 0xaaaa_bbbb);
        machine.run(&inst(Mnemonic::Leave, width, &[]));
        assert_eq!(machine.gpr(Gpr::Rsp), STACK + size);
        assert_eq!(machine.gpr(Gpr::Rbp), rbp);
    }
}

#[test]
fn branches_go_where_the_operand_says() {
    let target = 0x1234_5678;
    let start = machine()
        .with(&[(Gpr::Rax, target), (Gpr::Rbx, DATA)])
        .with_memory(DATA, target);
    for operand in [
        Operand::Target(target),
        reg(Gpr::Rax, W64),
        Operand::Mem(at(Gpr::Rbx, W64)),
    ] {
        let mut jumping = start.clone();
        let jmp = inst(Mnemonic::Jmp, W64, &[operand]);
        assert_eq!(jumping.execute(&jmp), Ok(Step::Finished));
        assert_eq!(jumping.cpu.rip(), target);
        assert_eq!(jumping.gpr(Gpr::Rsp), STACK);

        let mut calling = start.clone();
        let call = inst(Mnemonic::Call, W64, &[operand]);
        assert_eq!(calling.execute(&call), Ok(Step::Finished));
        assert_eq!(calling.cpu.rip(), target);
        assert_eq!(calling.gpr(Gpr::Rsp), STACK - 8);
        assert_eq!(calling.peek(STACK - 8), NEXT);

        for (operands, released) in [(vec![], 0), (vec![Operand::Imm(0xfff0)], 0xfff0)] {
            let mut returning = calling.clone();
            let ret = inst(Mnemonic::Ret, W64, &operands);
            assert_eq!(returning.execute(&ret), Ok(Step::Finished));
            assert_eq!(returning.cpu.rip(), NEXT);
            assert_eq!(returning.gpr(Gpr::Rsp), STACK + released);
        }
    }
    // The target of a call through the stack is read before the push.
    let mut machine = machine().with_memory(STACK, target);
    let call = inst(Mnemonic::Call, W64, &[Operand::Mem(at(Gpr::Rsp, W64))]);
    assert_eq!(machine.execute(&call), Ok(Step::Finished));
    assert_eq!(machine.cpu.rip(), target);
}

#[test]
fn a_conditional_jump_may_not_be_taken() {
    let jump = |condition| inst(Mnemonic::Jcc(condition), W64, &[Operand::Target(0x99)]);
    for (condition, flags, rip) in [
        (Condition::Equal, Flags::ZF, 0x99),
        (Condition::Equal, Flags::CF, NEXT),
        (Condition::Less, Flags::OF, 0x99),
        (Condition::Greater, Flags::ZF, NEXT),
    ] {
        let mut machine = machine().with_flags(flags);
        assert_eq!(machine.execute(&jump(condition)), Ok(Step::Finished));
        assert_eq!(machine.cpu.rip(), rip);
    }
}

#[test]
fn loop_counts_in_rcx_and_keeps_the_flags() {
    let instruction = inst(Mnemonic::Loop, W64, &[Operand::Target(0x99)]);
    for (count, left, rip) in [
        (2, 1, 0x99),
        (1, 0, NEXT),
        (0, u64::MAX, 0x99),
        (1 << 32, 0xffff_ffff, 0x99),
    ] {
        let mut machine = machine().with(&[(Gpr::Rcx, count)]).with_flags(Flags::ALL);
        assert_eq!(machine.execute(&instruction), Ok(Step::Finished));
        assert_eq!((machine.gpr(Gpr::Rcx), machine.cpu.rip()), (left, rip));
        assert_eq!(machine.cpu.flags(), Flags::ALL);
    }
}

#[test]
fn a_breakpoint_is_after_the_instruction() {
    let mut machine = machine();
    let mut expected = machine.cpu.clone();
    let error = machine.execute(&inst(Mnemonic::Int3, W64, &[]));
    assert_eq!(error, Err(Exception::Breakpoint.into()));
    expected.set_rip(NEXT);
    assert_eq!(machine.cpu, expected, "nothing else changes");
}

#[test]
fn a_system_call_is_for_the_caller() {
    let mut machine = machine().with_flags(Flags::CF | Flags::DF);
    let before = machine.clone();
    let syscall = inst(Mnemonic::Syscall, W64, &[]);
    assert_eq!(machine.execute(&syscall), Ok(Step::Syscall));
    assert_eq!(machine.cpu.rip(), NEXT);
    assert_eq!(machine.gpr(Gpr::Rcx), NEXT);
    assert_eq!(machine.gpr(Gpr::R11), 0x603);
    let mut expected = before.cpu.clone();
    expected.set_rip(NEXT);
    expected.set_gpr(Gpr::Rcx, NEXT);
    expected.set_gpr(Gpr::R11, 0x603);
    expected.set_time_stamp(1);
    assert_eq!(machine.cpu, expected, "nothing else changes");
}
