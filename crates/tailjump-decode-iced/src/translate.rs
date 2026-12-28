/*
 * @file translate.rs
 * @brief Translation from iced-x86 into the representation of the engine.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Translation from iced-x86 into the representation of the engine.
//!
//! Every function returns `None` for what the representation cannot express,
//! and the whole instruction is then unsupported. There is no default that
//! could hide a case nobody thought of.

use iced_x86::{Code, Instruction, MemorySize, Mnemonic as Iced, OpKind, Register};
use tailjump_core::inst::{
    Condition, Gpr, Inst, Mem, Mnemonic, Operand, Reg, Repeat, Scale, Segment, Width, Xmm,
};

/// @brief Translates an instruction.
///
/// @param instruction A valid instruction.
///
/// @return The instruction, or `None` if it is not supported.
pub fn inst(instruction: &Instruction) -> Option<Inst> {
    if let Some((mnemonic, width)) = vector(instruction.code()) {
        return vector_inst(instruction, mnemonic, width);
    }
    let mnemonic = mnemonic(instruction.mnemonic())?;
    if mnemonic == Mnemonic::Loop && instruction.code() != Code::Loop_rel8_64_RCX {
        // With the prefix 67 it counts in ECX, and no operand would say it.
        return None;
    }
    let mut operands = [Operand::Imm(0); Inst::MAX_OPERANDS];
    let count = match mnemonic {
        // The long forms encode an operand that is not accessed.
        Mnemonic::Nop => 0,
        _ => instruction.op_count(),
    };
    for (index, slot) in (0..count).zip(&mut operands) {
        *slot = operand(instruction, index, mnemonic)?;
    }
    let operands = operands.get(..usize::try_from(count).ok()?)?;
    let width = width(instruction.code(), operands.first());
    Some(
        Inst::new(mnemonic, width, length(instruction), operands)?
            .with_repeat(repeat(instruction, mnemonic))
            .with_lock(instruction.has_lock_prefix()),
    )
}

/// @brief Translates an instruction with vector registers.
///
/// @param instruction One of those of [`vector`].
///
/// @param mnemonic Its operation.
///
/// @param width Its operand size.
///
/// @return The instruction, or `None` if it is not supported.
fn vector_inst(instruction: &Instruction, mnemonic: Mnemonic, width: Width) -> Option<Inst> {
    let mut operands = [Operand::Imm(0); Inst::MAX_OPERANDS];
    let count = instruction.op_count();
    for (index, slot) in (0..count).zip(&mut operands) {
        *slot = match instruction.op_kind(index) {
            OpKind::Register => {
                let register = instruction.op_register(index);
                xmm(register)
                    .map(Operand::Xmm)
                    .or_else(|| general(register).map(Operand::Reg))?
            }
            _ => operand(instruction, index, mnemonic)?,
        };
    }
    let operands = operands.get(..usize::try_from(count).ok()?)?;
    Inst::new(mnemonic, width, length(instruction), operands)
}

/// @brief Translates an operation on vector registers.
///
/// It goes by the exact form and not by the name: most names are also MMX
/// instructions, and `movsd` is a string instruction as well.
///
/// @param code The form.
///
/// @return The operation and its operand size, or `None` if it is something else
/// or the engine does not have it.
fn vector(code: Code) -> Option<(Mnemonic, Width)> {
    let mnemonic = match code {
        Code::Movd_xmm_rm32 | Code::Movd_rm32_xmm => return Some((Mnemonic::Movd, Width::W32)),
        Code::Movq_xmm_rm64
        | Code::Movq_rm64_xmm
        | Code::Movq_xmm_xmmm64
        | Code::Movq_xmmm64_xmm => return Some((Mnemonic::Movd, Width::W64)),
        Code::Movss_xmm_xmmm32 | Code::Movss_xmmm32_xmm => {
            return Some((Mnemonic::Movss, Width::W32));
        }
        Code::Movsd_xmm_xmmm64 | Code::Movsd_xmmm64_xmm => {
            return Some((Mnemonic::Movss, Width::W64));
        }
        Code::Cvtsi2ss_xmm_rm32 | Code::Cvtsi2ss_xmm_rm64 => {
            return Some((Mnemonic::Cvtsi2ss, Width::W32));
        }
        Code::Cvtsi2sd_xmm_rm32 | Code::Cvtsi2sd_xmm_rm64 => {
            return Some((Mnemonic::Cvtsi2ss, Width::W64));
        }
        Code::Divss_xmm_xmmm32 => return Some((Mnemonic::Divss, Width::W32)),
        Code::Divsd_xmm_xmmm64 => return Some((Mnemonic::Divss, Width::W64)),
        Code::Ucomiss_xmm_xmmm32 => return Some((Mnemonic::Ucomiss, Width::W32)),
        Code::Ucomisd_xmm_xmmm64 => return Some((Mnemonic::Ucomiss, Width::W64)),
        Code::Movhps_xmm_m64
        | Code::Movhps_m64_xmm
        | Code::Movhpd_xmm_m64
        | Code::Movhpd_m64_xmm => return Some((Mnemonic::Movhps, Width::W64)),
        Code::Movlps_xmm_m64
        | Code::Movlps_m64_xmm
        | Code::Movlpd_xmm_m64
        | Code::Movlpd_m64_xmm => return Some((Mnemonic::Movlps, Width::W64)),
        Code::Movaps_xmm_xmmm128
        | Code::Movaps_xmmm128_xmm
        | Code::Movapd_xmm_xmmm128
        | Code::Movapd_xmmm128_xmm
        | Code::Movdqa_xmm_xmmm128
        | Code::Movdqa_xmmm128_xmm => Mnemonic::Movdqa,
        Code::Movups_xmm_xmmm128
        | Code::Movups_xmmm128_xmm
        | Code::Movupd_xmm_xmmm128
        | Code::Movupd_xmmm128_xmm
        | Code::Movdqu_xmm_xmmm128
        | Code::Movdqu_xmmm128_xmm => Mnemonic::Movdqu,
        Code::Paddd_xmm_xmmm128 => Mnemonic::Paddd,
        Code::Pand_xmm_xmmm128 | Code::Andps_xmm_xmmm128 | Code::Andpd_xmm_xmmm128 => {
            Mnemonic::Pand
        }
        Code::Pcmpeqb_xmm_xmmm128 => Mnemonic::Pcmpeqb,
        Code::Pcmpeqd_xmm_xmmm128 => Mnemonic::Pcmpeqd,
        Code::Pmovmskb_r32_xmm | Code::Pmovmskb_r64_xmm => Mnemonic::Pmovmskb,
        Code::Por_xmm_xmmm128 | Code::Orps_xmm_xmmm128 | Code::Orpd_xmm_xmmm128 => Mnemonic::Por,
        Code::Pshufd_xmm_xmmm128_imm8 => Mnemonic::Pshufd,
        Code::Pslld_xmm_imm8 | Code::Pslld_xmm_xmmm128 => Mnemonic::Pslld,
        Code::Pslldq_xmm_imm8 => Mnemonic::Pslldq,
        Code::Psubb_xmm_xmmm128 => Mnemonic::Psubb,
        Code::Psrld_xmm_imm8 | Code::Psrld_xmm_xmmm128 => Mnemonic::Psrld,
        Code::Psrldq_xmm_imm8 => Mnemonic::Psrldq,
        Code::Punpckhbw_xmm_xmmm128 => Mnemonic::Punpckhbw,
        Code::Punpckhdq_xmm_xmmm128 => Mnemonic::Punpckhdq,
        Code::Punpckhwd_xmm_xmmm128 => Mnemonic::Punpckhwd,
        Code::Punpcklbw_xmm_xmmm128 => Mnemonic::Punpcklbw,
        Code::Punpckldq_xmm_xmmm128 => Mnemonic::Punpckldq,
        Code::Punpcklqdq_xmm_xmmm128 => Mnemonic::Punpcklqdq,
        Code::Punpcklwd_xmm_xmmm128 => Mnemonic::Punpcklwd,
        Code::Pxor_xmm_xmmm128 | Code::Xorps_xmm_xmmm128 | Code::Xorpd_xmm_xmmm128 => {
            Mnemonic::Pxor
        }
        Code::Shufps_xmm_xmmm128_imm8 => Mnemonic::Shufps,
        _ => return None,
    };
    Some((mnemonic, Width::W128))
}

/// @brief Size of an instruction.
///
/// @param instruction A valid instruction.
///
/// @return Its size in bytes, at most 15.
pub fn length(instruction: &Instruction) -> u8 {
    u8::try_from(instruction.len()).unwrap_or(u8::MAX)
}

/// @brief Translates the operation.
///
/// Three names of iced-x86 are not enough to tell the operation: `Movsd` and
/// `Cmpsd` are also SSE2 instructions, which [`vector`] has already taken or
/// does not have, and `Mov` also reaches segment, control and debug
/// registers. Those forms have an operand that [`general`] refuses.
///
/// The emulated processor has neither `tzcnt` nor `lzcnt`. It ignores the prefix
/// that makes them different from `bsf` and `bsr`, and `rdsspd` and `rdsspq` are
/// hints that do nothing.
///
/// @param mnemonic The name that iced-x86 gives.
///
/// @return The operation, or `None` if the engine does not have it.
fn mnemonic(mnemonic: Iced) -> Option<Mnemonic> {
    Some(match mnemonic {
        Iced::Adc => Mnemonic::Adc,
        Iced::Add => Mnemonic::Add,
        Iced::And => Mnemonic::And,
        Iced::Bsf | Iced::Tzcnt => Mnemonic::Bsf,
        Iced::Bsr | Iced::Lzcnt => Mnemonic::Bsr,
        Iced::Bswap => Mnemonic::Bswap,
        Iced::Bt => Mnemonic::Bt,
        Iced::Btr => Mnemonic::Btr,
        Iced::Bts => Mnemonic::Bts,
        Iced::Call => Mnemonic::Call,
        Iced::Cbw | Iced::Cwde | Iced::Cdqe => Mnemonic::Cdqe,
        Iced::Cld => Mnemonic::Cld,
        Iced::Cmp => Mnemonic::Cmp,
        Iced::Cmpsb | Iced::Cmpsw | Iced::Cmpsd | Iced::Cmpsq => Mnemonic::Cmps,
        Iced::Cmpxchg => Mnemonic::Cmpxchg,
        Iced::Cpuid => Mnemonic::Cpuid,
        Iced::Cwd | Iced::Cdq | Iced::Cqo => Mnemonic::Cqo,
        Iced::Dec => Mnemonic::Dec,
        Iced::Div => Mnemonic::Div,
        Iced::Endbr64 => Mnemonic::Endbr64,
        Iced::Hlt => Mnemonic::Hlt,
        Iced::Idiv => Mnemonic::Idiv,
        Iced::Imul => Mnemonic::Imul,
        Iced::Inc => Mnemonic::Inc,
        Iced::Int3 => Mnemonic::Int3,
        Iced::Jmp => Mnemonic::Jmp,
        Iced::Lea => Mnemonic::Lea,
        Iced::Leave => Mnemonic::Leave,
        Iced::Lfence => Mnemonic::Lfence,
        Iced::Lodsb | Iced::Lodsw | Iced::Lodsd | Iced::Lodsq => Mnemonic::Lods,
        Iced::Loop => Mnemonic::Loop,
        Iced::Mfence => Mnemonic::Mfence,
        Iced::Mov => Mnemonic::Mov,
        Iced::Movsb | Iced::Movsw | Iced::Movsd | Iced::Movsq => Mnemonic::Movs,
        Iced::Movsx | Iced::Movsxd => Mnemonic::Movsx,
        Iced::Movzx => Mnemonic::Movzx,
        Iced::Mul => Mnemonic::Mul,
        Iced::Neg => Mnemonic::Neg,
        Iced::Nop | Iced::Rdsspd | Iced::Rdsspq => Mnemonic::Nop,
        Iced::Not => Mnemonic::Not,
        Iced::Or => Mnemonic::Or,
        Iced::Pop => Mnemonic::Pop,
        Iced::Push => Mnemonic::Push,
        Iced::Rdtsc => Mnemonic::Rdtsc,
        Iced::Ret => Mnemonic::Ret,
        Iced::Rol => Mnemonic::Rol,
        Iced::Ror => Mnemonic::Ror,
        Iced::Sar => Mnemonic::Sar,
        Iced::Sbb => Mnemonic::Sbb,
        Iced::Sfence => Mnemonic::Sfence,
        Iced::Scasb | Iced::Scasw | Iced::Scasd | Iced::Scasq => Mnemonic::Scas,
        Iced::Shl | Iced::Sal => Mnemonic::Shl,
        Iced::Shld => Mnemonic::Shld,
        Iced::Shr => Mnemonic::Shr,
        Iced::Shrd => Mnemonic::Shrd,
        Iced::Std => Mnemonic::Std,
        Iced::Stosb | Iced::Stosw | Iced::Stosd | Iced::Stosq => Mnemonic::Stos,
        Iced::Sub => Mnemonic::Sub,
        Iced::Syscall => Mnemonic::Syscall,
        Iced::Test => Mnemonic::Test,
        Iced::Ud2 => Mnemonic::Ud2,
        Iced::Xadd => Mnemonic::Xadd,
        Iced::Xchg => Mnemonic::Xchg,
        Iced::Xor => Mnemonic::Xor,
        _ => return conditional(mnemonic),
    })
}

/// @brief The conditional jumps, in the order of [`Condition::ALL`].
const JUMPS: [Iced; 16] = [
    Iced::Jo,
    Iced::Jno,
    Iced::Jb,
    Iced::Jae,
    Iced::Je,
    Iced::Jne,
    Iced::Jbe,
    Iced::Ja,
    Iced::Js,
    Iced::Jns,
    Iced::Jp,
    Iced::Jnp,
    Iced::Jl,
    Iced::Jge,
    Iced::Jle,
    Iced::Jg,
];

/// @brief The instructions that store a condition, in the order of [`Condition::ALL`].
const SETS: [Iced; 16] = [
    Iced::Seto,
    Iced::Setno,
    Iced::Setb,
    Iced::Setae,
    Iced::Sete,
    Iced::Setne,
    Iced::Setbe,
    Iced::Seta,
    Iced::Sets,
    Iced::Setns,
    Iced::Setp,
    Iced::Setnp,
    Iced::Setl,
    Iced::Setge,
    Iced::Setle,
    Iced::Setg,
];

/// @brief The conditional moves, in the order of [`Condition::ALL`].
const MOVES: [Iced; 16] = [
    Iced::Cmovo,
    Iced::Cmovno,
    Iced::Cmovb,
    Iced::Cmovae,
    Iced::Cmove,
    Iced::Cmovne,
    Iced::Cmovbe,
    Iced::Cmova,
    Iced::Cmovs,
    Iced::Cmovns,
    Iced::Cmovp,
    Iced::Cmovnp,
    Iced::Cmovl,
    Iced::Cmovge,
    Iced::Cmovle,
    Iced::Cmovg,
];

/// @brief Translates an operation that has a condition.
///
/// @param mnemonic The name that iced-x86 gives.
///
/// @return The operation with its condition, or `None` if it is another one.
fn conditional(mnemonic: Iced) -> Option<Mnemonic> {
    let condition = |names: &[Iced; 16]| {
        let mut pairs = names.iter().zip(Condition::ALL);
        pairs
            .find(|(name, _)| **name == mnemonic)
            .map(|(_, condition)| condition)
    };
    condition(&JUMPS)
        .map(Mnemonic::Jcc)
        .or_else(|| condition(&SETS).map(Mnemonic::Setcc))
        .or_else(|| condition(&MOVES).map(Mnemonic::Cmovcc))
}

/// @brief Finds the operand size.
///
/// @param code The exact form of the instruction.
///
/// @param first Its first operand, if it has any.
///
/// @return The size of a first operand in a register or in memory. The others
/// are 64 bits wide unless the form says something else.
fn width(code: Code, first: Option<&Operand>) -> Width {
    match (code, first) {
        (Code::Cbw | Code::Cwd | Code::Pushw_imm8 | Code::Push_imm16 | Code::Leavew, _) => {
            Width::W16
        }
        (Code::Cwde | Code::Cdq, _) => Width::W32,
        (_, Some(Operand::Reg(reg))) => reg.width(),
        (_, Some(Operand::Mem(mem))) => mem.width,
        _ => Width::W64,
    }
}

/// @brief Finds out how a string instruction repeats.
///
/// @param instruction A valid instruction.
///
/// @param mnemonic Its operation.
///
/// @return [`Repeat::Once`] for the instructions on which the prefixes F2 and F3
/// do nothing, such as `repz ret`.
fn repeat(instruction: &Instruction, mnemonic: Mnemonic) -> Repeat {
    match mnemonic {
        Mnemonic::Cmps | Mnemonic::Lods | Mnemonic::Movs | Mnemonic::Scas | Mnemonic::Stos => {
            if instruction.has_repne_prefix() {
                Repeat::Repne
            } else if instruction.has_rep_prefix() {
                Repeat::Rep
            } else {
                Repeat::Once
            }
        }
        _ => Repeat::Once,
    }
}

/// @brief Translates one operand.
///
/// @param instruction A valid instruction.
///
/// @param index Index of the operand.
///
/// @param mnemonic The operation.
///
/// @return The operand, or `None` if it cannot be expressed.
fn operand(instruction: &Instruction, index: u32, mnemonic: Mnemonic) -> Option<Operand> {
    let string = |base, address_width, segment| {
        Some(Operand::Mem(Mem {
            segment,
            base: Some(base),
            address_width,
            ..Mem::absolute(0, access_width(instruction)?)
        }))
    };
    let kind = instruction.op_kind(index);
    match kind {
        OpKind::Register => general(instruction.op_register(index)).map(Operand::Reg),
        OpKind::Memory => memory(instruction).map(Operand::Mem),
        // The destination is always in ES, whatever the prefix says.
        OpKind::MemoryESRDI => string(Gpr::Rdi, Width::W64, None),
        OpKind::MemoryESEDI => string(Gpr::Rdi, Width::W32, None),
        OpKind::MemorySegRSI => string(Gpr::Rsi, Width::W64, segment(instruction)),
        OpKind::MemorySegESI => string(Gpr::Rsi, Width::W32, segment(instruction)),
        OpKind::NearBranch64 => Some(Operand::Target(instruction.near_branch64())),
        _ => immediate(instruction, index, mnemonic).map(Operand::Imm),
    }
}

/// @brief Translates an immediate.
///
/// @param instruction A valid instruction.
///
/// @param index Index of the operand.
///
/// @param mnemonic The operation, which decides whether the value has a sign.
///
/// @return The value extended to 64 bits, or `None` if the operand is not an
/// immediate.
fn immediate(instruction: &Instruction, index: u32, mnemonic: Mnemonic) -> Option<i64> {
    let unsigned = matches!(
        mnemonic,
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
            | Mnemonic::Shufps
    );
    Some(match instruction.op_kind(index) {
        OpKind::Immediate8 if unsigned => i64::from(instruction.immediate8()),
        OpKind::Immediate16 if unsigned => i64::from(instruction.immediate16()),
        OpKind::Immediate8 => i64::from(instruction.immediate8().cast_signed()),
        OpKind::Immediate16 => i64::from(instruction.immediate16().cast_signed()),
        OpKind::Immediate32 => i64::from(instruction.immediate32().cast_signed()),
        OpKind::Immediate64 => instruction.immediate64().cast_signed(),
        OpKind::Immediate8to16 => i64::from(instruction.immediate8to16()),
        OpKind::Immediate8to32 => i64::from(instruction.immediate8to32()),
        OpKind::Immediate8to64 => instruction.immediate8to64(),
        OpKind::Immediate32to64 => instruction.immediate32to64(),
        _ => return None,
    })
}

/// @brief Translates the memory operand that a ModRM byte or an absolute address
/// encodes.
///
/// @param instruction An instruction that has one.
///
/// @return The operand, or `None` if it cannot be expressed.
fn memory(instruction: &Instruction) -> Option<Mem> {
    let base = instruction.memory_base();
    let index = instruction.memory_index();
    // iced-x86 already gives the address and not the distance for these two.
    let relative = matches!(base, Register::RIP | Register::EIP);
    let optional = |name| match name {
        Register::None => Some(None),
        name => general(name).map(Some),
    };
    let base_register = if relative { None } else { optional(base)? };
    let index_register = optional(index)?;

    let address_width = match (base_register.or(index_register), base) {
        (Some(reg), _) => reg.width(),
        (None, Register::EIP) => Width::W32,
        // Without registers, the size of the displacement is that of the address.
        (None, _) if instruction.memory_displ_size() == 4 => Width::W32,
        (None, _) => Width::W64,
    };
    let displacement = instruction.memory_displacement64();
    let [a, b, c, d, ..] = displacement.to_le_bytes();
    Some(Mem {
        segment: segment(instruction),
        base: base_register.map(Reg::gpr),
        index: index_register.map(Reg::gpr),
        scale: match (index_register, instruction.memory_index_scale()) {
            (None, _) | (_, 1) => Scale::One,
            (_, 2) => Scale::Two,
            (_, 4) => Scale::Four,
            _ => Scale::Eight,
        },
        address_width,
        width: access_width(instruction)?,
        displacement: match address_width {
            Width::W32 => i64::from(i32::from_le_bytes([a, b, c, d])),
            _ => displacement.cast_signed(),
        },
    })
}

/// @brief Finds the segment whose base takes part in an address.
///
/// @param instruction A valid instruction.
///
/// @return `None` without a prefix, and also with one for ES, CS, SS or DS, whose
/// base is zero in 64-bit mode.
fn segment(instruction: &Instruction) -> Option<Segment> {
    match instruction.segment_prefix() {
        Register::FS => Some(Segment::Fs),
        Register::GS => Some(Segment::Gs),
        _ => None,
    }
}

/// @brief Finds how many bytes a memory operand accesses.
///
/// @param instruction An instruction with a memory operand.
///
/// @return The size, or `None` if no register is that wide or the bytes are not
/// something that a register holds, such as a far pointer.
fn access_width(instruction: &Instruction) -> Option<Width> {
    Some(match instruction.memory_size() {
        MemorySize::UInt8 | MemorySize::Int8 => Width::W8,
        MemorySize::UInt16 | MemorySize::Int16 => Width::W16,
        MemorySize::UInt32 | MemorySize::Int32 => Width::W32,
        MemorySize::UInt64 | MemorySize::Int64 | MemorySize::QwordOffset => Width::W64,
        // `lea` accesses nothing, and its operand takes the size of the result.
        MemorySize::Unknown if instruction.mnemonic() == Iced::Lea => {
            general(instruction.op0_register())?.width()
        }
        // The elements of a vector are up to the operation.
        size if vector(instruction.code()).is_some() => match size.size() {
            4 => Width::W32,
            8 => Width::W64,
            16 => Width::W128,
            _ => return None,
        },
        _ => return None,
    })
}

/// @brief Translates a vector register.
///
/// @param register The register.
///
/// @return The register, or `None` if it is not one of the 16 of SSE.
fn xmm(register: Register) -> Option<Xmm> {
    if !register.is_xmm() {
        return None;
    }
    Xmm::new(u8::try_from(register.number()).ok()?)
}

/// @brief Translates a general-purpose register.
///
/// @param register The register.
///
/// @return The register and the part of it, or `None` if it is not a
/// general-purpose one.
fn general(register: Register) -> Option<Reg> {
    use Register as R;
    let gpr = match register {
        R::AH => return Reg::high_byte(Gpr::Rax),
        R::CH => return Reg::high_byte(Gpr::Rcx),
        R::DH => return Reg::high_byte(Gpr::Rdx),
        R::BH => return Reg::high_byte(Gpr::Rbx),
        R::AL | R::AX | R::EAX | R::RAX => Gpr::Rax,
        R::CL | R::CX | R::ECX | R::RCX => Gpr::Rcx,
        R::DL | R::DX | R::EDX | R::RDX => Gpr::Rdx,
        R::BL | R::BX | R::EBX | R::RBX => Gpr::Rbx,
        R::SPL | R::SP | R::ESP | R::RSP => Gpr::Rsp,
        R::BPL | R::BP | R::EBP | R::RBP => Gpr::Rbp,
        R::SIL | R::SI | R::ESI | R::RSI => Gpr::Rsi,
        R::DIL | R::DI | R::EDI | R::RDI => Gpr::Rdi,
        R::R8L | R::R8W | R::R8D | R::R8 => Gpr::R8,
        R::R9L | R::R9W | R::R9D | R::R9 => Gpr::R9,
        R::R10L | R::R10W | R::R10D | R::R10 => Gpr::R10,
        R::R11L | R::R11W | R::R11D | R::R11 => Gpr::R11,
        R::R12L | R::R12W | R::R12D | R::R12 => Gpr::R12,
        R::R13L | R::R13W | R::R13D | R::R13 => Gpr::R13,
        R::R14L | R::R14W | R::R14D | R::R14 => Gpr::R14,
        R::R15L | R::R15W | R::R15D | R::R15 => Gpr::R15,
        _ => return None,
    };
    // The enum of iced-x86 has the registers in the order of their size.
    let width = match register {
        name if name <= R::R15L => Width::W8,
        name if name <= R::R15W => Width::W16,
        name if name <= R::R15D => Width::W32,
        _ => Width::W64,
    };
    Some(Reg::new(gpr, width))
}
