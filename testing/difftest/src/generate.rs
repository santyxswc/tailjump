/*
 * @file generate.rs
 * @brief Generates the instructions of the cases, from the opcode table and from raw bytes.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Generates the instructions of the cases, from the opcode table and
//! from raw bytes.
//!
//! There are two generators. The first one gives random operands to an
//! encoding of the operation and lets the encoder of iced-x86 write it, so that
//! every form is covered. The second one writes the bytes: random prefixes, also
//! repeated, contradictory or without effect, the opcode, and random bytes for
//! the rest. That gives the encodings that are legal and that no encoder
//! produces. Both only choose the bytes; the state comes from `prepare`.

use iced_x86::{Code, Encoder, Instruction, MandatoryPrefix, OpCodeOperandKind as Kind};
use iced_x86::{OpCodeTableKind, OpKind, Register};

use crate::operation::forms;
use crate::random::Random;
use crate::subject::{LONGEST, decode};
use crate::{Case, layout, prepare};

/// @brief One case of this many is written as raw bytes.
const RAW: u32 = 3;

/// @brief Produces the cases of a campaign.
#[derive(Debug, Clone, Copy)]
pub struct Generator {
    /// @brief The seed.
    pub(crate) seed: u64,
}

impl Generator {
    /// @brief Creates the generator of a campaign.
    ///
    /// @param seed The seed. The same one gives the same cases.
    ///
    /// @return The generator.
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self { seed }
    }

    /// @brief Produces one case.
    ///
    /// @param operation Name of the operation, one of [`crate::operations`].
    ///
    /// @param index Number of the case. The encodings take turns, so as many
    /// cases as an operation has encodings cover them all.
    ///
    /// @return The case, or `None` if the operation is unknown.
    #[must_use]
    pub fn case(&self, operation: &str, index: u32) -> Option<Case> {
        let forms = forms(operation);
        let raw = index % RAW == RAW - 1;
        // Each generator goes through the forms at its own pace.
        let turn = if raw {
            index / RAW
        } else {
            index - index / RAW
        };
        let code = *forms.get(turn as usize % forms.len().max(1))?;
        let mut random = Random::for_case(self.seed, operation, index);
        loop {
            let bytes = if raw {
                Some(assemble(code, &mut random))
            } else {
                encode(code, &mut random)
            };
            let Some(mut bytes) = bytes else { continue };
            // The bytes can turn out to be another instruction, or none.
            let Some((instruction, found)) = decode(&bytes, layout::CODE) else {
                continue;
            };
            if found == operation {
                bytes.truncate(instruction.len());
                if raw && random.chance(1) {
                    // Too long for a processor. The prefix does nothing else.
                    let length = LONGEST + random.pick(&[1, 2, 3]);
                    bytes.splice(0..0, std::iter::repeat_n(0x2e, length - bytes.len()));
                }
                return Some(prepare::case(&bytes, &mut random));
            }
        }
    }
}

/// @brief Writes an instruction as raw bytes.
///
/// @param code The encoding. Prefixes can turn it into another one.
///
/// @param random Source of the choices.
///
/// @return Bytes that may start with a valid instruction, followed by more.
fn assemble(code: Code, random: &mut Random) -> Vec<u8> {
    const LEGACY: [u8; 10] = [0x66, 0x67, 0xf2, 0xf3, 0x2e, 0x36, 0x3e, 0x26, 0x64, 0x65];
    let info = code.op_code();
    let mut bytes = Vec::with_capacity(2 * LONGEST);
    for _ in 0..random.pick(&[0, 0, 1, 1, 2, 3, 4]) {
        // The processor ignores a REX prefix that another prefix follows.
        if random.chance(10) {
            bytes.push(rex(random));
        }
        bytes.push(random.pick(&LEGACY));
    }
    if info.can_use_lock_prefix() && random.chance(25) {
        bytes.push(0xf0);
    }
    if info.operand_size() == 16 && random.chance(80) {
        bytes.push(0x66);
    }
    match info.mandatory_prefix() {
        MandatoryPrefix::P66 => bytes.push(0x66),
        MandatoryPrefix::PF3 => bytes.push(0xf3),
        MandatoryPrefix::PF2 => bytes.push(0xf2),
        _ => {}
    }
    for _ in 0..random.pick(&[0, 1, 1, 1, 2]) {
        bytes.push(rex(random));
    }
    match info.table() {
        OpCodeTableKind::T0F => bytes.push(0x0f),
        OpCodeTableKind::T0F38 => bytes.extend([0x0f, 0x38]),
        OpCodeTableKind::T0F3A => bytes.extend([0x0f, 0x3a]),
        _ => {}
    }
    let opcode = info.op_code().to_be_bytes();
    bytes.extend(&opcode[opcode.len() - info.op_code_len() as usize..]);
    let modrm = random.next().to_le_bytes()[0];
    bytes.push(match u8::try_from(info.group_index()) {
        Ok(group) => modrm & 0b1100_0111 | group << 3,
        Err(_) => modrm,
    });
    for _ in 0..2 {
        bytes.extend(random.next().to_le_bytes());
    }
    bytes
}

/// @brief A REX prefix.
///
/// @param random Source of the choices.
///
/// @return One of the sixteen.
fn rex(random: &mut Random) -> u8 {
    0x40 | random.next().to_le_bytes()[0] & 0x0f
}

/// @brief Lets the encoder write an instruction with random operands.
///
/// @param code The encoding.
///
/// @param random Source of the choices.
///
/// @return The bytes, or `None` if the operands cannot be encoded together, as
/// AH and a register that needs a REX prefix.
fn encode(code: Code, random: &mut Random) -> Option<Vec<u8>> {
    let info = code.op_code();
    let mut instruction = Instruction::default();
    instruction.set_code(code);
    let short = random.chance(15);
    for (index, kind) in (0..).zip(info.op_kinds()) {
        operand(&mut instruction, index, *kind, short, random);
    }
    let in_memory = info.op_count() > 0 && instruction.op0_kind() == OpKind::Memory;
    if info.can_use_lock_prefix() && in_memory {
        instruction.set_has_lock_prefix(random.chance(25));
    }
    if info.can_use_rep_prefix() {
        match random.below(3) {
            0 => {}
            1 => instruction.set_has_rep_prefix(true),
            _ => instruction.set_has_repne_prefix(true),
        }
    }
    let mut encoder = Encoder::new(64);
    encoder.encode(&instruction, layout::CODE).ok()?;
    Some(encoder.take_buffer())
}

/// @brief Chooses one operand.
///
/// @param instruction Receives it.
///
/// @param index Index of the operand.
///
/// @param kind What the encoding accepts there.
///
/// @param short Whether addresses have 32 bits.
///
/// @param random Source of the choices.
fn operand(
    instruction: &mut Instruction,
    index: u32,
    kind: Kind,
    short: bool,
    random: &mut Random,
) {
    use Kind as K;
    let mut set = |register| {
        instruction.set_op_kind(index, OpKind::Register);
        instruction.set_op_register(index, register);
    };
    match kind {
        K::al => set(Register::AL),
        K::cl => set(Register::CL),
        K::ax => set(Register::AX),
        K::eax => set(Register::EAX),
        K::rax => set(Register::RAX),
        K::r8_or_mem | K::r16_or_mem | K::r32_or_mem | K::r64_or_mem | K::xmm_or_mem
            if random.chance(60) =>
        {
            memory(instruction, index, short, random);
        }
        K::mem => memory(instruction, index, short, random),
        K::r8_or_mem | K::r8_reg | K::r8_opcode => {
            // These are twenty: AH, CH, DH and BH are among them.
            set(Register::AL + random.pick(&BYTE_REGISTERS));
        }
        K::r16_or_mem | K::r16_reg | K::r16_rm | K::r16_opcode => {
            set(general(Register::AX, random));
        }
        K::r32_or_mem | K::r32_reg | K::r32_rm | K::r32_opcode => {
            set(general(Register::EAX, random));
        }
        K::r64_or_mem | K::r64_reg | K::r64_rm | K::r64_opcode => {
            set(general(Register::RAX, random));
        }
        K::xmm_or_mem | K::xmm_reg | K::xmm_rm => set(general(Register::XMM0, random)),
        K::mem_offs => {
            instruction.set_op_kind(index, OpKind::Memory);
            segment(instruction, random);
            instruction.set_memory_displ_size(if short { 4 } else { 8 });
            instruction.set_memory_displacement64(layout::DATA);
        }
        K::es_rDI => instruction.set_op_kind(
            index,
            if short {
                OpKind::MemoryESEDI
            } else {
                OpKind::MemoryESRDI
            },
        ),
        K::seg_rSI => {
            segment(instruction, random);
            instruction.set_op_kind(
                index,
                if short {
                    OpKind::MemorySegESI
                } else {
                    OpKind::MemorySegRSI
                },
            );
        }
        K::br64_1 | K::br64_4 => {
            let reach = if kind == K::br64_1 { 100 } else { 1 << 31 };
            let backwards = if kind == K::br64_1 { 100 } else { layout::CODE };
            let distance = if random.chance(50) {
                random.below(reach)
            } else {
                random.below(backwards).wrapping_neg()
            };
            instruction.set_op_kind(index, OpKind::NearBranch64);
            instruction.set_near_branch64(layout::CODE.wrapping_add(distance));
        }
        _ => immediate(instruction, index, kind, random),
    }
}

/// @brief The byte registers as distances from AL, with those that need no REX
/// prefix twice.
const BYTE_REGISTERS: [u32; 28] = [
    0, 1, 2, 3, 4, 5, 6, 7, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19,
];

/// @brief One of the sixteen registers of a size.
///
/// @param first The first one.
///
/// @param random Source of the choice.
///
/// @return The register.
fn general(first: Register, random: &mut Random) -> Register {
    first + u32::from(random.next().to_le_bytes()[0] & 15)
}

/// @brief Sometimes adds a segment prefix.
///
/// @param instruction Receives it.
///
/// @param random Source of the choices.
fn segment(instruction: &mut Instruction, random: &mut Random) {
    if random.chance(30) {
        let prefix = random.pick(&[Register::FS, Register::GS, Register::DS, Register::SS]);
        instruction.set_segment_prefix(prefix);
    }
}

/// @brief Chooses the parts of a memory operand. Where it points to is decided
/// later, with the values of the registers.
///
/// @param instruction Receives it.
///
/// @param index Index of the operand.
///
/// @param short Whether addresses have 32 bits.
///
/// @param random Source of the choices.
fn memory(instruction: &mut Instruction, index: u32, short: bool, random: &mut Random) {
    instruction.set_op_kind(index, OpKind::Memory);
    segment(instruction, random);
    let first = if short { Register::EAX } else { Register::RAX };
    let shape = random.below(20);
    if shape == 0 {
        // An absolute address.
        instruction.set_memory_displ_size(if short { 4 } else { 8 });
        instruction.set_memory_displacement64(layout::DATA);
        return;
    }
    if shape <= 2 {
        // Relative to the instruction pointer.
        let base = if short { Register::EIP } else { Register::RIP };
        instruction.set_memory_base(base);
        instruction.set_memory_displ_size(if short { 4 } else { 8 });
        instruction.set_memory_displacement64(layout::DATA);
        return;
    }
    if shape != 3 {
        instruction.set_memory_base(general(first, random));
    }
    let with_index = general(first, random);
    if (shape == 3 || shape > 12) && with_index.full_register() != Register::RSP {
        instruction.set_memory_index(with_index);
        instruction.set_memory_index_scale(random.pick(&[1, 2, 4, 8]));
    }
    let raw = random.next().cast_signed();
    let (size, displacement) = match random.below(4) {
        0 if shape != 3 => (0, 0),
        1 => (4, raw >> 33),
        _ => (1, raw >> 57),
    };
    instruction.set_memory_displ_size(size);
    let displacement = displacement.cast_unsigned();
    instruction.set_memory_displacement64(if short {
        displacement & 0xffff_ffff
    } else {
        displacement
    });
}

/// @brief Chooses an immediate.
///
/// @param instruction Receives it.
///
/// @param index Index of the operand.
///
/// @param kind Its size and how it is extended.
///
/// @param random Source of the choice.
fn immediate(instruction: &mut Instruction, index: u32, kind: Kind, random: &mut Random) {
    let kind = match kind {
        Kind::imm8 | Kind::imm8_const_1 => OpKind::Immediate8,
        Kind::imm8sex16 => OpKind::Immediate8to16,
        Kind::imm8sex32 => OpKind::Immediate8to32,
        Kind::imm8sex64 => OpKind::Immediate8to64,
        Kind::imm16 => OpKind::Immediate16,
        Kind::imm32 => OpKind::Immediate32,
        Kind::imm32sex64 => OpKind::Immediate32to64,
        _ => OpKind::Immediate64,
    };
    let constant = instruction.code().op_code().op_kind(index) == Kind::imm8_const_1;
    let value = random.value().cast_signed();
    let value = match kind {
        _ if constant => 1,
        // Half of them are counts of shifts, and the rest do not mind.
        OpKind::Immediate8 if random.chance(70) => i64::from(random.count()),
        OpKind::Immediate8 => value & 0xff,
        OpKind::Immediate16 => value & 0xffff,
        OpKind::Immediate32 => value & 0xffff_ffff,
        OpKind::Immediate8to16 | OpKind::Immediate8to32 | OpKind::Immediate8to64 => {
            value << 56 >> 56
        }
        OpKind::Immediate32to64 => value << 32 >> 32,
        _ => value,
    };
    instruction.set_op_kind(index, kind);
    instruction.set_immediate_i64(index, value);
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::operations;

    /// @brief Decodes the instruction of a case.
    fn instruction(case: &Case) -> (Instruction, &'static str) {
        // One that is too long starts with prefixes that do nothing.
        let excess = case.code.len().saturating_sub(LONGEST);
        decode(&case.code[excess..], case.cpu.rip).unwrap()
    }

    #[test]
    fn a_case_only_depends_on_the_seed_and_the_index() {
        let generator = Generator::new(7);
        for operation in ["add", "movs", "jcc"] {
            for index in 0..50 {
                let case = generator.case(operation, index);
                assert!(case.is_some());
                assert_eq!(case, generator.case(operation, index));
                assert_ne!(case, Generator::new(8).case(operation, index));
            }
        }
        assert_eq!(generator.case("cpuid", 0), None);
    }

    #[test]
    fn every_encoding_of_every_operation_is_generated() {
        let generator = Generator::new(1);
        for operation in operations() {
            let mut missing: BTreeSet<Code> = forms(operation).iter().copied().collect();
            let count = u32::try_from(3 * missing.len()).unwrap();
            for index in 0..count {
                let case = generator.case(operation, index).unwrap();
                let (instruction, found) = instruction(&case);
                assert_eq!(found, operation);
                assert_eq!(instruction.len(), case.code.len().min(LONGEST));
                if index % RAW != RAW - 1 {
                    // The encoder picks the short form of some of them.
                    missing.remove(&instruction.code());
                }
            }
            assert!(missing.is_empty(), "{operation}: {missing:?}");
        }
    }

    #[test]
    fn raw_bytes_have_what_an_encoder_does_not_write() {
        let generator = Generator::new(1);
        let cases: Vec<Case> = (0..20_000)
            .filter_map(|index| generator.case("add", index))
            .collect();
        let has = |what: &str, test: &dyn Fn(&[u8]) -> bool| {
            assert!(cases.iter().any(|case| test(&case.code)), "{what}");
        };
        let rex = |byte: u8| byte & 0xf0 == 0x40;
        has("two REX prefixes", &|code| rex(code[0]) && rex(code[1]));
        has("REX before a legacy prefix", &|code| {
            rex(code[0]) && code[1] == 0x66
        });
        has("F2 and F3", &|code| code.starts_with(&[0xf2, 0xf3]));
        has("the prefix 66 twice", &|code| {
            code.starts_with(&[0x66, 0x66])
        });
        has("a SIB byte without index", &|code| {
            code.windows(3).any(|bytes| {
                bytes[0] <= 0x03
                    && bytes[1] & 0xc7 == 0x04
                    && bytes[2] & 0x38 == 0x20
                    && bytes[2] & 7 != 4
            })
        });
        has("lock", &|code| code[0] == 0xf0);
    }
}
