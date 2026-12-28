/*
 * @file atomicity.rs
 * @brief An instruction that fails changes nothing, and says why.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief An instruction that fails changes nothing, and says why.

use tailjump_core::cpu::Flags;
use tailjump_core::exec::{Exception, Protection, StepError};
use tailjump_core::inst::Width::{self, W8, W16, W32, W64};
use tailjump_core::inst::{Condition, Gpr, Mem, Mnemonic, Operand, Repeat, Segment};
use tailjump_core::mem::{Access, Limit, Limits, Permissions};

use crate::machine::{
    CODE, DATA, Machine, ROM, at, fixed, inst, page_fault, protection, reg, stack_fault,
};
use crate::support::{HOLE, LIMITS, PAGE, RW, denied, map_anonymous, space_with, unmapped};

/// @brief An address where nothing is mapped.
const NOWHERE: u64 = 0x66_0000;

#[test]
fn a_destination_that_cannot_be_written() {
    use Mnemonic::{
        Adc, Add, And, Btr, Bts, Cmpxchg, Dec, Inc, Mov, Neg, Not, Or, Rol, Ror, Sar, Sbb, Setcc,
        Shl, Shld, Shr, Shrd, Sub, Xadd, Xchg, Xor,
    };
    let rcx = |width| reg(Gpr::Rcx, width);
    let one = Operand::Imm(1);
    for width in Width::ALL {
        let from = rcx(width);
        let mut forms: Vec<(Mnemonic, Vec<Operand>)> = Vec::new();
        for name in [Adc, Add, And, Cmpxchg, Mov, Or, Sbb, Sub, Xadd, Xchg, Xor] {
            forms.push((name, vec![from]));
        }
        for name in [Dec, Inc, Neg, Not] {
            forms.push((name, vec![]));
        }
        for name in [Rol, Ror, Sar, Shl, Shr] {
            forms.push((name, vec![one]));
            // Also when there is nothing to change.
            forms.push((name, vec![Operand::Imm(0)]));
        }
        if width == W8 {
            forms.push((Setcc(Condition::Equal), vec![]));
        } else {
            forms.push((Btr, vec![one]));
            forms.push((Bts, vec![one]));
            forms.push((Shld, vec![from, one]));
            forms.push((Shrd, vec![from, Operand::Imm(0)]));
        }
        for (name, rest) in forms {
            // The first byte that fails is the second or a later one here.
            let crossing = ROM - u64::from(width.bytes()) / 2;
            for (address, fault) in [
                (ROM, denied(ROM, Access::Write)),
                (crossing, denied(ROM, Access::Write)),
                (NOWHERE, unmapped(NOWHERE)),
            ] {
                let to = Operand::Mem(at(Gpr::Rbx, width));
                let operands = [&[to], &rest[..]].concat();
                let mut machine = Machine::new()
                    .with(&[(Gpr::Rbx, address)])
                    .with_flags(Flags::ALL);
                let error = machine.refuse(&inst(name, width, &operands));
                assert_eq!(error, page_fault(fault), "{name} {width:?} {address:#x}");
            }
        }
    }
}

#[test]
fn a_source_that_cannot_be_read() {
    let mem = |width| fixed(NOWHERE, width);
    let rax = |width| reg(Gpr::Rax, width);
    for (name, width, operands) in [
        (Mnemonic::Add, W64, vec![rax(W64), mem(W64)]),
        (Mnemonic::Cmp, W32, vec![mem(W32), Operand::Imm(1)]),
        (Mnemonic::Cmp, W32, vec![rax(W32), mem(W32)]),
        (Mnemonic::Test, W8, vec![mem(W8), rax(W8)]),
        (Mnemonic::Mov, W32, vec![rax(W32), mem(W32)]),
        (Mnemonic::Movzx, W32, vec![rax(W32), mem(W8)]),
        (Mnemonic::Movsx, W64, vec![rax(W64), mem(W16)]),
        (Mnemonic::Bsf, W64, vec![rax(W64), mem(W64)]),
        (Mnemonic::Bsr, W64, vec![rax(W64), mem(W64)]),
        (Mnemonic::Bt, W64, vec![mem(W64), Operand::Imm(1)]),
        (Mnemonic::Mul, W64, vec![mem(W64)]),
        (Mnemonic::Imul, W64, vec![mem(W64)]),
        (Mnemonic::Imul, W64, vec![rax(W64), mem(W64)]),
        (
            Mnemonic::Imul,
            W64,
            vec![rax(W64), mem(W64), Operand::Imm(3)],
        ),
        (Mnemonic::Div, W64, vec![mem(W64)]),
        (Mnemonic::Idiv, W64, vec![mem(W64)]),
        (Mnemonic::Push, W64, vec![mem(W64)]),
        (Mnemonic::Jmp, W64, vec![mem(W64)]),
        (Mnemonic::Call, W64, vec![mem(W64)]),
        // The condition does not hold, and the source is read all the same.
        (
            Mnemonic::Cmovcc(Condition::NotEqual),
            W32,
            vec![rax(W32), mem(W32)],
        ),
    ] {
        let mut machine = Machine::new().with_flags(Flags::ALL);
        let error = machine.refuse(&inst(name, width, &operands));
        assert_eq!(error, page_fault(unmapped(NOWHERE)), "{name}");
    }
}

#[test]
fn a_fault_is_about_writing_when_the_operand_is_updated() {
    let mut machine = Machine::new().with_page(NOWHERE, Permissions::NONE);
    let operands = [fixed(NOWHERE, W32), Operand::Imm(1)];
    for (name, access) in [
        (Mnemonic::Add, Access::Write),
        (Mnemonic::Cmp, Access::Read),
    ] {
        let error = machine.refuse(&inst(name, W32, &operands));
        assert_eq!(error, page_fault(denied(NOWHERE, access)));
    }
    let mut machine = Machine::new().with_page(NOWHERE, Permissions::WRITE);
    let error = machine.refuse(&inst(Mnemonic::Add, W32, &operands));
    assert_eq!(error, page_fault(denied(NOWHERE, Access::Read)));
}

#[test]
fn the_stack_pointer_does_not_move() {
    let rax = reg(Gpr::Rax, W64);
    let read_only = denied(ROM, Access::Write);
    for (name, operands, rsp, fault) in [
        (Mnemonic::Push, vec![rax], ROM + 8, read_only),
        (Mnemonic::Push, vec![rax], ROM + 4, read_only),
        (Mnemonic::Push, vec![rax], DATA, unmapped(DATA - 8)),
        (
            Mnemonic::Call,
            vec![Operand::Target(CODE)],
            ROM + 8,
            read_only,
        ),
        (Mnemonic::Pop, vec![rax], ROM + PAGE, unmapped(ROM + PAGE)),
        (
            Mnemonic::Pop,
            vec![rax],
            ROM + PAGE - 4,
            unmapped(ROM + PAGE),
        ),
        (Mnemonic::Ret, vec![], NOWHERE, unmapped(NOWHERE)),
        (Mnemonic::Leave, vec![], NOWHERE, unmapped(NOWHERE)),
        // The stack can be read, and the destination cannot be written.
        (Mnemonic::Pop, vec![fixed(ROM, W64)], DATA, read_only),
    ] {
        let mut machine = Machine::new().with(&[(Gpr::Rsp, rsp), (Gpr::Rbp, rsp)]);
        let error = machine.refuse(&inst(name, W64, &operands));
        assert_eq!(error, page_fault(fault), "{name} {rsp:#x}");
    }
}

#[test]
fn an_address_that_is_not_canonical() {
    let load = |mem| {
        let operands = [reg(Gpr::Rax, W64), Operand::Mem(mem)];
        inst(Mnemonic::Mov, W64, &operands)
    };
    let with_segment = Mem {
        segment: Some(Segment::Fs),
        ..at(Gpr::Rbp, W64)
    };
    let as_index = Mem {
        base: None,
        index: Some(Gpr::Rbp),
        ..at(Gpr::Rbp, W64)
    };
    let push = inst(Mnemonic::Push, W64, &[reg(Gpr::Rax, W64)]);
    for (instruction, error) in [
        (load(at(Gpr::Rbx, W64)), protection(HOLE)),
        (load(with_segment), protection(HOLE)),
        (load(as_index), protection(HOLE)),
        // These go through the stack segment.
        (load(at(Gpr::Rbp, W64)), stack_fault(HOLE)),
        (load(at(Gpr::Rsp, W64)), stack_fault(HOLE)),
        (
            inst(Mnemonic::Pop, W64, &[reg(Gpr::Rax, W64)]),
            stack_fault(HOLE),
        ),
        (inst(Mnemonic::Ret, W64, &[]), stack_fault(HOLE)),
        (inst(Mnemonic::Leave, W64, &[]), stack_fault(HOLE)),
        (
            inst(Mnemonic::Not, W64, &[Operand::Mem(at(Gpr::Rsp, W64))]),
            stack_fault(HOLE),
        ),
    ] {
        let values = [Gpr::Rbx, Gpr::Rbp, Gpr::Rsp].map(|gpr| (gpr, HOLE));
        let mut machine = Machine::new().with(&values);
        assert_eq!(machine.refuse(&instruction), error, "{instruction:?}");
    }
    // The first byte is canonical here, and the last one is not.
    let mut machine = Machine::new().with(&[(Gpr::Rsp, HOLE + 4)]);
    assert_eq!(machine.refuse(&push), stack_fault(HOLE));
}

#[test]
fn a_branch_to_an_address_that_is_not_canonical() {
    let start = Machine::new()
        .with(&[(Gpr::Rax, HOLE), (Gpr::Rsp, DATA + 8)])
        .with_memory(DATA + 8, HOLE);
    for (name, operands) in [
        (Mnemonic::Jmp, vec![reg(Gpr::Rax, W64)]),
        (Mnemonic::Jmp, vec![Operand::Target(HOLE)]),
        (
            Mnemonic::Jcc(Condition::NotEqual),
            vec![Operand::Target(HOLE)],
        ),
        (Mnemonic::Call, vec![reg(Gpr::Rax, W64)]),
        (Mnemonic::Ret, vec![]),
    ] {
        let error = start.clone().refuse(&inst(name, W64, &operands));
        assert_eq!(error, protection(HOLE), "{name}");
    }
    // The stack of a call is checked before its destination.
    let call = inst(Mnemonic::Call, W64, &[reg(Gpr::Rax, W64)]);
    for (rsp, error) in [
        (ROM + 8, page_fault(denied(ROM, Access::Write))),
        (HOLE + 8, stack_fault(HOLE)),
    ] {
        let mut machine = start.clone().with(&[(Gpr::Rsp, rsp)]);
        assert_eq!(machine.refuse(&call), error);
    }
    // A jump that is not taken goes nowhere.
    let jump = inst(
        Mnemonic::Jcc(Condition::Equal),
        W64,
        &[Operand::Target(HOLE)],
    );
    let count = inst(Mnemonic::Loop, W64, &[Operand::Target(HOLE)]);
    let counting = start.clone().with(&[(Gpr::Rcx, 2)]);
    assert_eq!(counting.clone().refuse(&count), protection(HOLE));
    counting.with(&[(Gpr::Rcx, 1)]).run(&count);
    start.clone().run(&jump);
}

#[test]
fn hlt_is_privileged() {
    let error = Machine::new().refuse(&inst(Mnemonic::Hlt, W64, &[]));
    let cause = Exception::GeneralProtection(Protection::Privileged);
    assert_eq!(error, StepError::Exception(cause));
}

#[test]
fn ud2_is_not_a_valid_instruction() {
    let error = Machine::new().refuse(&inst(Mnemonic::Ud2, W64, &[]));
    assert_eq!(error, StepError::Exception(Exception::InvalidOpcode));
}

#[test]
fn a_limit_of_the_host_is_not_a_fault() {
    let mut space = space_with(Limits { pages: 1, ..LIMITS });
    map_anonymous(&mut space, DATA, 2, RW);
    map_anonymous(&mut space, ROM, 1, RW);
    let mut machine = Machine::new().with(&[(Gpr::Rdi, ROM - 4), (Gpr::Rcx, 2)]);
    machine.space = space;
    let limit = StepError::Limit(Limit::Pages);
    let to = Operand::Mem(at(Gpr::Rdi, W64));
    let rax = reg(Gpr::Rax, W64);
    let crossing = inst(Mnemonic::Mov, W64, &[to, rax]);
    assert_eq!(machine.refuse(&crossing), limit);
    let stos = inst(Mnemonic::Stos, W64, &[to, rax]).with_repeat(Repeat::Rep);
    assert_eq!(machine.refuse(&stos), limit);
    machine.cpu.set_gpr(Gpr::Rsp, ROM + 4);
    assert_eq!(machine.refuse(&inst(Mnemonic::Push, W64, &[rax])), limit);
    assert_eq!(machine.refuse(&inst(Mnemonic::Pop, W64, &[to])), limit);
    let xchg = inst(Mnemonic::Xchg, W64, &[to, rax]);
    assert_eq!(machine.refuse(&xchg), limit);
}

#[test]
fn operands_that_no_decoder_gives_are_not_supported() {
    let (rax, imm) = (reg(Gpr::Rax, W64), Operand::Imm(1));
    let mem = fixed(DATA, W64);
    let no_operand = [
        Mnemonic::Cld,
        Mnemonic::Cpuid,
        Mnemonic::Endbr64,
        Mnemonic::Hlt,
        Mnemonic::Int3,
        Mnemonic::Lfence,
        Mnemonic::Mfence,
        Mnemonic::Nop,
        Mnemonic::Rdtsc,
        Mnemonic::Sfence,
        Mnemonic::Std,
        Mnemonic::Syscall,
        Mnemonic::Ud2,
    ];
    let mut cases = vec![
        (Mnemonic::Bswap, W8, vec![]),
        (Mnemonic::Cdqe, W8, vec![]),
        (Mnemonic::Cqo, W8, vec![]),
        (Mnemonic::Cmpxchg, W64, vec![rax, mem]),
        (Mnemonic::Xadd, W64, vec![rax, mem]),
        (Mnemonic::Jmp, W16, vec![rax]),
        (Mnemonic::Call, W16, vec![rax]),
        (Mnemonic::Ret, W16, vec![]),
        (Mnemonic::Push, W32, vec![rax]),
        (Mnemonic::Pop, W8, vec![rax]),
        (Mnemonic::Leave, W32, vec![]),
        (Mnemonic::Xchg, W64, vec![mem, mem]),
        (Mnemonic::Pop, W64, vec![imm]),
        (Mnemonic::Mov, W64, vec![imm, rax]),
        (Mnemonic::Add, W64, vec![Operand::Target(1), rax]),
    ];
    for name in Mnemonic::ALL {
        let accepts_none = matches!(
            name,
            Mnemonic::Leave | Mnemonic::Ret | Mnemonic::Cdqe | Mnemonic::Cqo
        );
        if !no_operand.contains(name) && !accepts_none {
            cases.push((*name, W64, vec![]));
        }
    }
    for (name, width, operands) in cases {
        let machine = Machine::new().with(&[(Gpr::Rcx, 1)]);
        for repeat in [Repeat::Once, Repeat::Rep] {
            let instruction = inst(name, width, &operands).with_repeat(repeat);
            let expected = StepError::Unsupported {
                length: 3,
                mnemonic: name.to_string(),
            };
            assert_eq!(machine.clone().refuse(&instruction), expected);
        }
    }
}
