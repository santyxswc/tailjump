/*
 * @file support.rs
 * @brief Records for the tests.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief Records for the tests.

use tailjump_core::cpu::Cpu;
use tailjump_core::inst::{Gpr, Xmm};
use tailjump_core::machine::TransferKind;
use tailjump_core::mem::Permissions;
use tailjump_trace::{
    Argument, Block, Code, Detail, End, Instruction, Leave, Limits, Map, Record, Registers, Sha256,
    Span, Start, SystemCall,
};

/// @brief The first record of the tests.
///
/// @return The record.
pub fn start() -> Start {
    Start {
        detail: Detail::Instructions,
        format: "elf64".into(),
        os: "linux".into(),
        arch: "x86-64".into(),
        sha256: Sha256::of(b"abc"),
        size: 3,
        program: "/home/user/program".into(),
        entry: 0x40_1000,
        seed: None,
        limits: Limits {
            instructions: 500,
            memory: 4096,
            output: 100,
            trace: 1 << 20,
        },
    }
}

/// @brief The last record of the tests.
///
/// @return The record.
pub fn end() -> End {
    End {
        outcome: "exited".into(),
        code: Some(3),
        limit: None,
        instructions: Some(2),
    }
}

/// @brief A record of each type, with every field that can be missing there in
/// one of them and not there in another.
///
/// @return The records, in an order that a trace can have.
pub fn every_record() -> Vec<Record> {
    let mut cpu = Cpu::new();
    let before = Registers::of(&cpu);
    cpu.set_gpr(Gpr::Rax, 0x3c);
    cpu.set_gpr(Gpr::R15, u64::MAX);
    cpu.set_xmm(Xmm::new(1).expect("it exists"), 1);
    cpu.set_xmm(Xmm::new(15).expect("it exists"), u128::MAX - 0xff);
    let code = |bytes| Code::new(bytes).expect("short");
    vec![
        Record::Start(start()),
        Record::Map(Map {
            start: 0x40_0000,
            end: 0x40_2000,
            permissions: Permissions::READ | Permissions::EXECUTE,
            source: "program".into(),
            offset: Some(0),
        }),
        Record::Map(Map {
            start: 0x7000_0000,
            end: 0x7000_1000,
            permissions: Permissions::NONE,
            source: "anonymous".into(),
            offset: None,
        }),
        Record::Protect {
            start: 0x7000_0000,
            end: 0x7000_1000,
            permissions: Permissions::READ | Permissions::WRITE | Permissions::EXECUTE,
        },
        Record::Instruction(Instruction {
            address: 0x40_1000,
            code: code(&[0xb8, 0x3c, 0, 0, 0]),
            times: 1,
            registers: Registers::of(&cpu).changed_since(&before),
            write: None,
        }),
        Record::Instruction(Instruction {
            address: 0x40_1005,
            code: code(&[0xf3, 0xa4]),
            times: 4096,
            registers: Registers::default(),
            write: Some(Span {
                address: 0x7000_0000,
                length: 4096,
            }),
        }),
        Record::Block(Block {
            address: 0x40_1000,
            size: 12,
            exit: Leave::Transfer(TransferKind::Jump),
            to: Some(0x7000_0000),
        }),
        Record::Block(Block {
            address: 0x7000_0000,
            size: 2,
            exit: Leave::SystemCall,
            to: None,
        }),
        Record::SystemCall(SystemCall {
            address: 0x7000_0000,
            number: 2,
            name: Some("open".into()),
            arguments: vec![
                Argument {
                    name: "path".into(),
                    value: 0x40_1100,
                    text: Some("/etc/\"\\x1b\u{e9}\u{1f600}\n".into()),
                },
                Argument {
                    name: "flags".into(),
                    value: 0,
                    text: None,
                },
            ],
            result: Some(2_u64.wrapping_neg()),
            error: Some("ENOENT".into()),
        }),
        Record::SystemCall(SystemCall {
            address: 0x7000_0000,
            number: 9999,
            name: None,
            arguments: vec![],
            result: None,
            error: None,
        }),
        Record::Unmap {
            start: 0x7000_0000,
            end: 0x7000_1000,
        },
        Record::Exception {
            address: 0,
            name: "page_fault".into(),
            message: "nothing is mapped at 0x0".into(),
        },
        Record::End(end()),
    ]
}
