/*
 * @file properties.rs
 * @brief What holds for every input of a decoder.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief What holds for every input of a decoder.
//!
//! The module only names types of `tailjump-core`, so that any decoder and the
//! fuzz target can use it.

use tailjump_core::inst::{DecodeError, Decoder, Gpr, Inst, Mem, Mnemonic, Operand, Repeat, Width};

/// @brief Largest size of an instruction.
const LONGEST: usize = Inst::MAX_LENGTH as usize;

/// @brief Decodes some bytes and asserts everything that can be said about the
/// result without knowing what they mean.
///
/// @param decoder The decoder.
///
/// @param bytes The bytes.
///
/// @param ip Address of the first one.
pub fn check<D: Decoder>(decoder: &D, bytes: &[u8], ip: u64) {
    let result = decoder.decode(bytes, ip);
    // A copy at another address, so that the answer depends on the bytes only.
    let copy = bytes.to_vec();
    assert_eq!(result, decoder.decode(&copy, ip));

    match &result {
        Ok(inst) => {
            check_shape(inst);
            check_length(decoder, bytes, ip, &result, inst.length());
            check_moved(decoder, bytes, ip, inst);
        }
        Err(
            DecodeError::Unsupported { length, mnemonic }
            | DecodeError::Absent { length, mnemonic },
        ) => {
            assert_ne!(mnemonic, "");
            assert!(mnemonic.chars().all(|c| c == ' ' || c.is_ascii_graphic()));
            check_length(decoder, bytes, ip, &result, *length);
        }
        Err(DecodeError::Invalid) => {
            for filler in [0x00, 0x90, 0xff] {
                let longer = [bytes, &[filler; LONGEST]].concat();
                assert_eq!(decoder.decode(&longer, ip), result, "{bytes:02x?} went on");
            }
        }
        Err(DecodeError::NeedMoreBytes) => {
            assert!(bytes.len() < LONGEST, "{bytes:02x?} is long enough");
            check_prefixes(decoder, bytes, ip);
        }
    }
}

/// @brief Asserts that an instruction is exactly as long as reported: the bytes
/// after it change nothing, and without its last byte it is incomplete.
///
/// @param decoder The decoder.
///
/// @param bytes The bytes that were decoded.
///
/// @param ip Address of the first one.
///
/// @param result What was returned for them.
///
/// @param length The length reported.
fn check_length<D: Decoder>(
    decoder: &D,
    bytes: &[u8],
    ip: u64,
    result: &Result<Inst, DecodeError>,
    length: u8,
) {
    let length = usize::from(length);
    assert!((1..=LONGEST.min(bytes.len())).contains(&length));
    let exact = &bytes[..length];
    assert_eq!(decoder.decode(exact, ip), *result, "{exact:02x?} alone");
    for filler in [0x00, 0xff] {
        let longer = [exact, &[filler; LONGEST]].concat();
        assert_eq!(
            decoder.decode(&longer, ip),
            *result,
            "{exact:02x?} with more"
        );
    }
    check_prefixes(decoder, exact, ip);
}

/// @brief Asserts that everything shorter than some bytes is incomplete.
///
/// @param decoder The decoder.
///
/// @param bytes An instruction, or the beginning of one.
///
/// @param ip Address of the first byte.
fn check_prefixes<D: Decoder>(decoder: &D, bytes: &[u8], ip: u64) {
    for length in 0..bytes.len() {
        assert_eq!(
            decoder.decode(&bytes[..length], ip),
            Err(DecodeError::NeedMoreBytes),
            "the first {length} of {bytes:02x?}"
        );
    }
}

/// @brief Asserts that at another address only the operands that depend on it
/// change, and by the distance between both.
///
/// @param decoder The decoder.
///
/// @param bytes The bytes that were decoded.
///
/// @param ip Address of the first one.
///
/// @param inst What was returned for them.
fn check_moved<D: Decoder>(decoder: &D, bytes: &[u8], ip: u64, inst: &Inst) {
    const DISTANCE: u64 = 0x1_2345_6789;
    let moved = decoder
        .decode(bytes, ip.wrapping_add(DISTANCE))
        .expect("the bytes are the same");
    let expected: Vec<Operand> = inst
        .operands()
        .iter()
        .zip(moved.operands())
        .map(|(old, new)| match *old {
            Operand::Target(target) => Operand::Target(target.wrapping_add(DISTANCE)),
            // Without registers it is a fixed address or a relative one, and
            // the operand does not say which.
            Operand::Mem(mem) if mem.base.is_none() && mem.index.is_none() && old != new => {
                let address = mem.displacement.wrapping_add_unsigned(DISTANCE);
                Operand::Mem(Mem {
                    displacement: extend(address, mem.address_width),
                    ..mem
                })
            }
            other => other,
        })
        .collect();
    let expected = Inst::new(inst.mnemonic(), inst.width(), inst.length(), &expected)
        .expect("as many operands")
        .with_repeat(inst.repeat())
        .with_lock(inst.lock());
    assert_eq!(moved, expected);
}

/// @brief Sign-extends the low part of a value.
///
/// @param value The value.
///
/// @param width Size of the part.
///
/// @return The extended value.
fn extend(value: i64, width: Width) -> i64 {
    let unused = 64 - 8 * u32::from(width.bytes());
    value << unused >> unused
}

/// @brief Asserts that the prefixes are where they mean something, and that the
/// memory operands are well formed.
///
/// @param inst An instruction.
fn check_prefixes_and_memory(inst: &Inst) {
    let string = matches!(
        inst.mnemonic(),
        Mnemonic::Cmps | Mnemonic::Lods | Mnemonic::Movs | Mnemonic::Scas | Mnemonic::Stos
    );
    assert!(string || inst.repeat() == Repeat::Once, "{inst:?}");
    if inst.lock() {
        assert!(matches!(inst.operands(), [Operand::Mem(_), ..]), "{inst:?}");
    }
    let mut memory = 0;
    for operand in inst.operands() {
        if let Operand::Mem(mem) = operand {
            check_memory(mem);
            memory += 1;
        }
    }
    let two = matches!(inst.mnemonic(), Mnemonic::Cmps | Mnemonic::Movs);
    assert!(memory <= 1 || two, "{inst:?}");
}

/// @brief Asserts that the operands are those that the documentation of the
/// mnemonic promises, with sizes that fit together.
///
/// @param inst An instruction.
pub fn check_shape(inst: &Inst) {
    check_prefixes_and_memory(inst);
    let width = inst.width();
    let fits = match inst.mnemonic() {
        Mnemonic::Adc
        | Mnemonic::Add
        | Mnemonic::And
        | Mnemonic::Cmp
        | Mnemonic::Mov
        | Mnemonic::Or
        | Mnemonic::Sbb
        | Mnemonic::Sub
        | Mnemonic::Test
        | Mnemonic::Xor => {
            matches!(inst.operands(), [to, from] if place(to, width) && value(from, width))
        }
        Mnemonic::Dec
        | Mnemonic::Div
        | Mnemonic::Idiv
        | Mnemonic::Inc
        | Mnemonic::Mul
        | Mnemonic::Neg
        | Mnemonic::Not => {
            matches!(inst.operands(), [to] if place(to, width))
        }
        Mnemonic::Pop => stack(width) && matches!(inst.operands(), [to] if place(to, width)),
        Mnemonic::Push => stack(width) && matches!(inst.operands(), [from] if value(from, width)),
        Mnemonic::Bswap => {
            width > Width::W8 && matches!(inst.operands(), [to] if register(to, width))
        }
        Mnemonic::Imul => match inst.operands() {
            [from] => place(from, width),
            [to, from] => width > Width::W8 && register(to, width) && place(from, width),
            [to, from, by] => {
                width > Width::W8
                    && register(to, width)
                    && place(from, width)
                    && constant(by, width)
            }
            _ => false,
        },
        Mnemonic::Rol | Mnemonic::Ror | Mnemonic::Sar | Mnemonic::Shl | Mnemonic::Shr => {
            matches!(inst.operands(), [to, by] if place(to, width) && count(by))
        }
        Mnemonic::Shld | Mnemonic::Shrd => {
            width > Width::W8
                && matches!(inst.operands(), [to, fill, by]
                    if place(to, width) && register(fill, width) && count(by))
        }
        Mnemonic::Bt | Mnemonic::Btr | Mnemonic::Bts => {
            width > Width::W8
                && matches!(inst.operands(), [base, number]
                    if place(base, width) && (byte(number) || register(number, width)))
        }
        Mnemonic::Cmpxchg | Mnemonic::Xadd | Mnemonic::Xchg => {
            matches!(inst.operands(), [to, from] if place(to, width) && register(from, width))
        }
        Mnemonic::Movzx | Mnemonic::Movsx => match inst.operands() {
            [to, from] => {
                let narrow = Width::ALL.into_iter().find(|size| place(from, *size));
                width > Width::W8 && register(to, width) && narrow.is_some_and(|size| size <= width)
            }
            _ => false,
        },
        Mnemonic::Bsf | Mnemonic::Bsr | Mnemonic::Cmovcc(_) => {
            width > Width::W8
                && matches!(inst.operands(), [to, from] if register(to, width) && place(from, width))
        }
        Mnemonic::Lea => {
            width > Width::W8
                && matches!(inst.operands(), [to, from @ Operand::Mem(_)]
                    if register(to, width) && place(from, width))
        }
        Mnemonic::Setcc(_) => {
            width == Width::W8 && matches!(inst.operands(), [to] if place(to, width))
        }
        Mnemonic::Jcc(_) | Mnemonic::Loop => {
            width == Width::W64 && matches!(inst.operands(), [Operand::Target(_)])
        }
        Mnemonic::Call | Mnemonic::Jmp => {
            width == Width::W64
                && match inst.operands() {
                    [Operand::Target(_)] => true,
                    [to] => place(to, width),
                    _ => false,
                }
        }
        Mnemonic::Ret => {
            width == Width::W64
                && match inst.operands() {
                    [] => true,
                    [Operand::Imm(count)] => (0..0x1_0000).contains(count),
                    _ => false,
                }
        }
        _ => fits_without_choice(inst) || fits_a_vector(inst),
    };
    assert!(fits, "{inst:?}");
}

/// @brief Tells whether the operands are right for an instruction that has no
/// choice of them: the string instructions, and those without any.
///
/// @param inst An instruction.
///
/// @return Whether they are. It is `false` for the other instructions.
fn fits_without_choice(inst: &Inst) -> bool {
    let width = inst.width();
    match inst.mnemonic() {
        Mnemonic::Movs => {
            matches!(inst.operands(), [to, from]
                if element(to, Gpr::Rdi, width) && element(from, Gpr::Rsi, width))
        }
        Mnemonic::Cmps => {
            matches!(inst.operands(), [left, right]
                if element(left, Gpr::Rsi, width) && element(right, Gpr::Rdi, width))
        }
        Mnemonic::Stos => {
            matches!(inst.operands(), [to, from]
                if element(to, Gpr::Rdi, width) && accumulator(from, width))
        }
        Mnemonic::Lods => {
            matches!(inst.operands(), [to, from]
                if accumulator(to, width) && element(from, Gpr::Rsi, width))
        }
        Mnemonic::Scas => {
            matches!(inst.operands(), [left, from]
                if accumulator(left, width) && element(from, Gpr::Rdi, width))
        }
        Mnemonic::Cdqe | Mnemonic::Cqo => width > Width::W8 && inst.operands().is_empty(),
        Mnemonic::Leave => stack(width) && inst.operands().is_empty(),
        Mnemonic::Cld
        | Mnemonic::Cpuid
        | Mnemonic::Endbr64
        | Mnemonic::Hlt
        | Mnemonic::Int3
        | Mnemonic::Lfence
        | Mnemonic::Mfence
        | Mnemonic::Nop
        | Mnemonic::Rdtsc
        | Mnemonic::Sfence
        | Mnemonic::Std
        | Mnemonic::Syscall
        | Mnemonic::Ud2 => width == Width::W64 && inst.operands().is_empty(),
        _ => false,
    }
}

/// @brief Tells whether the operands are right for an instruction with vector
/// registers.
///
/// @param inst An instruction.
///
/// @return Whether they are. It is `false` for the other instructions.
fn fits_a_vector(inst: &Inst) -> bool {
    let width = inst.width();
    let vector = |operand: &Operand| matches!(operand, Operand::Xmm(_));
    let memory = |operand: &Operand| matches!(operand, Operand::Mem(mem) if mem.width == width);
    let source = |operand: &Operand| vector(operand) || memory(operand);
    let whole = width == Width::W128;
    match inst.mnemonic() {
        Mnemonic::Movdqa | Mnemonic::Movdqu => {
            whole
                && matches!(inst.operands(), [to, from]
                    if vector(to) && source(from) || memory(to) && vector(from))
        }
        Mnemonic::Movd => {
            matches!(width, Width::W32 | Width::W64)
                && matches!(inst.operands(), [to, from]
                    if vector(to) && (place(from, width) || vector(from))
                        || place(to, width) && vector(from))
        }
        Mnemonic::Cvtsi2ss => {
            let integer = |from| place(from, Width::W32) || place(from, Width::W64);
            matches!(width, Width::W32 | Width::W64)
                && matches!(inst.operands(), [to, from] if vector(to) && integer(from))
        }
        Mnemonic::Divss | Mnemonic::Ucomiss => {
            matches!(width, Width::W32 | Width::W64)
                && matches!(inst.operands(), [to, from] if vector(to) && source(from))
        }
        Mnemonic::Movss => {
            matches!(width, Width::W32 | Width::W64)
                && matches!(inst.operands(), [to, from]
                    if vector(to) && source(from) || memory(to) && vector(from))
        }
        Mnemonic::Movhps | Mnemonic::Movlps => {
            width == Width::W64
                && matches!(inst.operands(), [to, from]
                    if vector(to) && memory(from) || memory(to) && vector(from))
        }
        Mnemonic::Pmovmskb => {
            whole
                && matches!(inst.operands(), [to, from]
                    if (register(to, Width::W32) || register(to, Width::W64)) && vector(from))
        }
        Mnemonic::Pshufd | Mnemonic::Shufps => {
            whole
                && matches!(inst.operands(), [to, from, order]
                    if vector(to) && source(from) && byte(order))
        }
        Mnemonic::Pslld | Mnemonic::Psrld => {
            whole
                && matches!(inst.operands(), [to, by]
                    if vector(to) && (source(by) || byte(by)))
        }
        Mnemonic::Pslldq | Mnemonic::Psrldq => {
            whole && matches!(inst.operands(), [to, by] if vector(to) && byte(by))
        }
        Mnemonic::Paddd
        | Mnemonic::Pand
        | Mnemonic::Pcmpeqb
        | Mnemonic::Pcmpeqd
        | Mnemonic::Por
        | Mnemonic::Psubb
        | Mnemonic::Punpckhbw
        | Mnemonic::Punpckhdq
        | Mnemonic::Punpckhwd
        | Mnemonic::Punpcklbw
        | Mnemonic::Punpckldq
        | Mnemonic::Punpcklqdq
        | Mnemonic::Punpcklwd
        | Mnemonic::Pxor => {
            whole && matches!(inst.operands(), [to, from] if vector(to) && source(from))
        }
        _ => false,
    }
}

/// @brief Asserts that a memory operand is in its only form.
///
/// @param mem The operand.
fn check_memory(mem: &Mem) {
    assert!(mem.address_width >= Width::W32, "{mem:?}");
    assert_ne!(mem.index, Some(Gpr::Rsp));
    assert!(mem.index.is_some() || mem.scale.factor() == 1, "{mem:?}");
    assert_eq!(
        mem.displacement,
        extend(mem.displacement, mem.address_width)
    );
    if mem.base.is_some() || mem.index.is_some() {
        assert!(i32::try_from(mem.displacement).is_ok(), "{mem:?}");
    }
}

/// @brief Tells whether a width is one that `push` and `pop` have.
///
/// @param width The width.
///
/// @return Whether it is 16 or 64 bits.
fn stack(width: Width) -> bool {
    matches!(width, Width::W16 | Width::W64)
}

/// @brief Tells whether an operand is a register of a size.
///
/// @param operand The operand.
///
/// @param width The size.
///
/// @return Whether it is.
fn register(operand: &Operand, width: Width) -> bool {
    matches!(operand, Operand::Reg(reg) if reg.width() == width)
}

/// @brief Tells whether an operand is the accumulator.
///
/// @param operand The operand.
///
/// @param width Its size.
///
/// @return Whether it is, and not AH.
fn accumulator(operand: &Operand, width: Width) -> bool {
    *operand == Operand::Reg(tailjump_core::inst::Reg::new(Gpr::Rax, width))
}

/// @brief Tells whether an operand is a register or memory of a size.
///
/// @param operand The operand.
///
/// @param width The size.
///
/// @return Whether it is.
fn place(operand: &Operand, width: Width) -> bool {
    register(operand, width) || matches!(operand, Operand::Mem(mem) if mem.width == width)
}

/// @brief Tells whether an operand is a constant extended from a size.
///
/// @param operand The operand.
///
/// @param width The size.
///
/// @return Whether it is.
fn constant(operand: &Operand, width: Width) -> bool {
    matches!(operand, Operand::Imm(value) if extend(*value, width) == *value)
}

/// @brief Tells whether an operand is a constant without sign of one byte.
///
/// @param operand The operand.
///
/// @return Whether it is.
fn byte(operand: &Operand) -> bool {
    matches!(operand, Operand::Imm(value) if (0..256).contains(value))
}

/// @brief Tells whether an operand is the count of a shift.
///
/// @param operand The operand.
///
/// @return Whether it is a constant of one byte or CL.
fn count(operand: &Operand) -> bool {
    byte(operand) || *operand == Operand::Reg(tailjump_core::inst::Reg::new(Gpr::Rcx, Width::W8))
}

/// @brief Tells whether an operand can be read with a size.
///
/// @param operand The operand.
///
/// @param width The size.
///
/// @return Whether it is a register, memory or a constant of that size.
fn value(operand: &Operand, width: Width) -> bool {
    place(operand, width) || constant(operand, width)
}

/// @brief Tells whether an operand is an element of a string.
///
/// @param operand The operand.
///
/// @param pointer The register that points to it.
///
/// @param width Its size.
///
/// @return Whether it is memory at that register and nothing is added, and ES
/// is not replaced for the destination.
fn element(operand: &Operand, pointer: Gpr, width: Width) -> bool {
    matches!(operand, Operand::Mem(mem)
        if mem.base == Some(pointer)
            && mem.index.is_none()
            && mem.displacement == 0
            && mem.width == width
            && (pointer == Gpr::Rsi || mem.segment.is_none()))
}
