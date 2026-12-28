/*
 * @file encoded.rs
 * @brief Instructions produced by an encoder decode to what was asked for.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Instructions produced by an encoder decode to what was asked for.
//!
//! The list of forms comes from the opcode table of iced-x86, so that a form
//! nobody wrote a case for is covered as well. The operands are chosen here, as
//! values of `tailjump-core`, and handed to the encoder. What the decoder
//! returns is compared with the choice and not with what iced-x86 says.

use std::collections::{BTreeMap, BTreeSet};

use iced_x86::{Code, Encoder, Instruction, OpCodeOperandKind as Kind, OpKind, Register};
use tailjump_core::inst::{
    Decoder, Gpr, Inst, Mem, Mnemonic, Operand, Reg, Repeat, Scale, Segment, Width, Xmm,
};
use tailjump_decode_iced::IcedDecoder;

use crate::properties;
use crate::random::Random;

/// @brief Instructions generated for each form.
const PER_FORM: usize = 150;

/// @brief Names of the registers of iced-x86, by the operand they stand for.
struct Registers(BTreeMap<String, Register>);

impl Registers {
    /// @brief Collects the names.
    ///
    /// @return The table.
    fn new() -> Self {
        Self(
            Register::values()
                .map(|register| (format!("{register:?}"), register))
                .collect(),
        )
    }

    /// @brief Finds the register of iced-x86 for an operand.
    ///
    /// @param reg The operand.
    ///
    /// @return The register.
    fn get(&self, reg: Reg) -> Register {
        const LOW: [&str; 16] = [
            "AL", "CL", "DL", "BL", "SPL", "BPL", "SIL", "DIL", "R8L", "R9L", "R10L", "R11L",
            "R12L", "R13L", "R14L", "R15L",
        ];
        const HIGH: [&str; 4] = ["AH", "CH", "DH", "BH"];
        const WORD: [&str; 8] = ["AX", "CX", "DX", "BX", "SP", "BP", "SI", "DI"];
        let number = Gpr::ALL
            .iter()
            .position(|gpr| *gpr == reg.gpr())
            .expect("the list is complete");
        let name = if Some(reg) == Reg::high_byte(reg.gpr()) {
            HIGH[number].to_owned()
        } else {
            match (reg.width(), number) {
                (Width::W8, _) => LOW[number].to_owned(),
                (Width::W16, 0..8) => WORD[number].to_owned(),
                (Width::W32, 0..8) => format!("E{}", WORD[number]),
                (Width::W64, 0..8) => format!("R{}", WORD[number]),
                (Width::W16, _) => format!("R{number}W"),
                (Width::W32, _) => format!("R{number}D"),
                (Width::W64, _) => format!("R{number}"),
                (Width::W128, _) => unreachable!("it is a vector register"),
            }
        };
        self.0[&name]
    }
}

/// @brief What the generator needs to choose the operands of one instruction.
struct Generator<'a> {
    /// @brief Source of the choices.
    random: &'a mut Random,
    /// @brief Names of the registers.
    registers: &'a Registers,
    /// @brief The instruction that the encoder will receive.
    instruction: Instruction,
    /// @brief The operation.
    mnemonic: Mnemonic,
    /// @brief Address of the instruction.
    ip: u64,
    /// @brief Size of the addresses it uses.
    address_width: Width,
}

impl Generator<'_> {
    /// @brief Chooses an operand and gives it to the instruction.
    ///
    /// @param index Index of the operand.
    ///
    /// @param kind What the form accepts.
    ///
    /// @param width Size of the operand, for the kinds that do not say it.
    ///
    /// @return The operand.
    fn operand(&mut self, index: u32, kind: Kind, width: Width) -> Operand {
        let width = kind_width(kind).unwrap_or(width);
        match kind {
            Kind::al | Kind::ax | Kind::eax | Kind::rax => {
                self.register(index, Reg::new(Gpr::Rax, width))
            }
            Kind::cl => self.register(index, Reg::new(Gpr::Rcx, width)),
            Kind::r8_or_mem
            | Kind::r16_or_mem
            | Kind::r32_or_mem
            | Kind::r64_or_mem
            | Kind::xmm_or_mem
                if self.random.below(3) > 0 =>
            {
                self.memory(index, width)
            }
            Kind::mem => self.memory(index, width),
            Kind::xmm_reg | Kind::xmm_rm | Kind::xmm_or_mem => self.vector(index),
            Kind::mem_offs => self.fixed(index, width),
            Kind::es_rDI | Kind::seg_rSI => self.element(index, kind, width),
            Kind::br64_1 => self.target(index, 100),
            Kind::br64_4 => self.target(index, 1 << 30),
            _ if format!("{kind:?}").starts_with("imm") => self.immediate(index, kind),
            _ => {
                let mut gpr = self.random.pick(&Gpr::ALL);
                // The short form of xchg with RAX is the encoding of `nop`.
                let short = format!("{kind:?}").ends_with("_opcode");
                if self.mnemonic == Mnemonic::Xchg && short && gpr == Gpr::Rax {
                    gpr = Gpr::R8;
                }
                let high =
                    Reg::high_byte(gpr).filter(|_| width == Width::W8 && self.random.below(2) == 0);
                self.register(index, high.unwrap_or(Reg::new(gpr, width)))
            }
        }
    }

    /// @brief Sets a vector register as an operand.
    ///
    /// @param index Index of the operand.
    ///
    /// @return The operand.
    fn vector(&mut self, index: u32) -> Operand {
        let number = self.random.below(16);
        let register = self.registers.0[&format!("XMM{number}")];
        self.instruction.set_op_kind(index, OpKind::Register);
        self.instruction.set_op_register(index, register);
        let xmm = u8::try_from(number).ok().and_then(Xmm::new);
        Operand::Xmm(xmm.expect("one of the 16"))
    }

    /// @brief Sets a register operand.
    ///
    /// @param index Index of the operand.
    ///
    /// @param reg The register.
    ///
    /// @return The operand.
    fn register(&mut self, index: u32, reg: Reg) -> Operand {
        self.instruction.set_op_kind(index, OpKind::Register);
        self.instruction
            .set_op_register(index, self.registers.get(reg));
        Operand::Reg(reg)
    }

    /// @brief Sets a branch target near the instruction.
    ///
    /// @param index Index of the operand.
    ///
    /// @param reach Largest distance.
    ///
    /// @return The operand.
    fn target(&mut self, index: u32, reach: usize) -> Operand {
        let target = self.ip + self.random.below(reach) as u64;
        self.instruction.set_op_kind(index, OpKind::NearBranch64);
        self.instruction.set_near_branch64(target);
        Operand::Target(target)
    }

    /// @brief Sets an immediate.
    ///
    /// @param index Index of the operand.
    ///
    /// @param kind Its size and whether it is extended.
    ///
    /// @return The operand.
    fn immediate(&mut self, index: u32, kind: Kind) -> Operand {
        let (op_kind, bits) = match kind {
            Kind::imm8 | Kind::imm8_const_1 => (OpKind::Immediate8, 8),
            Kind::imm8sex16 => (OpKind::Immediate8to16, 8),
            Kind::imm8sex32 => (OpKind::Immediate8to32, 8),
            Kind::imm8sex64 => (OpKind::Immediate8to64, 8),
            Kind::imm16 => (OpKind::Immediate16, 16),
            Kind::imm32 => (OpKind::Immediate32, 32),
            Kind::imm32sex64 => (OpKind::Immediate32to64, 32),
            Kind::imm64 => (OpKind::Immediate64, 64),
            other => panic!("immediate {other:?}"),
        };
        let raw = self.random.next() << (64 - bits);
        let value = match self.mnemonic {
            _ if kind == Kind::imm8_const_1 => 1,
            Mnemonic::Bt
            | Mnemonic::Btr
            | Mnemonic::Bts
            | Mnemonic::Pshufd
            | Mnemonic::Pslld
            | Mnemonic::Pslldq
            | Mnemonic::Psrld
            | Mnemonic::Psrldq
            | Mnemonic::Ret
            | Mnemonic::Rol
            | Mnemonic::Ror
            | Mnemonic::Sar
            | Mnemonic::Shl
            | Mnemonic::Shld
            | Mnemonic::Shr
            | Mnemonic::Shrd
            | Mnemonic::Shufps => (raw >> (64 - bits)).cast_signed(),
            _ => raw.cast_signed() >> (64 - bits),
        };
        self.instruction.set_op_kind(index, op_kind);
        self.instruction.set_immediate_i64(index, value);
        Operand::Imm(value)
    }

    /// @brief Chooses a segment prefix, or none.
    ///
    /// @return The segment, if it is one with a base.
    fn segment(&mut self) -> Option<Segment> {
        let (prefix, segment) = self.random.pick(&[
            (Register::None, None),
            (Register::None, None),
            (Register::CS, None),
            (Register::DS, None),
            (Register::FS, Some(Segment::Fs)),
            (Register::GS, Some(Segment::Gs)),
        ]);
        self.instruction.set_segment_prefix(prefix);
        segment
    }

    /// @brief Sets an implicit string operand.
    ///
    /// @param index Index of the operand.
    ///
    /// @param kind Whether it is the source or the destination.
    ///
    /// @param width Its size.
    ///
    /// @return The operand.
    fn element(&mut self, index: u32, kind: Kind, width: Width) -> Operand {
        let short = self.address_width == Width::W32;
        let (op_kind, base) = match (kind, short) {
            (Kind::es_rDI, false) => (OpKind::MemoryESRDI, Gpr::Rdi),
            (Kind::es_rDI, true) => (OpKind::MemoryESEDI, Gpr::Rdi),
            (_, false) => (OpKind::MemorySegRSI, Gpr::Rsi),
            (_, true) => (OpKind::MemorySegESI, Gpr::Rsi),
        };
        self.instruction.set_op_kind(index, op_kind);
        let segment = if base == Gpr::Rsi {
            self.segment()
        } else {
            None
        };
        Operand::Mem(Mem {
            segment,
            base: Some(base),
            address_width: self.address_width,
            ..Mem::absolute(0, width)
        })
    }

    /// @brief Sets the operand of the forms of `mov` that hold a whole address.
    ///
    /// @param index Index of the operand.
    ///
    /// @param width Size of the access.
    ///
    /// @return The operand.
    fn fixed(&mut self, index: u32, width: Width) -> Operand {
        self.instruction.set_op_kind(index, OpKind::Memory);
        let segment = self.segment();
        let raw = self.random.next();
        let displacement = self.displacement(raw.cast_signed());
        Operand::Mem(Mem {
            segment,
            address_width: self.address_width,
            displacement,
            ..Mem::absolute(0, width)
        })
    }

    /// @brief Gives a displacement of full size to the instruction.
    ///
    /// @param value The displacement, cut to the size of the addresses.
    ///
    /// @return The value that is left.
    fn displacement(&mut self, value: i64) -> i64 {
        let instruction = &mut self.instruction;
        if self.address_width == Width::W32 {
            let low = value << 32 >> 32;
            instruction.set_memory_displ_size(4);
            instruction.set_memory_displacement64(low.cast_unsigned() & 0xffff_ffff);
            low
        } else {
            instruction.set_memory_displ_size(8);
            instruction.set_memory_displacement64(value.cast_unsigned());
            value
        }
    }

    /// @brief Sets a memory operand with random parts.
    ///
    /// @param index Index of the operand.
    ///
    /// @param width Size of the access.
    ///
    /// @return The operand.
    fn memory(&mut self, index: u32, width: Width) -> Operand {
        self.instruction.set_op_kind(index, OpKind::Memory);
        let mut mem = Mem {
            segment: self.segment(),
            address_width: self.address_width,
            ..Mem::absolute(0, width)
        };
        let short = self.address_width == Width::W32;
        let shape = self.random.below(8);
        if shape == 0 {
            // Relative to the instruction pointer.
            let base = if short { Register::EIP } else { Register::RIP };
            let address = self.ip + self.random.below(1 << 30) as u64;
            self.instruction.set_memory_base(base);
            mem.displacement = self.displacement(address.cast_signed());
            return Operand::Mem(mem);
        }
        if shape != 1 && shape != 2 {
            let base = self.random.pick(&Gpr::ALL);
            let reg = Reg::new(base, self.address_width);
            self.instruction.set_memory_base(self.registers.get(reg));
            mem.base = Some(base);
        }
        if shape.is_multiple_of(2) {
            let index = self.random.pick(&Gpr::ALL);
            if index != Gpr::Rsp {
                let reg = Reg::new(index, self.address_width);
                self.instruction.set_memory_index(self.registers.get(reg));
                mem.index = Some(index);
                mem.scale = self
                    .random
                    .pick(&[Scale::One, Scale::Two, Scale::Four, Scale::Eight]);
                self.instruction
                    .set_memory_index_scale(u32::from(mem.scale.factor()));
            }
        }
        let raw = self.random.next().cast_signed() >> 32;
        let value = if self.random.below(2) == 0 {
            raw
        } else {
            raw >> 24
        };
        mem.displacement = self.displacement(value);
        Operand::Mem(mem)
    }
}

/// @brief The size that the name of an operand kind begins with.
///
/// @param kind The kind.
///
/// @return The size of a register or of what can be in its place.
fn kind_width(kind: Kind) -> Option<Width> {
    match kind {
        Kind::al | Kind::cl => return Some(Width::W8),
        Kind::ax => return Some(Width::W16),
        Kind::eax => return Some(Width::W32),
        Kind::rax => return Some(Width::W64),
        _ => {}
    }
    let name = format!("{kind:?}");
    [
        ("r8_", Width::W8),
        ("r16_", Width::W16),
        ("r32_", Width::W32),
        ("r64_", Width::W64),
    ]
    .into_iter()
    .find_map(|(prefix, width)| name.starts_with(prefix).then_some(width))
}

/// @brief The operand size of an operation with vector registers.
///
/// @param mnemonic The operation.
///
/// @return The size, or `None` if it is another operation.
fn vector_width(mnemonic: Mnemonic) -> Option<Width> {
    match mnemonic {
        Mnemonic::Movd
        | Mnemonic::Cvtsi2ss
        | Mnemonic::Divss
        | Mnemonic::Movss
        | Mnemonic::Ucomiss => Some(Width::W32),
        Mnemonic::Movhps | Mnemonic::Movlps => Some(Width::W64),
        Mnemonic::Movdqa | Mnemonic::Movdqu | Mnemonic::Shufps => Some(Width::W128),
        // All the others that start with it, except `pop` and `push`.
        Mnemonic::Pop | Mnemonic::Push => None,
        _ => mnemonic.name().starts_with('p').then_some(Width::W128),
    }
}

/// @brief The names that iced-x86 gives to the operations of the engine.
///
/// @return Each name with its operation, and the width when it is in the name.
fn names() -> BTreeMap<String, (Mnemonic, Option<Width>)> {
    let mut names = BTreeMap::new();
    for mnemonic in Mnemonic::ALL {
        let sizes = [
            ("b", Width::W8),
            ("w", Width::W16),
            ("d", Width::W32),
            ("q", Width::W64),
        ];
        match mnemonic {
            Mnemonic::Cmps | Mnemonic::Lods | Mnemonic::Movs | Mnemonic::Scas | Mnemonic::Stos => {
                for (suffix, width) in sizes {
                    names.insert(format!("{mnemonic}{suffix}"), (*mnemonic, Some(width)));
                }
            }
            _ => {
                names.insert(mnemonic.to_string(), (*mnemonic, vector_width(*mnemonic)));
            }
        }
    }
    names.insert("sal".to_owned(), (Mnemonic::Shl, None));
    names.insert("movsxd".to_owned(), (Mnemonic::Movsx, None));
    names.insert("cbw".to_owned(), (Mnemonic::Cdqe, Some(Width::W16)));
    names.insert("cwde".to_owned(), (Mnemonic::Cdqe, Some(Width::W32)));
    names.insert("cwd".to_owned(), (Mnemonic::Cqo, Some(Width::W16)));
    names.insert("cdq".to_owned(), (Mnemonic::Cqo, Some(Width::W32)));
    names.insert("movq".to_owned(), (Mnemonic::Movd, Some(Width::W64)));
    names.insert(
        "cvtsi2sd".to_owned(),
        (Mnemonic::Cvtsi2ss, Some(Width::W64)),
    );
    names.insert("divsd".to_owned(), (Mnemonic::Divss, Some(Width::W64)));
    names.insert("ucomisd".to_owned(), (Mnemonic::Ucomiss, Some(Width::W64)));
    // The same operation in the encodings for elements of another type.
    for (mnemonic, others) in [
        (Mnemonic::Movdqa, ["movaps", "movapd"]),
        (Mnemonic::Movdqu, ["movups", "movupd"]),
        (Mnemonic::Movhps, ["movhpd", "movhps"]),
        (Mnemonic::Movlps, ["movlpd", "movlps"]),
        (Mnemonic::Pand, ["andps", "andpd"]),
        (Mnemonic::Por, ["orps", "orpd"]),
        (Mnemonic::Pxor, ["xorps", "xorpd"]),
    ] {
        for name in others {
            names.insert(name.to_owned(), (mnemonic, vector_width(mnemonic)));
        }
    }
    names
}

/// @brief Tells whether the representation has a kind of operand.
///
/// @param kind The kind.
///
/// @param mnemonic The operation. A memory operand without a size is a far
/// pointer, except for a few.
///
/// @return Whether an instruction with it has to be translated.
fn expressible(kind: Kind, mnemonic: Mnemonic) -> bool {
    kind_width(kind).is_some()
        || format!("{kind:?}").starts_with("imm")
        || matches!(
            kind,
            Kind::mem_offs | Kind::es_rDI | Kind::seg_rSI | Kind::br64_1 | Kind::br64_4
        )
        || (kind == Kind::mem
            && matches!(
                mnemonic,
                Mnemonic::Lea | Mnemonic::Movhps | Mnemonic::Movlps
            ))
        || (matches!(kind, Kind::xmm_reg | Kind::xmm_rm | Kind::xmm_or_mem)
            && vector_width(mnemonic).is_some())
}

#[test]
fn every_form_of_the_supported_instructions_survives_the_encoder() {
    let registers = Registers::new();
    let names = names();
    let mut random = Random::new(0x656e_636f_6465_0001);
    let mut covered = BTreeSet::new();
    let (mut forms, mut checked, mut refused) = (0, 0, 0);
    for code in Code::values() {
        let info = code.op_code();
        let name = format!("{:?}", code.mnemonic()).to_lowercase();
        let Some((mut mnemonic, mut named_width)) = names.get(&name).copied() else {
            continue;
        };
        let kinds = info.op_kinds();
        if name == "movsd" && kinds.contains(&Kind::xmm_reg) {
            // The name is also that of a string instruction.
            (mnemonic, named_width) = (Mnemonic::Movss, Some(Width::W64));
        }
        // This one counts in ECX, and the representation cannot say it.
        if code == Code::Loop_rel8_64_ECX {
            continue;
        }
        if !info.intel_decoder64() || !kinds.iter().all(|kind| expressible(*kind, mnemonic)) {
            continue;
        }
        forms += 1;
        covered.insert(mnemonic.to_string());
        for _ in 0..PER_FORM {
            let mut generator = Generator {
                ip: random.next() >> 34,
                address_width: random.pick(&[Width::W64, Width::W64, Width::W32]),
                random: &mut random,
                registers: &registers,
                instruction: Instruction::default(),
                mnemonic,
            };
            generator.instruction.set_code(code);
            let mut operands: Vec<Operand> = Vec::new();
            // An address does not say how much is accessed: the name or the
            // register next to it does.
            let width = named_width
                .or_else(|| kinds.iter().find_map(|kind| kind_width(*kind)))
                .unwrap_or(Width::W64);
            for (index, kind) in (0..).zip(kinds) {
                operands.push(generator.operand(index, *kind, width));
            }
            let (mut instruction, ip) = (generator.instruction, generator.ip);

            let mut lock = false;
            if info.can_use_lock_prefix() && matches!(operands.first(), Some(Operand::Mem(_))) {
                lock = random.below(2) == 0;
                instruction.set_has_lock_prefix(lock);
            }
            let mut repeat = Repeat::Once;
            if info.can_use_rep_prefix() {
                repeat = random.pick(&[Repeat::Once, Repeat::Rep, Repeat::Repne]);
                instruction.set_has_rep_prefix(repeat == Repeat::Rep);
                instruction.set_has_repne_prefix(repeat == Repeat::Repne);
            }

            let mut encoder = Encoder::new(64);
            let Ok(length) = encoder.encode(&instruction, ip) else {
                // AH, CH, DH and BH cannot be used with a REX prefix.
                assert!(operands.iter().any(|operand| matches!(operand,
                    Operand::Reg(reg) if Some(*reg) == Reg::high_byte(reg.gpr()))));
                refused += 1;
                continue;
            };
            let bytes = encoder.take_buffer();
            assert_eq!(bytes.len(), length);

            if mnemonic == Mnemonic::Nop {
                operands.clear();
            }
            let width = match operands.first() {
                _ if vector_width(mnemonic).is_some() => named_width.expect("it has one"),
                Some(Operand::Reg(reg)) => reg.width(),
                Some(Operand::Mem(mem)) => mem.width,
                _ => match code {
                    Code::Leavew | Code::Pushw_imm8 | Code::Push_imm16 => Width::W16,
                    _ => named_width.unwrap_or(Width::W64),
                },
            };
            let length = u8::try_from(length).expect("at most 15");
            let expected = Inst::new(mnemonic, width, length, &operands)
                .expect("a valid description")
                .with_lock(lock)
                .with_repeat(repeat);
            assert_eq!(
                IcedDecoder.decode(&bytes, ip).as_ref(),
                Ok(&expected),
                "{code:?} {bytes:02x?}"
            );
            properties::check(&IcedDecoder, &bytes, ip);
            checked += 1;
        }
    }
    println!("{forms} forms, {checked} instructions, {refused} without an encoding");
    let all: BTreeSet<String> = Mnemonic::ALL.iter().map(ToString::to_string).collect();
    assert_eq!(covered, all, "a mnemonic has no form");
    assert!(checked > 30_000 && refused < checked / 20);
}
