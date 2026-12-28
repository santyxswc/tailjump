/*
 * @file prepare.rs
 * @brief Chooses the state before an instruction, so that its operands are interesting.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Chooses the state before an instruction, so that its operands are
//! interesting.
//!
//! With 64 random bits in each register, almost every access to memory would
//! fail. Here the place that an operand must point to is chosen first, and then
//! a register or the displacement of the instruction is changed to get there.

use iced_x86::{Decoder, DecoderOptions, Instruction, Mnemonic, OpKind, Register};

use crate::random::Random;
use crate::subject::{address, decode, is_memory};
use crate::{Case, CpuState, FLAGS_ALWAYS_SET, Flag, Patch, STATUS_FLAGS, layout};

/// @brief Number of RAX.
const RAX: usize = 0;
/// @brief Number of RCX.
const RCX: usize = 1;
/// @brief Number of RDX.
const RDX: usize = 2;
/// @brief Number of RSP.
const RSP: usize = 4;
/// @brief Number of RBP.
const RBP: usize = 5;
/// @brief Number of RDI.
const RDI: usize = 7;

/// @brief Builds the case of an instruction.
///
/// @param code Its bytes. The displacement can be changed.
///
/// @param random Source of the choices.
///
/// @return The case.
pub fn case(code: &[u8], random: &mut Random) -> Case {
    let mut case = Case {
        cpu: CpuState {
            gpr: std::array::from_fn(|_| random.value()),
            rip: place(code.len() as u64, random),
            rflags: FLAGS_ALWAYS_SET | random.next() & STATUS_FLAGS,
            fs_base: segment_base(random),
            gs_base: segment_base(random),
            xmm: std::array::from_fn(|_| random.vector()),
            mxcsr: random.mxcsr(),
        },
        code: code.to_vec(),
        fill: if random.chance(10) { 0 } else { random.next() },
        patches: Vec::new(),
    };
    if random.chance(30) {
        case.cpu.rflags |= Flag::Df.bit();
    }
    let Some((instruction, operation)) = decode(code, case.cpu.rip) else {
        return case;
    };
    implicit(&mut case, &instruction, operation, random);
    let size = instruction.memory_size().size().max(1) as u64;
    for operand in 0..instruction.op_count() {
        if is_memory(instruction.op_kind(operand)) {
            let target = target(size, random);
            point(&mut case, &instruction, operand, target);
        }
    }
    // The displacement may have changed.
    let Some((instruction, _)) = decode(&case.code, case.cpu.rip) else {
        return case;
    };
    contents(&mut case, &instruction, operation, random);
    case
}

/// @brief Chooses the address of the instruction.
///
/// @param length Its size.
///
/// @param random Source of the choice.
///
/// @return An address in the code page. Some instructions end where the page
/// ends, and a few continue in the next one, which is not mapped.
fn place(length: u64, random: &mut Random) -> u64 {
    let last = layout::PAGE - length;
    layout::CODE
        + match random.below(50) {
            0..5 => last,
            5 if length > 1 => last + 1 + random.below(length - 1),
            _ => random.below(last),
        }
}

/// @brief Chooses the base of FS or GS.
///
/// @param random Source of the choice.
///
/// @return An address that the kernel lets a program set.
pub fn segment_base(random: &mut Random) -> u64 {
    match random.below(4) {
        0 => 0,
        1 => random.below(0x1000),
        2 => layout::DATA + random.below(0x2000),
        _ => random.below((1 << 47) - layout::PAGE),
    }
}

/// @brief Chooses where an access goes.
///
/// @param size How many bytes it has.
///
/// @param random Source of the choice.
///
/// @return The address. Most are mapped, and most of those for 16 bytes are a
/// multiple of 16, because few instructions take another one.
pub fn target(size: u64, random: &mut Random) -> u64 {
    let address = place_of(size, random);
    if size == 16 && random.chance(80) {
        address & !15
    } else {
        address
    }
}

/// @brief Chooses where an access goes, aligned or not.
///
/// @param size How many bytes it has.
///
/// @param random Source of the choice.
///
/// @return The address.
fn place_of(size: u64, random: &mut Random) -> u64 {
    let page = layout::PAGE;
    // Some of the bytes on each side of an address.
    let across = |end: u64, random: &mut Random| end - random.below(size + 1);
    match random.below(100) {
        0..38 => layout::DATA + random.below(2 * page - size),
        38..43 => across(layout::DATA + page, random),
        43..51 => across(layout::CONSTANTS, random),
        51..60 => layout::CONSTANTS + random.below(page - size),
        60..66 => across(layout::CONSTANTS + page, random),
        66..76 => layout::STACK + random.below(page - size),
        76..80 => across(layout::STACK, random),
        80..88 => layout::HIGH + random.below(page - size),
        88..92 => across(layout::HIGH + page, random),
        92..94 => layout::CODE + random.below(page - size),
        94..96 => random.below(1 << 47),
        96..97 => (random.next() >> 17).wrapping_neg(),
        // Not canonical, whether addresses have 48 or 57 bits.
        97..99 => (1 << 63) | random.next() >> 2,
        _ => across(1 << 63, random),
    }
}

/// @brief Chooses where a jump goes.
///
/// @param random Source of the choice.
///
/// @return An address, which can be one that is not canonical.
fn destination(random: &mut Random) -> u64 {
    match random.below(20) {
        0..9 => layout::CODE + random.below(layout::PAGE),
        9..13 => layout::DATA + random.below(layout::PAGE),
        13..17 => random.next() >> 18,
        17..19 => (random.next() >> 18).wrapping_neg(),
        _ => (1 << 63) | random.next() >> 2,
    }
}

/// @brief Sets the registers that an operation uses without naming them.
///
/// @param case The case.
///
/// @param instruction Its instruction.
///
/// @param operation The operation.
///
/// @param random Source of the choices.
fn implicit(case: &mut Case, instruction: &Instruction, operation: &str, random: &mut Random) {
    let gpr = &mut case.cpu.gpr;
    match operation {
        "push" | "call" | "pop" | "ret" => {
            gpr[RSP] = if random.chance(75) {
                layout::STACK + 8 + random.below(layout::PAGE - 16)
            } else {
                target(8, random)
            };
        }
        "leave" => {
            gpr[RBP] = if random.chance(60) {
                layout::STACK + random.below(layout::PAGE - 8)
            } else {
                target(8, random)
            };
        }
        "rol" | "ror" | "sar" | "shl" | "shr" | "shld" | "shrd" if random.chance(80) => {
            gpr[RCX] = gpr[RCX] & !0xff | u64::from(random.count());
        }
        "cmps" | "lods" | "loop" | "movs" | "scas" | "stos" => {
            gpr[RCX] = match random.below(8) {
                0 | 1 => 0,
                2 | 3 => 1,
                4 => 2,
                // Zero only for an instruction that counts with ECX.
                5 => 1 << 32,
                _ => random.value(),
            };
        }
        "div" => {
            // The quotient does not fit unless the upper half is small.
            let shift = random.pick(&[0, 1, 8, 32, 60, 64]);
            gpr[RDX] = gpr[RDX].checked_shr(shift).unwrap_or_default();
            if random.chance(60) {
                gpr[RAX] &= !0xff00;
            }
        }
        "idiv" if random.chance(80) => {
            // The same for a number with sign: the upper half extends the lower
            // one, or is a little different.
            let bits = 8 * instruction.memory_size().size().max(1);
            let bits = match instruction.op0_kind() {
                OpKind::Register => 8 * instruction.op0_register().size(),
                _ => bits,
            };
            if bits == 8 {
                gpr[RAX] = i64::from(gpr[RAX].to_le_bytes()[0].cast_signed()).cast_unsigned();
            } else {
                let sign = gpr[RAX] >> (bits - 1) & 1;
                gpr[RDX] = sign.wrapping_neg();
            }
            if random.chance(30) {
                gpr[RDX] ^= random.below(4);
            }
        }
        "bt" | "btr" | "bts" if instruction.op1_kind() == OpKind::Register => {
            let register = instruction.op1_register().full_register().number();
            gpr[register] = match random.below(4) {
                0 | 1 => random.below(64),
                2 => random.below(0x2000).wrapping_sub(0x1000),
                _ => random.value(),
            };
        }
        "jmp" if instruction.op0_kind() == OpKind::Register => {
            let register = instruction.op0_register().full_register().number();
            gpr[register] = destination(random);
        }
        _ => {}
    }
    if operation == "call" && instruction.op0_kind() == OpKind::Register {
        let register = instruction.op0_register().full_register().number();
        if register != RSP {
            gpr[register] = destination(random);
        }
    }
}

/// @brief Makes a memory operand point to an address, if it can be done.
///
/// @param case The case. A register or the displacement in the bytes changes.
///
/// @param instruction Its instruction.
///
/// @param operand Index of the operand.
///
/// @param target The address.
pub fn point(case: &mut Case, instruction: &Instruction, operand: u32, target: u64) {
    let Some(current) = address(instruction, operand, &case.cpu) else {
        return;
    };
    let distance = target.wrapping_sub(current);
    let (register, scale) = match instruction.op_kind(operand) {
        OpKind::MemorySegRSI => (Register::RSI, 1),
        OpKind::MemorySegESI => (Register::ESI, 1),
        OpKind::MemoryESRDI => (Register::RDI, 1),
        OpKind::MemoryESEDI => (Register::EDI, 1),
        _ => match (instruction.memory_base(), instruction.memory_index()) {
            (Register::None | Register::RIP | Register::EIP, Register::None) => {
                displace(case, distance);
                return;
            }
            (Register::None, index) => (index, u64::from(instruction.memory_index_scale())),
            // Changing the register moves the address by more than its value.
            (base, index) if base == index => {
                (base, u64::from(instruction.memory_index_scale()) + 1)
            }
            (base, _) => (base, 1),
        },
    };
    let value = &mut case.cpu.gpr[register.full_register().number()];
    let moved = value.wrapping_add(
        distance
            .cast_signed()
            .div_euclid(scale.cast_signed())
            .cast_unsigned(),
    );
    *value = if register.size() == 4 {
        // The upper half is ignored, and keeps its random value to show it.
        *value & !0xffff_ffff | moved & 0xffff_ffff
    } else {
        moved
    };
}

/// @brief Adds to the displacement of the instruction.
///
/// @param case The case. Its bytes change, unless the result does not fit.
///
/// @param distance What is added.
fn displace(case: &mut Case, distance: u64) {
    let mut decoder = Decoder::with_ip(64, &case.code, case.cpu.rip, DecoderOptions::NONE);
    let instruction = decoder.decode();
    let offsets = decoder.get_constant_offsets(&instruction);
    let (start, size) = (offsets.displacement_offset(), offsets.displacement_size());
    let Some(bytes) = case.code.get_mut(start..start + size) else {
        return;
    };
    if let Ok(field) = <&mut [u8; 4]>::try_from(&mut *bytes) {
        let old = i64::from(i32::from_le_bytes(*field));
        if let Ok(new) = i32::try_from(old.wrapping_add(distance.cast_signed())) {
            *field = new.to_le_bytes();
        }
    } else if let Ok(field) = <&mut [u8; 8]>::try_from(bytes) {
        *field = u64::from_le_bytes(*field)
            .wrapping_add(distance)
            .to_le_bytes();
    }
}

/// @brief Places values in the memory that the instruction reads.
///
/// @param case The case.
///
/// @param instruction Its instruction.
///
/// @param operation The operation.
///
/// @param random Source of the choices.
fn contents(case: &mut Case, instruction: &Instruction, operation: &str, random: &mut Random) {
    let jumps = matches!(operation, "call" | "jmp");
    for operand in 0..instruction.op_count() {
        if let Some(address) = address(instruction, operand, &case.cpu)
            && random.chance(60)
        {
            let size = instruction.memory_size().size().min(16);
            let value = if jumps {
                destination(random).into()
            } else if size == 16 {
                random.vector()
            } else {
                random.value().into()
            };
            patch(case, address, &value.to_le_bytes()[..size]);
        }
    }
    if instruction.op_count() > 1 && instruction.op0_register().is_xmm() && random.chance(40) {
        // A source that looks like the destination.
        let value = random.similar(case.cpu.xmm[instruction.op0_register().number()]);
        let from = instruction.op1_register();
        if from.is_xmm() {
            case.cpu.xmm[from.number()] = value;
        } else if let Some(address) = address(instruction, 1, &case.cpu) {
            let size = instruction.memory_size().size().min(16);
            patch(case, address, &value.to_le_bytes()[..size]);
        }
    }
    if matches!(operation, "cvtsi2ss" | "divss" | "movss" | "ucomiss") {
        scalars(case, instruction, operation, random);
    }
    match operation {
        "cmpxchg" if random.chance(50) => {
            // A destination that is equal to the accumulator.
            let value = case.cpu.gpr[RAX].to_le_bytes();
            if let Some(address) = address(instruction, 0, &case.cpu) {
                let size = instruction.memory_size().size().min(8);
                patch(case, address, &value[..size]);
            } else {
                let register = instruction.op0_register().full_register().number();
                if register != RAX {
                    case.cpu.gpr[register] = case.cpu.gpr[RAX];
                }
            }
        }
        "cmps" if random.chance(40) => {
            // Two elements that are equal.
            let value = random.value().to_le_bytes();
            let size = instruction.memory_size().size().min(8);
            for operand in 0..instruction.op_count() {
                if let Some(address) = address(instruction, operand, &case.cpu) {
                    patch(case, address, &value[..size]);
                }
            }
        }
        "ret" => {
            let value = destination(random).to_le_bytes();
            patch(case, case.cpu.gpr[RSP], &value);
        }
        "scas" if random.chance(40) => {
            // An element that is equal to the accumulator.
            let value = case.cpu.gpr[RAX].to_le_bytes();
            let size = instruction.memory_size().size().min(8);
            let address = if instruction.op1_kind() == OpKind::MemoryESEDI {
                case.cpu.gpr[RDI] & 0xffff_ffff
            } else {
                case.cpu.gpr[RDI]
            };
            patch(case, address, &value[..size]);
        }
        _ => {}
    }
}

/// @brief Gives floating-point numbers to an instruction that works with them.
///
/// @param case The case. The upper elements of its registers stay as they are.
///
/// @param instruction Its instruction.
///
/// @param operation The operation.
///
/// @param random Source of the choices.
fn scalars(case: &mut Case, instruction: &Instruction, operation: &str, random: &mut Random) {
    case.cpu.mxcsr = random.float_mxcsr();
    let mnemonic = instruction.mnemonic();
    let single = matches!(
        mnemonic,
        Mnemonic::Divss | Mnemonic::Movss | Mnemonic::Ucomiss
    );
    let bits = if single { 32 } else { 64 };
    let mask = u64::MAX >> (64 - bits);
    let first = random.float(bits);
    let second = match random.below(8) {
        // The same number, or one next to it, or with the other sign.
        0 => first,
        1 => first ^ 1,
        2 => first ^ 1 << (bits - 1),
        _ => random.float(bits),
    };
    for (operand, value) in [(0, first), (1, second)] {
        let register = instruction.op_register(operand);
        if instruction.op_kind(operand) != OpKind::Register {
            let value = if operation == "cvtsi2ss" {
                random.long_integer()
            } else {
                value
            };
            if let Some(address) = address(instruction, operand, &case.cpu) {
                let size = instruction.memory_size().size().min(8);
                patch(case, address, &value.to_le_bytes()[..size]);
            }
        } else if register.is_xmm() {
            let place = &mut case.cpu.xmm[register.number()];
            *place = *place & !u128::from(mask) | u128::from(value & mask);
        } else {
            // The integer of a conversion.
            case.cpu.gpr[register.full_register().number()] = random.long_integer();
        }
    }
}

/// @brief Places bytes in the memory of a case.
///
/// @param case The case.
///
/// @param address Address of the first one. Bytes in the code page are left out,
/// so that the instruction does not change.
///
/// @param bytes The bytes.
fn patch(case: &mut Case, address: u64, bytes: &[u8]) {
    let distance = address.wrapping_sub(layout::CODE - 16);
    if !bytes.is_empty() && distance >= layout::PAGE + 32 {
        case.patches.push(Patch {
            address,
            bytes: bytes.to_vec(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Generator, Memory};

    #[test]
    fn most_accesses_reach_the_memory() {
        let generator = Generator::new(3);
        let (mut mapped, mut outside, mut across, mut total) = (0, 0, 0, 0);
        for index in 0..3000 {
            let case = generator.case("add", index).unwrap();
            // One that is too long is not prepared.
            let Some((instruction, _)) = decode(&case.code, case.cpu.rip) else {
                continue;
            };
            let operand = (0..2).find(|index| is_memory(instruction.op_kind(*index)));
            let Some(operand) = operand else { continue };
            let start = address(&instruction, operand, &case.cpu).unwrap();
            let end = start.wrapping_add(instruction.memory_size().size() as u64 - 1);
            total += 1;
            match (Memory::position(start), Memory::position(end)) {
                (Some(_), Some(_)) if start / layout::PAGE != end / layout::PAGE => across += 1,
                (Some(_), Some(_)) => mapped += 1,
                _ => outside += 1,
            }
        }
        assert!(mapped > total / 2, "{mapped} of {total}");
        assert!(outside > total / 20, "{outside} of {total}");
        assert!(across > total / 50, "{across} of {total}");
    }

    #[test]
    fn an_operand_relative_to_rip_reaches_its_target() {
        // add eax, [rip+0]
        let mut case: Case = "code 03 05 00 00 00 00\nrip 0x10000100".parse().unwrap();
        let (instruction, _) = decode(&case.code, case.cpu.rip).unwrap();
        point(&mut case, &instruction, 1, layout::STACK);
        let (instruction, _) = decode(&case.code, case.cpu.rip).unwrap();
        assert_eq!(address(&instruction, 1, &case.cpu), Some(layout::STACK));
        // Too far for 32 bits: nothing changes.
        let before = case.clone();
        point(&mut case, &instruction, 1, layout::HIGH);
        assert_eq!(case, before);
    }

    #[test]
    fn the_index_and_the_scale_are_taken_into_account() {
        // add eax, [rbx+rbx]; add eax, [rcx*8]; add eax, [ebx]
        for (code, target) in [
            ("code 03 04 1b\nrbx 0x77", 0x2000_0010),
            ("code 03 04 cd 00 00 00 00\nrcx 0x99", 0x2000_0010),
            ("code 67 03 03\nrbx 0xaaaaaaaabbbbbbbb", 0x2000_0010),
            ("code 64 03 03\nfs_base 0x123456", layout::HIGH),
        ] {
            let mut case: Case = code.parse().unwrap();
            let (instruction, _) = decode(&case.code, case.cpu.rip).unwrap();
            point(&mut case, &instruction, 1, target);
            assert_eq!(address(&instruction, 1, &case.cpu), Some(target), "{code}");
        }
    }
}
