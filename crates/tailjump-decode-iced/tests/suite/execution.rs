/*
 * @file execution.rs
 * @brief Encoded instructions, decoded and executed.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Encoded instructions, decoded and executed.

use tailjump_core::cpu::{Cpu, Flags};
use tailjump_core::exec::{Exception, Protection, Step, StepError, step};
use tailjump_core::inst::Gpr;
use tailjump_core::mem::{
    AddressSpace, Backing, Bounds, Limits, Overlap, PageRange, Paging, Permissions,
};
use tailjump_decode_iced::IcedDecoder;

use crate::cases;
use crate::random::Random;
use crate::state::State;
use crate::stepping;

/// @brief Address of the programs.
const CODE: u64 = 0x40_0000;

/// @brief End of the stack.
const STACK: u64 = 0x80_0000;

/// @brief Loads a program.
///
/// @param code Its bytes.
///
/// @return The processor at its first instruction, and the memory.
fn load(code: &[u8]) -> (Cpu, AddressSpace) {
    let usable = PageRange::new(0x1_0000, 0x7fff_fffe_f000).expect("a valid range");
    let limits = Limits {
        pages: 16,
        mapping_size: 1 << 20,
        mappings: 4,
        object_size: 0,
        objects: 0,
    };
    let bounds = Bounds::new(Paging::FourLevel, usable).expect("a valid range");
    let mut space = AddressSpace::new(bounds, limits);
    let all = Permissions::READ | Permissions::WRITE | Permissions::EXECUTE;
    for start in [CODE, STACK - 0x1000] {
        let range = PageRange::new(start, 0x1000).expect("a valid range");
        space
            .map(range, all, Backing::Anonymous, Overlap::Refuse)
            .expect("it is free");
    }
    space.write(CODE, code).expect("it fits in a page");
    let mut cpu = Cpu::new();
    cpu.set_rip(CODE);
    cpu.set_gpr(Gpr::Rsp, STACK);
    (cpu, space)
}

/// @brief Executes a program until something other than an instruction happens.
///
/// @param code Its bytes.
///
/// @return The processor, the memory, the number of steps and the reason.
fn run(code: &[u8]) -> (Cpu, AddressSpace, usize, Result<Step, StepError>) {
    let (mut cpu, mut space) = load(code);
    for steps in 1..10_000 {
        match step(&mut cpu, &mut space, &IcedDecoder) {
            Ok(Step::Finished | Step::Repeating) => {}
            other => return (cpu, space, steps, other),
        }
    }
    panic!("it does not end");
}

#[test]
fn a_loop_computes_a_factorial() {
    let (cpu, _, steps, end) = run(&[
        0xb9, 10, 0, 0, 0, // mov ecx, 10
        0xb8, 1, 0, 0, 0, // mov eax, 1
        0x48, 0xf7, 0xe1, // mul rcx
        0xff, 0xc9, // dec ecx
        0x75, 0xf9, // jne to mul
        0x0f, 0x05, // syscall
    ]);
    assert_eq!(end, Ok(Step::Syscall));
    assert_eq!(cpu.gpr(Gpr::Rax), 3_628_800);
    assert_eq!(steps, 2 + 3 * 10 + 1);
    assert_eq!(cpu.gpr(Gpr::Rcx), CODE + 19);
}

#[test]
fn a_function_is_called_and_returns() {
    let (cpu, _, _, end) = run(&[
        0x6a, 0x64, // push 100
        0x5f, // pop rdi
        0xe8, 1, 0, 0, 0,    // call to lea
        0xf4, // hlt
        0x55, // push rbp
        0x48, 0x89, 0xe5, // mov rbp, rsp
        0x48, 0x8d, 0x44, 0x7f, 0x05, // lea rax, [rdi+rdi*2+5]
        0xc9, // leave
        0xc3, // ret
    ]);
    let privileged = Exception::GeneralProtection(Protection::Privileged);
    // The call goes over `hlt`, and `ret` comes back to it.
    assert_eq!(end, Err(StepError::Exception(privileged)));
    assert_eq!(cpu.rip(), CODE + 8);
    assert_eq!(cpu.gpr(Gpr::Rax), 305);
    assert_eq!(cpu.gpr(Gpr::Rsp), STACK);
}

#[test]
fn a_program_can_write_the_instruction_that_comes_next() {
    let (cpu, space, _, end) = run(&[
        // mov byte ptr [rip+1], 0x42: the operand of the next instruction.
        0xc6, 0x05, 1, 0, 0, 0, 0x42, //
        0xb0, 0x00, // mov al, 0
        0x48, 0x8d, 0x3d, 8, 0, 0, 0, // lea rdi, [rip+8]
        0x6a, 5,    // push 5
        0x59, // pop rcx
        0xf3, 0xaa, // rep stosb
        0x0f, 0x77, // emms
        0xcc,
    ]);
    let unsupported = StepError::Unsupported {
        length: 2,
        mnemonic: "emms".to_owned(),
    };
    assert_eq!(end, Err(unsupported));
    assert_eq!(cpu.gpr(Gpr::Rax), 0x42);
    let mut written = [0; 7];
    space.read(CODE + 23, &mut written).expect("it is mapped");
    assert_eq!(written, [0xcc, 0x42, 0x42, 0x42, 0x42, 0x42, 0]);
}

#[test]
fn every_encoding_that_is_listed_can_be_executed() {
    let mut random = Random::new(0x6361_7365_7300_0001);
    let mut finished = 0;
    let cases = cases::supported();
    for (bytes, inst) in &cases {
        for _ in 0..20 {
            let mut state = State::new(&mut || random.bytes::<1>()[0], bytes);
            let result = stepping::check(&IcedDecoder, &mut state);
            finished += usize::from(result.is_ok());
            assert!(
                !matches!(result, Err(StepError::Unsupported { .. })),
                "{inst:?}"
            );
        }
    }
    assert!(finished > 5 * cases.len(), "only {finished} were executed");
}

#[test]
fn random_bytes_do_not_break_anything() {
    let mut random = Random::new(0x7374_6570_0000_0001);
    // Finished, repeating, system call, exception, unsupported and limit.
    let mut counts = [0; 6];
    for index in 0..60_000 {
        let mut code: [u8; 24] = random.bytes();
        let mut length = 1 + random.below(code.len());
        // Chance alone gives about one system call in all of them.
        if index % 1_000 == 0 {
            code[..2].copy_from_slice(&[0x0f, 0x05]);
            length = length.max(2);
        }
        let mut state = State::new(&mut || random.bytes::<1>()[0], &code[..length]);
        for _ in 0..4 {
            let result = stepping::check(&IcedDecoder, &mut state);
            counts[match result {
                Ok(Step::Finished) => 0,
                Ok(Step::Repeating) => 1,
                Ok(Step::Syscall) => 2,
                Err(StepError::Exception(_)) => 3,
                Err(StepError::Unsupported { .. }) => 4,
                Err(StepError::Limit(_)) => 5,
            }] += 1;
            if result.is_err() {
                break;
            }
        }
    }
    println!("{counts:?}");
    assert!(counts[0] > 20_000 && counts[3] > 10_000, "{counts:?}");
    assert!(counts.iter().all(|count| *count > 0), "{counts:?}");
}

#[test]
fn a_decoded_double_shift_and_bit_test_do_what_they_say() {
    let (cpu, _, _, end) = run(&[
        0x48, 0xc7, 0xc0, 0xff, 0xff, 0xff, 0xff, // mov rax, -1
        0x31, 0xd2, // xor edx, edx
        0x48, 0x0f, 0xa4, 0xc2, 0x0c, // shld rdx, rax, 12
        0x0f, 0xbc, 0xda, // bsf ebx, edx
        0x0f, 0xba, 0xe2, 0x0b, // bt edx, 11
        0x0f, 0x05, // syscall
    ]);
    assert_eq!(end, Ok(Step::Syscall));
    assert_eq!((cpu.gpr(Gpr::Rdx), cpu.gpr(Gpr::Rbx)), (0xfff, 0));
    assert!(cpu.flags().contains(Flags::CF));
}
