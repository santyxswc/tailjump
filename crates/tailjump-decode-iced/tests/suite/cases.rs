/*
 * @file cases.rs
 * @brief Encodings written by hand and what they mean.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Encodings written by hand and what they mean.
//!
//! They come from the opcode tables of the Intel manual, volume 2, and not from
//! a decoder. The module only names types of `tailjump-core`.

use tailjump_core::inst::Gpr::{R8, R9, R12, R13, R15, Rax, Rbp, Rbx, Rcx, Rdi, Rdx, Rsi, Rsp};
use tailjump_core::inst::Width::{W8, W16, W32, W64, W128};
use tailjump_core::inst::{
    Condition, Gpr, Inst, Mem, Mnemonic, Operand, Reg, Repeat, Scale, Segment, Width, Xmm,
};

/// @brief Address at which every case is decoded.
pub const IP: u64 = 0x40_1000;

/// @brief An encoding and the instruction it stands for.
pub type Case = (Vec<u8>, Inst);

/// @brief Parses bytes in hexadecimal.
///
/// @param text Pairs of digits, separated by spaces.
///
/// @return The bytes.
fn hex(text: &str) -> Vec<u8> {
    text.split_whitespace()
        .map(|byte| u8::from_str_radix(byte, 16).expect("hexadecimal"))
        .collect()
}

/// @brief A case without `rep` and `lock`.
///
/// @param text The encoding.
///
/// @param mnemonic The operation.
///
/// @param width The operand size.
///
/// @param operands The operands.
///
/// @return The case.
fn case(text: &str, mnemonic: Mnemonic, width: Width, operands: &[Operand]) -> Case {
    let bytes = hex(text);
    let length = u8::try_from(bytes.len()).expect("at most 15");
    let inst = Inst::new(mnemonic, width, length, operands).expect("a valid description");
    (bytes, inst)
}

/// @brief A register operand.
///
/// @param gpr The register.
///
/// @param width Its size.
///
/// @return The operand.
fn reg(gpr: Gpr, width: Width) -> Operand {
    Operand::Reg(Reg::new(gpr, width))
}

/// @brief A high-byte register operand.
///
/// @param gpr The register.
///
/// @return The operand.
fn high(gpr: Gpr) -> Operand {
    Operand::Reg(Reg::high_byte(gpr).expect("one of the first four"))
}

/// @brief Memory at a register.
///
/// @param base The register.
///
/// @param width Size of the access.
///
/// @return The operand, to be completed with `..`.
fn at(base: Gpr, width: Width) -> Mem {
    Mem {
        base: Some(base),
        ..Mem::absolute(0, width)
    }
}

/// @brief Every supported instruction, in each operand form and width.
///
/// @return The cases.
pub fn supported() -> Vec<Case> {
    let mut cases = Vec::new();
    arithmetic(&mut cases);
    test(&mut cases);
    one_operand(&mut cases);
    shifts(&mut cases);
    multiplication(&mut cases);
    division(&mut cases);
    bits(&mut cases);
    double_shifts(&mut cases);
    moves(&mut cases);
    moves_by_width(&mut cases);
    conditional(&mut cases);
    stack_and_branches(&mut cases);
    strings(&mut cases);
    no_operands(&mut cases);
    addresses(&mut cases);
    prefixes(&mut cases);
    exchanges(&mut cases);
    vector_moves(&mut cases);
    vectors(&mut cases);
    scalars(&mut cases);
    ignored(&mut cases);
    cases
}

/// @brief The eight operations that share their encodings.
///
/// @param cases Receives the cases.
fn arithmetic(cases: &mut Vec<Case>) {
    let group = [
        Mnemonic::Add,
        Mnemonic::Or,
        Mnemonic::Adc,
        Mnemonic::Sbb,
        Mnemonic::And,
        Mnemonic::Sub,
        Mnemonic::Xor,
        Mnemonic::Cmp,
    ];
    for (row, name) in (0_u8..).zip(group) {
        let op = 8 * row;
        // ModRM with that number in its middle field: ecx, and [rbx+8].
        let (direct, memory) = (0xc1 + op, 0x43 + op);
        let mut add = |text: String, width, operands: &[Operand]| {
            cases.push(case(&text, name, width, operands));
        };
        let mem = |width| {
            Operand::Mem(Mem {
                displacement: 8,
                ..at(Rbx, width)
            })
        };
        // The register is written second, so these are r/m, r.
        add(format!("{op:02x} d1"), W8, &[reg(Rcx, W8), reg(Rdx, W8)]);
        add(format!("{op:02x} 53 08"), W8, &[mem(W8), reg(Rdx, W8)]);
        for (prefix, width) in [("66 ", W16), ("", W32), ("48 ", W64)] {
            let (to, from) = (reg(Rcx, width), reg(Rdx, width));
            add(format!("{prefix}{:02x} d1", op + 1), width, &[to, from]);
            add(
                format!("{prefix}{:02x} 53 08", op + 1),
                width,
                &[mem(width), from],
            );
            add(format!("{prefix}{:02x} ca", op + 3), width, &[to, from]);
            add(
                format!("{prefix}{:02x} 4b 08", op + 3),
                width,
                &[to, mem(width)],
            );
            // An immediate of one byte is sign-extended.
            add(
                format!("{prefix}83 {direct:02x} fe"),
                width,
                &[to, Operand::Imm(-2)],
            );
            add(
                format!("{prefix}83 {memory:02x} 08 7f"),
                width,
                &[mem(width), Operand::Imm(127)],
            );
        }
        add(
            format!("{:02x} ca", op + 2),
            W8,
            &[reg(Rcx, W8), reg(Rdx, W8)],
        );
        add(
            format!("{:02x} 80", op + 4),
            W8,
            &[reg(Rax, W8), Operand::Imm(-128)],
        );
        add(
            format!("80 {direct:02x} 80"),
            W8,
            &[reg(Rcx, W8), Operand::Imm(-128)],
        );
        add(
            format!("66 {:02x} 00 80", op + 5),
            W16,
            &[reg(Rax, W16), Operand::Imm(-0x8000)],
        );
        add(
            format!("66 81 {direct:02x} 34 12"),
            W16,
            &[reg(Rcx, W16), Operand::Imm(0x1234)],
        );
        for (prefix, width) in [("", W32), ("48 ", W64)] {
            add(
                format!("{prefix}{:02x} 00 00 00 80", op + 5),
                width,
                &[reg(Rax, width), Operand::Imm(-0x8000_0000)],
            );
            add(
                format!("{prefix}81 {memory:02x} 08 78 56 34 12"),
                width,
                &[mem(width), Operand::Imm(0x1234_5678)],
            );
        }
    }
}

/// @brief `test`, which only has some of the forms.
///
/// @param cases Receives the cases.
fn test(cases: &mut Vec<Case>) {
    let test = Mnemonic::Test;
    let ones = Operand::Imm(-1);
    cases.extend([
        case("84 d1", test, W8, &[reg(Rcx, W8), reg(Rdx, W8)]),
        case("66 85 d1", test, W16, &[reg(Rcx, W16), reg(Rdx, W16)]),
        case("85 d1", test, W32, &[reg(Rcx, W32), reg(Rdx, W32)]),
        case("48 85 d1", test, W64, &[reg(Rcx, W64), reg(Rdx, W64)]),
        case("a8 ff", test, W8, &[reg(Rax, W8), ones]),
        case("66 a9 ff ff", test, W16, &[reg(Rax, W16), ones]),
        case("a9 ff ff ff ff", test, W32, &[reg(Rax, W32), ones]),
        case("48 a9 ff ff ff ff", test, W64, &[reg(Rax, W64), ones]),
        case("f6 c1 ff", test, W8, &[reg(Rcx, W8), ones]),
        case(
            "f7 03 01 00 00 00",
            test,
            W32,
            &[Operand::Mem(at(Rbx, W32)), Operand::Imm(1)],
        ),
        // The number 1 in the middle field is an undocumented copy of 0.
        case("f6 c9 ff", test, W8, &[reg(Rcx, W8), ones]),
    ]);
}

/// @brief `inc`, `dec`, `not`, `neg` and `bswap`.
///
/// @param cases Receives the cases.
fn one_operand(cases: &mut Vec<Case>) {
    let group = [
        (Mnemonic::Inc, 0xfe_u8, 0_u8),
        (Mnemonic::Dec, 0xfe, 1),
        (Mnemonic::Not, 0xf6, 2),
        (Mnemonic::Neg, 0xf6, 3),
    ];
    for (name, op, number) in group {
        let (direct, memory) = (0xc1 + 8 * number, 0x03 + 8 * number);
        let mut add = |prefix: &str, op: u8, width| {
            let (register, memory) = (
                format!("{prefix}{op:02x} {direct:02x}"),
                format!("{prefix}{op:02x} {memory:02x}"),
            );
            cases.push(case(&register, name, width, &[reg(Rcx, width)]));
            cases.push(case(&memory, name, width, &[Operand::Mem(at(Rbx, width))]));
        };
        add("", op, W8);
        add("66 ", op + 1, W16);
        add("", op + 1, W32);
        add("48 ", op + 1, W64);
    }
    cases.extend([
        case("0f c9", Mnemonic::Bswap, W32, &[reg(Rcx, W32)]),
        case("48 0f c9", Mnemonic::Bswap, W64, &[reg(Rcx, W64)]),
        case("49 0f c9", Mnemonic::Bswap, W64, &[reg(R9, W64)]),
        case("66 0f c9", Mnemonic::Bswap, W16, &[reg(Rcx, W16)]),
    ]);
}

/// @brief `shl`, `shr` and `sar`. The count is not signed and not masked.
///
/// @param cases Receives the cases.
fn shifts(cases: &mut Vec<Case>) {
    let group = [
        (Mnemonic::Shl, 4_u8),
        (Mnemonic::Shr, 5),
        // An undocumented copy of `shl`.
        (Mnemonic::Shl, 6),
        (Mnemonic::Sar, 7),
    ];
    for (name, number) in group {
        let (direct, memory) = (0xc2 + 8 * number, 0x03 + 8 * number);
        for (prefix, step, width) in [
            ("", 0_u8, W8),
            ("66 ", 1, W16),
            ("", 1, W32),
            ("48 ", 1, W64),
        ] {
            let (to, mem) = (reg(Rdx, width), Operand::Mem(at(Rbx, width)));
            let (by_byte, by_one, by_cl) = (0xc0 + step, 0xd0 + step, 0xd2 + step);
            let mut add = |text: String, operands: &[Operand]| {
                cases.push(case(&format!("{prefix}{text}"), name, width, operands));
            };
            add(
                format!("{by_byte:02x} {direct:02x} ff"),
                &[to, Operand::Imm(255)],
            );
            add(
                format!("{by_byte:02x} {memory:02x} 03"),
                &[mem, Operand::Imm(3)],
            );
            add(format!("{by_one:02x} {direct:02x}"), &[to, Operand::Imm(1)]);
            add(format!("{by_cl:02x} {direct:02x}"), &[to, reg(Rcx, W8)]);
            add(format!("{by_cl:02x} {memory:02x}"), &[mem, reg(Rcx, W8)]);
        }
    }
}

/// @brief The three forms of `imul`.
///
/// @param cases Receives the cases.
fn multiplication(cases: &mut Vec<Case>) {
    let imul = Mnemonic::Imul;
    cases.push(case("f6 e9", imul, W8, &[reg(Rcx, W8)]));
    for (prefix, width) in [("66 ", W16), ("", W32), ("48 ", W64)] {
        let (to, from) = (reg(Rdx, width), reg(Rcx, width));
        let mem = Operand::Mem(at(Rbx, width));
        let mut add = |text: &str, operands: &[Operand]| {
            cases.push(case(&format!("{prefix}{text}"), imul, width, operands));
        };
        add("f7 e9", &[from]);
        add("f7 2b", &[mem]);
        add("0f af d1", &[to, from]);
        add("0f af 13", &[to, mem]);
        add("6b d1 80", &[to, from, Operand::Imm(-128)]);
        add("6b 13 10", &[to, mem, Operand::Imm(16)]);
    }
    let by = Operand::Imm(-2);
    cases.extend([
        case(
            "66 69 d1 fe ff",
            imul,
            W16,
            &[reg(Rdx, W16), reg(Rcx, W16), by],
        ),
        case(
            "69 d1 fe ff ff ff",
            imul,
            W32,
            &[reg(Rdx, W32), reg(Rcx, W32), by],
        ),
        case(
            "48 69 d1 fe ff ff ff",
            imul,
            W64,
            &[reg(Rdx, W64), reg(Rcx, W64), by],
        ),
    ]);
}

/// @brief `mul` and `div`.
///
/// @param cases Receives the cases.
fn division(cases: &mut Vec<Case>) {
    for (name, direct, memory) in [(Mnemonic::Mul, 0xe1, 0x23), (Mnemonic::Div, 0xf1, 0x33)] {
        for (prefix, op, width) in [
            ("", 0xf6, W8),
            ("66 ", 0xf7, W16),
            ("", 0xf7, W32),
            ("48 ", 0xf7, W64),
        ] {
            let text = |modrm: u8| format!("{prefix}{op:02x} {modrm:02x}");
            let mem = Operand::Mem(at(Rbx, width));
            cases.push(case(&text(direct), name, width, &[reg(Rcx, width)]));
            cases.push(case(&text(memory), name, width, &[mem]));
        }
    }
    cases.push(case("f6 f4", Mnemonic::Div, W8, &[high(Rax)]));
}

/// @brief `bt` and `bsf`. The number of a bit is not signed and not masked.
///
/// @param cases Receives the cases.
fn bits(cases: &mut Vec<Case>) {
    let (bt, bsf) = (Mnemonic::Bt, Mnemonic::Bsf);
    for (prefix, width) in [("66 ", W16), ("", W32), ("48 ", W64)] {
        let (rcx, rdx) = (reg(Rcx, width), reg(Rdx, width));
        let mem = Operand::Mem(at(Rbx, width));
        let mut add = |text: &str, name, operands: &[Operand]| {
            cases.push(case(&format!("{prefix}{text}"), name, width, operands));
        };
        // The register that is written second is the number of the bit.
        add("0f a3 d1", bt, &[rcx, rdx]);
        add("0f a3 13", bt, &[mem, rdx]);
        add("0f ba e1 ff", bt, &[rcx, Operand::Imm(255)]);
        add("0f ba 23 05", bt, &[mem, Operand::Imm(5)]);
        add("0f bc d1", bsf, &[rdx, rcx]);
        add("0f bc 13", bsf, &[rdx, mem]);
    }
}

/// @brief `shld` and `shrd`.
///
/// @param cases Receives the cases.
fn double_shifts(cases: &mut Vec<Case>) {
    for (name, op) in [(Mnemonic::Shld, 0xa4_u8), (Mnemonic::Shrd, 0xac)] {
        for (prefix, width) in [("66 ", W16), ("", W32), ("48 ", W64)] {
            let (to, fill) = (reg(Rcx, width), reg(Rdx, width));
            let (mem, by_cl) = (Operand::Mem(at(Rbx, width)), op + 1);
            let mut add = |text: String, operands: &[Operand]| {
                cases.push(case(&format!("{prefix}{text}"), name, width, operands));
            };
            add(format!("0f {op:02x} d1 ff"), &[to, fill, Operand::Imm(255)]);
            add(format!("0f {op:02x} 13 07"), &[mem, fill, Operand::Imm(7)]);
            add(format!("0f {by_cl:02x} d1"), &[to, fill, reg(Rcx, W8)]);
            add(format!("0f {by_cl:02x} 13"), &[mem, fill, reg(Rcx, W8)]);
        }
    }
}

/// @brief The forms of `mov` with an immediate, an address or a byte.
///
/// @param cases Receives the cases.
fn moves(cases: &mut Vec<Case>) {
    let mov = Mnemonic::Mov;
    let mem = |width| Operand::Mem(at(Rbx, width));
    let fixed = |width| Operand::Mem(Mem::absolute(0xff22_3344_5566_7788, width));
    let address = "88 77 66 55 44 33 22 ff";
    cases.extend([
        case("88 d1", mov, W8, &[reg(Rcx, W8), reg(Rdx, W8)]),
        case("8a ca", mov, W8, &[reg(Rcx, W8), reg(Rdx, W8)]),
        case("88 13", mov, W8, &[mem(W8), reg(Rdx, W8)]),
        case("c6 03 ff", mov, W8, &[mem(W8), Operand::Imm(-1)]),
        case("b1 80", mov, W8, &[reg(Rcx, W8), Operand::Imm(-128)]),
        case("66 b9 ff ff", mov, W16, &[reg(Rcx, W16), Operand::Imm(-1)]),
        case(
            "66 c7 03 34 12",
            mov,
            W16,
            &[mem(W16), Operand::Imm(0x1234)],
        ),
        case(
            "b9 ff ff ff ff",
            mov,
            W32,
            &[reg(Rcx, W32), Operand::Imm(-1)],
        ),
        case("c7 03 01 00 00 00", mov, W32, &[mem(W32), Operand::Imm(1)]),
        case(
            "48 c7 c1 ff ff ff ff",
            mov,
            W64,
            &[reg(Rcx, W64), Operand::Imm(-1)],
        ),
        // movabs: 64 bits of immediate, and 64 bits of address.
        case(
            "48 b9 ff ff ff ff 00 00 00 00",
            mov,
            W64,
            &[reg(Rcx, W64), Operand::Imm(0xffff_ffff)],
        ),
        case(
            "49 b8 00 00 00 00 00 00 00 80",
            mov,
            W64,
            &[reg(R8, W64), Operand::Imm(i64::MIN)],
        ),
        case(
            &format!("a0 {address}"),
            mov,
            W8,
            &[reg(Rax, W8), fixed(W8)],
        ),
        case(
            &format!("66 a1 {address}"),
            mov,
            W16,
            &[reg(Rax, W16), fixed(W16)],
        ),
        case(
            &format!("a1 {address}"),
            mov,
            W32,
            &[reg(Rax, W32), fixed(W32)],
        ),
        case(
            &format!("48 a1 {address}"),
            mov,
            W64,
            &[reg(Rax, W64), fixed(W64)],
        ),
        case(
            &format!("a2 {address}"),
            mov,
            W8,
            &[fixed(W8), reg(Rax, W8)],
        ),
        case(
            &format!("48 a3 {address}"),
            mov,
            W64,
            &[fixed(W64), reg(Rax, W64)],
        ),
        // The high bytes, and what the same numbers mean with a REX prefix.
        case("88 e7", mov, W8, &[high(Rbx), high(Rax)]),
        case("88 ee", mov, W8, &[high(Rdx), high(Rcx)]),
        case("40 88 e7", mov, W8, &[reg(Rdi, W8), reg(Rsp, W8)]),
        case("40 88 ee", mov, W8, &[reg(Rsi, W8), reg(Rbp, W8)]),
        case("45 88 c7", mov, W8, &[reg(R15, W8), reg(R8, W8)]),
    ]);
}

/// @brief `movzx`, `movsx`, `lea` and `xchg`, and the common forms of `mov`.
///
/// @param cases Receives the cases.
fn moves_by_width(cases: &mut Vec<Case>) {
    let mov = Mnemonic::Mov;
    let mem = |width| Operand::Mem(at(Rbx, width));
    for (prefix, width) in [("66 ", W16), ("", W32), ("48 ", W64)] {
        let (to, from) = (reg(Rcx, width), reg(Rdx, width));
        let mut add = |text: &str, name, operands: &[Operand]| {
            cases.push(case(&format!("{prefix}{text}"), name, width, operands));
        };
        add("89 d1", mov, &[to, from]);
        add("8b ca", mov, &[to, from]);
        add("89 13", mov, &[mem(width), from]);
        add("8b 0b", mov, &[to, mem(width)]);
        add("0f b6 ca", Mnemonic::Movzx, &[to, reg(Rdx, W8)]);
        add("0f b6 0b", Mnemonic::Movzx, &[to, mem(W8)]);
        add("0f be ca", Mnemonic::Movsx, &[to, reg(Rdx, W8)]);
        add("0f be 0b", Mnemonic::Movsx, &[to, mem(W8)]);
        // The operand of lea has no size of its own.
        add("8d 0b", Mnemonic::Lea, &[to, mem(width)]);
        add("87 d1", Mnemonic::Xchg, &[to, from]);
        add("87 13", Mnemonic::Xchg, &[mem(width), from]);
        add("91", Mnemonic::Xchg, &[to, reg(Rax, width)]);
    }
    let (zero, sign) = (Mnemonic::Movzx, Mnemonic::Movsx);
    cases.extend([
        case("86 d1", Mnemonic::Xchg, W8, &[reg(Rcx, W8), reg(Rdx, W8)]),
        // It clears the upper half of RAX, so it is not `nop`.
        case(
            "87 c0",
            Mnemonic::Xchg,
            W32,
            &[reg(Rax, W32), reg(Rax, W32)],
        ),
        case("41 90", Mnemonic::Xchg, W32, &[reg(R8, W32), reg(Rax, W32)]),
        case("49 90", Mnemonic::Xchg, W64, &[reg(R8, W64), reg(Rax, W64)]),
        // The same register number with and without a REX prefix.
        case("0f be ce", sign, W32, &[reg(Rcx, W32), high(Rdx)]),
        case("48 0f be ce", sign, W64, &[reg(Rcx, W64), reg(Rsi, W8)]),
        case("0f b7 ca", zero, W32, &[reg(Rcx, W32), reg(Rdx, W16)]),
        case("66 0f b7 ca", zero, W16, &[reg(Rcx, W16), reg(Rdx, W16)]),
        case("66 0f bf ca", sign, W16, &[reg(Rcx, W16), reg(Rdx, W16)]),
        case("48 0f b7 0b", zero, W64, &[reg(Rcx, W64), mem(W16)]),
        case("0f bf ca", sign, W32, &[reg(Rcx, W32), reg(Rdx, W16)]),
        case("48 0f bf 0b", sign, W64, &[reg(Rcx, W64), mem(W16)]),
        case("48 63 ca", sign, W64, &[reg(Rcx, W64), reg(Rdx, W32)]),
        case("48 63 0b", sign, W64, &[reg(Rcx, W64), mem(W32)]),
        // movsxd without REX.W copies as many bits as it writes.
        case("63 ca", sign, W32, &[reg(Rcx, W32), reg(Rdx, W32)]),
        case("66 63 ca", sign, W16, &[reg(Rcx, W16), reg(Rdx, W16)]),
    ]);
}

/// @brief The three families with a condition, with every condition.
///
/// @param cases Receives the cases.
fn conditional(cases: &mut Vec<Case>) {
    for (number, condition) in (0_u8..).zip(Condition::ALL) {
        let (jcc, setcc, cmovcc) = (
            Mnemonic::Jcc(condition),
            Mnemonic::Setcc(condition),
            Mnemonic::Cmovcc(condition),
        );
        cases.extend([
            case(
                &format!("{:02x} fe", 0x70 + number),
                jcc,
                W64,
                &[Operand::Target(IP)],
            ),
            case(
                &format!("0f {:02x} 00 01 00 00", 0x80 + number),
                jcc,
                W64,
                &[Operand::Target(IP + 6 + 0x100)],
            ),
            case(
                &format!("0f {:02x} c1", 0x90 + number),
                setcc,
                W8,
                &[reg(Rcx, W8)],
            ),
            case(
                &format!("0f {:02x} 03", 0x90 + number),
                setcc,
                W8,
                &[Operand::Mem(at(Rbx, W8))],
            ),
        ]);
        for (prefix, width) in [("66 ", W16), ("", W32), ("48 ", W64)] {
            let (to, from) = (reg(Rdx, width), reg(Rcx, width));
            let op = 0x40 + number;
            cases.push(case(
                &format!("{prefix}0f {op:02x} d1"),
                cmovcc,
                width,
                &[to, from],
            ));
            cases.push(case(
                &format!("{prefix}0f {op:02x} 13"),
                cmovcc,
                width,
                &[to, Operand::Mem(at(Rbx, width))],
            ));
        }
    }
}

/// @brief `push`, `pop`, `leave`, `call`, `jmp` and `ret`.
///
/// @param cases Receives the cases.
fn stack_and_branches(cases: &mut Vec<Case>) {
    let (push, pop) = (Mnemonic::Push, Mnemonic::Pop);
    let (call, jmp, ret) = (Mnemonic::Call, Mnemonic::Jmp, Mnemonic::Ret);
    let mem = |width| Operand::Mem(at(Rbx, width));
    cases.extend([
        case("55", push, W64, &[reg(Rbp, W64)]),
        case("41 54", push, W64, &[reg(R12, W64)]),
        case("66 55", push, W16, &[reg(Rbp, W16)]),
        case("ff 33", push, W64, &[mem(W64)]),
        case("66 ff 33", push, W16, &[mem(W16)]),
        case("6a ff", push, W64, &[Operand::Imm(-1)]),
        case("66 6a ff", push, W16, &[Operand::Imm(-1)]),
        case("68 00 00 00 80", push, W64, &[Operand::Imm(-0x8000_0000)]),
        case("66 68 00 80", push, W16, &[Operand::Imm(-0x8000)]),
        case("5d", pop, W64, &[reg(Rbp, W64)]),
        case("66 5d", pop, W16, &[reg(Rbp, W16)]),
        case("8f 03", pop, W64, &[mem(W64)]),
        case("66 8f 03", pop, W16, &[mem(W16)]),
        case("c9", Mnemonic::Leave, W64, &[]),
        case("66 c9", Mnemonic::Leave, W16, &[]),
        case("e8 00 00 00 00", call, W64, &[Operand::Target(IP + 5)]),
        case("e8 fb ff ff ff", call, W64, &[Operand::Target(IP)]),
        case("ff d0", call, W64, &[reg(Rax, W64)]),
        case("41 ff d4", call, W64, &[reg(R12, W64)]),
        case("ff 13", call, W64, &[mem(W64)]),
        case("eb fe", jmp, W64, &[Operand::Target(IP)]),
        case(
            "e9 00 00 00 80",
            jmp,
            W64,
            &[Operand::Target((IP + 5).wrapping_sub(0x8000_0000))],
        ),
        case("ff e0", jmp, W64, &[reg(Rax, W64)]),
        case("ff 23", jmp, W64, &[mem(W64)]),
        case("e2 fe", Mnemonic::Loop, W64, &[Operand::Target(IP)]),
        case("c3", ret, W64, &[]),
        case("c2 ff ff", ret, W64, &[Operand::Imm(0xffff)]),
    ]);
}

/// @brief The string instructions, with their implicit operands.
///
/// @param cases Receives the cases.
fn strings(cases: &mut Vec<Case>) {
    for (prefix, step, width) in [
        ("", 0_u8, W8),
        ("66 ", 1, W16),
        ("", 1, W32),
        ("48 ", 1, W64),
    ] {
        let (to, from) = (Operand::Mem(at(Rdi, width)), Operand::Mem(at(Rsi, width)));
        let accumulator = reg(Rax, width);
        let group: [(Mnemonic, u8, [Operand; 2]); 5] = [
            (Mnemonic::Movs, 0xa4, [to, from]),
            (Mnemonic::Cmps, 0xa6, [from, to]),
            (Mnemonic::Stos, 0xaa, [to, accumulator]),
            (Mnemonic::Lods, 0xac, [accumulator, from]),
            (Mnemonic::Scas, 0xae, [accumulator, to]),
        ];
        for (name, op, operands) in group {
            let op = op + step;
            for (byte, repeat) in [
                ("", Repeat::Once),
                ("f3 ", Repeat::Rep),
                ("f2 ", Repeat::Repne),
            ] {
                let text = format!("{byte}{prefix}{op:02x}");
                let (bytes, inst) = case(&text, name, width, &operands);
                cases.push((bytes, inst.with_repeat(repeat)));
            }
        }
    }

    // The prefix 67 selects ESI, EDI and ECX. FS and GS only reach the source.
    let to = Mem {
        address_width: W32,
        ..at(Rdi, W32)
    };
    let from = Mem {
        address_width: W32,
        segment: Some(Segment::Fs),
        ..at(Rsi, W32)
    };
    let (bytes, inst) = case(
        "64 67 f3 a5",
        Mnemonic::Movs,
        W32,
        &[Operand::Mem(to), Operand::Mem(from)],
    );
    cases.push((bytes, inst.with_repeat(Repeat::Rep)));
    let (stos, lods) = (Mnemonic::Stos, Mnemonic::Lods);
    let from = Mem {
        segment: Some(Segment::Gs),
        ..at(Rsi, W8)
    };
    cases.extend([
        case(
            "64 aa",
            stos,
            W8,
            &[Operand::Mem(at(Rdi, W8)), reg(Rax, W8)],
        ),
        case("65 ac", lods, W8, &[reg(Rax, W8), Operand::Mem(from)]),
    ]);
}

/// @brief The instructions without explicit operands.
///
/// @param cases Receives the cases.
fn no_operands(cases: &mut Vec<Case>) {
    let nop = Mnemonic::Nop;
    cases.extend([
        case("66 98", Mnemonic::Cdqe, W16, &[]),
        case("98", Mnemonic::Cdqe, W32, &[]),
        case("48 98", Mnemonic::Cdqe, W64, &[]),
        case("66 99", Mnemonic::Cqo, W16, &[]),
        case("99", Mnemonic::Cqo, W32, &[]),
        case("48 99", Mnemonic::Cqo, W64, &[]),
        case("0f a2", Mnemonic::Cpuid, W64, &[]),
        case("0f 31", Mnemonic::Rdtsc, W64, &[]),
        case("fc", Mnemonic::Cld, W64, &[]),
        case("fd", Mnemonic::Std, W64, &[]),
        case("f4", Mnemonic::Hlt, W64, &[]),
        case("cc", Mnemonic::Int3, W64, &[]),
        case("0f 0b", Mnemonic::Ud2, W64, &[]),
        case("0f 05", Mnemonic::Syscall, W64, &[]),
        case("f3 0f 1e fa", Mnemonic::Endbr64, W64, &[]),
        case("90", nop, W64, &[]),
        case("66 90", nop, W64, &[]),
        // xchg rax, rax changes nothing.
        case("48 90", nop, W64, &[]),
        case("f2 90", nop, W64, &[]),
        case("0f 1f 00", nop, W64, &[]),
        case("0f ae e8", Mnemonic::Lfence, W64, &[]),
        case("0f ae f0", Mnemonic::Mfence, W64, &[]),
        case("0f ae f8", Mnemonic::Sfence, W64, &[]),
        case("0f 1f 80 00 00 00 00", nop, W64, &[]),
        case("66 2e 0f 1f 84 00 00 00 00 00", nop, W64, &[]),
    ]);
}

/// @brief Every way of writing an address.
///
/// @param cases Receives the cases.
fn addresses(cases: &mut Vec<Case>) {
    let mut add = |text: &str, mem: Mem| {
        cases.push(case(
            text,
            Mnemonic::Mov,
            W32,
            &[reg(Rax, W32), Operand::Mem(mem)],
        ));
    };
    let indexed = |base, index, scale, displacement| Mem {
        base,
        index: Some(index),
        scale,
        displacement,
        ..Mem::absolute(0, W32)
    };
    let short = |mem| Mem {
        address_width: W32,
        ..mem
    };
    add("8b 04 24", at(Rsp, W32));
    add("8b 45 00", at(Rbp, W32));
    add("41 8b 45 00", at(R13, W32));
    add(
        "8b 43 80",
        Mem {
            displacement: -128,
            ..at(Rbx, W32)
        },
    );
    add(
        "8b 83 00 00 00 80",
        Mem {
            displacement: -0x8000_0000,
            ..at(Rbx, W32)
        },
    );
    add("8b 04 0b", indexed(Some(Rbx), Rcx, Scale::One, 0));
    add("8b 04 4b", indexed(Some(Rbx), Rcx, Scale::Two, 0));
    add("8b 44 8b 10", indexed(Some(Rbx), Rcx, Scale::Four, 16));
    add("42 8b 04 e3", indexed(Some(Rbx), R12, Scale::Eight, 0));
    add("8b 04 cd ff ff ff ff", indexed(None, Rcx, Scale::Eight, -1));
    // A scale without an index means nothing.
    add("8b 04 63", at(Rbx, W32));
    // An absolute address is sign-extended.
    add("8b 04 25 00 10 00 00", Mem::absolute(0x1000, W32));
    add(
        "8b 04 25 00 00 00 80",
        Mem::absolute(0xffff_ffff_8000_0000, W32),
    );
    // The distance counts from the next instruction.
    add("8b 05 10 00 00 00", Mem::absolute(IP + 6 + 16, W32));
    add("8b 05 f0 ff ff ff", Mem::absolute(IP + 6 - 16, W32));
    // The prefix 67 computes the address with 32 bits.
    add("67 8b 03", short(at(Rbx, W32)));
    add(
        "67 41 8b 04 08",
        short(indexed(Some(R8), Rcx, Scale::One, 0)),
    );
    add(
        "67 8b 43 ff",
        short(Mem {
            displacement: -1,
            ..at(Rbx, W32)
        }),
    );
    add(
        "67 8b 05 10 00 00 00",
        short(Mem::absolute(IP + 7 + 16, W32)),
    );
    add(
        "67 8b 04 25 00 00 00 80",
        short(Mem::absolute(0xffff_ffff_8000_0000, W32)),
    );
    add(
        "67 a1 00 00 00 80",
        short(Mem::absolute(0xffff_ffff_8000_0000, W32)),
    );
    // Only FS and GS have a base, and the others do not cancel them.
    let segment = |segment| Mem {
        segment: Some(segment),
        ..at(Rbx, W32)
    };
    add("64 8b 03", segment(Segment::Fs));
    add("65 8b 03", segment(Segment::Gs));
    add("64 65 8b 03", segment(Segment::Gs));
    add("64 2e 8b 03", segment(Segment::Fs));
    for ignored in ["26", "2e", "36", "3e"] {
        add(&format!("{ignored} 8b 03"), at(Rbx, W32));
    }
    let thread = Mem {
        segment: Some(Segment::Fs),
        ..Mem::absolute(0x28, W64)
    };
    cases.push(case(
        "64 48 8b 04 25 28 00 00 00",
        Mnemonic::Mov,
        W64,
        &[reg(Rax, W64), Operand::Mem(thread)],
    ));
}

/// @brief Prefixes that change the instruction, and those that do not.
///
/// @param cases Receives the cases.
fn prefixes(cases: &mut Vec<Case>) {
    let (add, jmp, ret) = (Mnemonic::Add, Mnemonic::Jmp, Mnemonic::Ret);
    let mem = Operand::Mem(at(Rbx, W32));
    for text in ["f0 01 13", "f3 f0 01 13", "f2 f0 01 13"] {
        let (bytes, inst) = case(text, add, W32, &[mem, reg(Rdx, W32)]);
        cases.push((bytes, inst.with_lock(true)));
    }
    let target = |length| [Operand::Target(IP + length)];
    let (to, from) = (reg(Rcx, W32), reg(Rdx, W32));
    cases.extend([
        case("f3 c3", ret, W64, &[]),
        case("f2 c3", ret, W64, &[]),
        case("66 c3", ret, W64, &[]),
        case("3e ff e0", jmp, W64, &[reg(Rax, W64)]),
        case("3e ff 23", jmp, W64, &[Operand::Mem(at(Rbx, W64))]),
        case("66 ff e0", jmp, W64, &[reg(Rax, W64)]),
        case("66 e9 00 00 00 00", jmp, W64, &target(6)),
        case("f2 e9 00 00 00 00", jmp, W64, &target(6)),
        case("48 e9 00 00 00 00", jmp, W64, &target(6)),
        case("2e 74 00", Mnemonic::Jcc(Condition::Equal), W64, &target(3)),
        case("f3 01 d1", add, W32, &[to, from]),
        case("f2 01 d1", add, W32, &[to, from]),
        case("67 01 d1", add, W32, &[to, from]),
        // REX.W wins over 66, and REX does nothing unless it is the last prefix.
        case("66 48 01 d1", add, W64, &[reg(Rcx, W64), reg(Rdx, W64)]),
        case("48 66 01 d1", add, W16, &[reg(Rcx, W16), reg(Rdx, W16)]),
        case("48 41 01 d1", add, W32, &[reg(R9, W32), reg(Rdx, W32)]),
        // The longest encoding.
        case(
            "66 66 66 66 66 66 66 66 66 66 66 66 66 01 d1",
            add,
            W16,
            &[reg(Rcx, W16), reg(Rdx, W16)],
        ),
    ]);
    // The last of F2 and F3 is the one that counts.
    for (text, repeat) in [("f2 f3 a4", Repeat::Rep), ("f3 f2 a4", Repeat::Repne)] {
        let operands = [Operand::Mem(at(Rdi, W8)), Operand::Mem(at(Rsi, W8))];
        let (bytes, inst) = case(text, Mnemonic::Movs, W8, &operands);
        cases.push((bytes, inst.with_repeat(repeat)));
    }
}

/// @brief The instructions that exchange something with a register, and the rest
/// of the bit operations.
///
/// @param cases Receives the cases.
fn exchanges(cases: &mut Vec<Case>) {
    let (cmpxchg, xadd) = (Mnemonic::Cmpxchg, Mnemonic::Xadd);
    let mem = |width| Operand::Mem(at(Rbx, width));
    cases.extend([
        case("0f b0 d1", cmpxchg, W8, &[reg(Rcx, W8), reg(Rdx, W8)]),
        case("0f c0 13", xadd, W8, &[mem(W8), reg(Rdx, W8)]),
        case(
            "0f ba f1 ff",
            Mnemonic::Btr,
            W32,
            &[reg(Rcx, W32), Operand::Imm(255)],
        ),
        case(
            "48 0f ba 2b 3f",
            Mnemonic::Bts,
            W64,
            &[mem(W64), Operand::Imm(63)],
        ),
    ]);
    for (prefix, width) in [("66 ", W16), ("", W32), ("48 ", W64)] {
        let (to, from) = (reg(Rcx, width), reg(Rdx, width));
        for (op, name) in [
            ("b1", cmpxchg),
            ("c1", xadd),
            ("b3", Mnemonic::Btr),
            ("ab", Mnemonic::Bts),
        ] {
            cases.push(case(
                &format!("{prefix}0f {op} d1"),
                name,
                width,
                &[to, from],
            ));
            let (bytes, inst) = case(
                &format!("f0 {prefix}0f {op} 13"),
                name,
                width,
                &[mem(width), from],
            );
            cases.push((bytes, inst.with_lock(true)));
        }
        let bsr = format!("{prefix}0f bd d1");
        cases.push(case(&bsr, Mnemonic::Bsr, width, &[from, to]));
        let idiv = format!("{prefix}f7 f9");
        cases.push(case(&idiv, Mnemonic::Idiv, width, &[to]));
        for (row, name) in [(0xc1, Mnemonic::Rol), (0xc9, Mnemonic::Ror)] {
            let count = Operand::Imm(0x9f);
            let text = format!("{prefix}c1 {row:02x} 9f");
            cases.push(case(&text, name, width, &[to, count]));
            let text = format!("{prefix}d3 {row:02x}");
            cases.push(case(&text, name, width, &[to, reg(Rcx, W8)]));
            let text = format!("{prefix}d1 {row:02x}");
            cases.push(case(&text, name, width, &[to, Operand::Imm(1)]));
        }
    }
}

/// @brief A vector register as an operand.
///
/// @param number Its number.
///
/// @return The operand.
fn vector(number: u8) -> Operand {
    Operand::Xmm(Xmm::new(number).expect("one of the 16"))
}

/// @brief The copies to, from and between vector registers.
///
/// @param cases Receives the cases.
fn vector_moves(cases: &mut Vec<Case>) {
    let mem = |width| Operand::Mem(at(Rbx, width));
    let (one, two) = (vector(1), vector(2));
    let movd = Mnemonic::Movd;
    cases.extend([
        case("66 0f 6e ca", movd, W32, &[one, reg(Rdx, W32)]),
        case("66 0f 7e ca", movd, W32, &[reg(Rdx, W32), one]),
        case("66 0f 6e 0b", movd, W32, &[one, mem(W32)]),
        case("66 48 0f 6e ca", movd, W64, &[one, reg(Rdx, W64)]),
        case("66 48 0f 7e 0b", movd, W64, &[mem(W64), one]),
        case("f3 0f 7e ca", movd, W64, &[one, two]),
        case("f3 0f 7e 0b", movd, W64, &[one, mem(W64)]),
        case("66 0f d6 0b", movd, W64, &[mem(W64), one]),
        case("66 0f d6 ca", movd, W64, &[two, one]),
        // F3 wins over 66.
        case("66 f3 0f 7e ca", movd, W64, &[one, two]),
        case(
            "66 45 0f 6f f7",
            Mnemonic::Movdqa,
            W128,
            &[vector(14), vector(15)],
        ),
        case(
            "66 0f d7 d1",
            Mnemonic::Pmovmskb,
            W128,
            &[reg(Rdx, W32), one],
        ),
    ]);
    for (name, load, store) in [
        (Mnemonic::Movdqa, "0f 28", "0f 29"),
        (Mnemonic::Movdqa, "66 0f 28", "66 0f 29"),
        (Mnemonic::Movdqa, "66 0f 6f", "66 0f 7f"),
        (Mnemonic::Movdqu, "0f 10", "0f 11"),
        (Mnemonic::Movdqu, "66 0f 10", "66 0f 11"),
        (Mnemonic::Movdqu, "f3 0f 6f", "f3 0f 7f"),
    ] {
        cases.extend([
            case(&format!("{load} ca"), name, W128, &[one, two]),
            case(&format!("{load} 0b"), name, W128, &[one, mem(W128)]),
            case(&format!("{store} 0b"), name, W128, &[mem(W128), one]),
        ]);
    }
    for (name, load, store) in [
        (Mnemonic::Movhps, "0f 16", "0f 17"),
        (Mnemonic::Movhps, "66 0f 16", "66 0f 17"),
        (Mnemonic::Movlps, "0f 12", "0f 13"),
        (Mnemonic::Movlps, "66 0f 12", "66 0f 13"),
    ] {
        cases.extend([
            case(&format!("{load} 0b"), name, W64, &[one, mem(W64)]),
            case(&format!("{store} 0b"), name, W64, &[mem(W64), one]),
        ]);
    }
}

/// @brief The operations on vectors.
///
/// @param cases Receives the cases.
fn vectors(cases: &mut Vec<Case>) {
    let mem = Operand::Mem(at(Rbx, W128));
    let (one, two) = (vector(1), vector(2));
    for (text, name) in [
        ("66 0f fe", Mnemonic::Paddd),
        ("66 0f db", Mnemonic::Pand),
        ("0f 54", Mnemonic::Pand),
        ("66 0f 54", Mnemonic::Pand),
        ("66 0f 74", Mnemonic::Pcmpeqb),
        ("66 0f 76", Mnemonic::Pcmpeqd),
        ("66 0f eb", Mnemonic::Por),
        ("0f 56", Mnemonic::Por),
        ("66 0f 56", Mnemonic::Por),
        ("66 0f f8", Mnemonic::Psubb),
        ("66 0f 68", Mnemonic::Punpckhbw),
        ("66 0f 6a", Mnemonic::Punpckhdq),
        ("66 0f 69", Mnemonic::Punpckhwd),
        ("66 0f 60", Mnemonic::Punpcklbw),
        ("66 0f 62", Mnemonic::Punpckldq),
        ("66 0f 6c", Mnemonic::Punpcklqdq),
        ("66 0f 61", Mnemonic::Punpcklwd),
        ("66 0f f2", Mnemonic::Pslld),
        ("66 0f d2", Mnemonic::Psrld),
        ("66 0f ef", Mnemonic::Pxor),
        ("0f 57", Mnemonic::Pxor),
        ("66 0f 57", Mnemonic::Pxor),
    ] {
        cases.push(case(&format!("{text} ca"), name, W128, &[one, two]));
        cases.push(case(&format!("{text} 0b"), name, W128, &[one, mem]));
    }
    // An immediate without sign.
    let order = Operand::Imm(0xe4);
    cases.extend([
        case("66 0f 70 ca e4", Mnemonic::Pshufd, W128, &[one, two, order]),
        case("0f c6 0b e4", Mnemonic::Shufps, W128, &[one, mem, order]),
        case("66 0f 72 f1 e4", Mnemonic::Pslld, W128, &[one, order]),
        case("66 0f 72 d1 e4", Mnemonic::Psrld, W128, &[one, order]),
        case("66 0f 73 f9 e4", Mnemonic::Pslldq, W128, &[one, order]),
        case("66 0f 73 d9 e4", Mnemonic::Psrldq, W128, &[one, order]),
    ]);
}

/// @brief The instructions with a floating-point number.
///
/// @param cases Receives the cases.
fn scalars(cases: &mut Vec<Case>) {
    let mem = |width| Operand::Mem(at(Rbx, width));
    let (one, two) = (vector(1), vector(2));
    for (prefix, compared, width) in [("f3", "", W32), ("f2", "66", W64)] {
        for (text, name) in [
            (format!("{prefix} 0f 10"), Mnemonic::Movss),
            (format!("{prefix} 0f 5e"), Mnemonic::Divss),
            (format!("{compared} 0f 2e"), Mnemonic::Ucomiss),
        ] {
            cases.push(case(&format!("{text} ca"), name, width, &[one, two]));
            cases.push(case(&format!("{text} 0b"), name, width, &[one, mem(width)]));
        }
        let store = format!("{prefix} 0f 11");
        let (name, place) = (Mnemonic::Movss, mem(width));
        cases.push(case(&format!("{store} 0b"), name, width, &[place, one]));
        cases.push(case(&format!("{store} ca"), name, width, &[two, one]));
        // The width is that of the result, and the integer has its own.
        let name = Mnemonic::Cvtsi2ss;
        for (rex, size) in [("", W32), ("48", W64)] {
            let text = format!("{prefix} {rex} 0f 2a");
            let from = reg(Rdx, size);
            cases.push(case(&format!("{text} ca"), name, width, &[one, from]));
            cases.push(case(&format!("{text} 0b"), name, width, &[one, mem(size)]));
        }
    }
    // F2 wins over 66, and the last of F2 and F3 over the other.
    cases.push(case("66 f2 0f 5e ca", Mnemonic::Divss, W64, &[one, two]));
    cases.push(case("f2 f3 0f 5e ca", Mnemonic::Divss, W32, &[one, two]));
}

/// @brief Encodings that a later processor reads as another instruction. The
/// emulated one ignores their prefix, or does nothing.
///
/// @param cases Receives the cases.
fn ignored(cases: &mut Vec<Case>) {
    let (to, from) = (reg(Rax, W32), reg(Rcx, W32));
    cases.extend([
        // tzcnt and lzcnt
        case("f3 0f bc c1", Mnemonic::Bsf, W32, &[to, from]),
        case("f3 0f bd c1", Mnemonic::Bsr, W32, &[to, from]),
        // rdsspq rax
        case("f3 48 0f 1e c8", Mnemonic::Nop, W64, &[]),
    ]);
}

/// @brief Valid instructions that the representation does not have, with their
/// names.
///
/// @return Encodings and names.
pub fn unsupported() -> Vec<(Vec<u8>, &'static str)> {
    [
        ("cd 80", "int"),
        ("e3 fe", "jrcxz"),
        // Neighbours of the instructions that it has.
        ("0f bb d1", "btc"),
        ("0f ba f9 01", "btc"),
        ("0f c7 0b", "cmpxchg8b"),
        ("d1 d1", "rcl"),
        ("0f 58 c1", "addps"),
        ("0f 5e c1", "divps"),
        ("f2 0f 58 c1", "addsd"),
        ("f3 0f 2c c1", "cvttss2si"),
        ("66 0f 2f c1", "comisd"),
        ("0f ae 13", "ldmxcsr"),
        ("66 0f d4 c1", "paddq"),
        ("66 0f 73 d1 08", "psrlq"),
        ("0f f2 c1", "pslld"),
        // The same names with MMX registers.
        ("0f ef c1", "pxor"),
        ("0f 6e c1", "movd"),
        ("0f 60 c1", "punpcklbw"),
        ("d9 c0", "fld"),
        ("f3 90", "pause"),
        ("f3 0f 1e fb", "endbr32"),
        // Names that the representation has, with operands that it does not.
        ("f2 0f c2 c1 08", "cmpsd"),
        ("67 e2 fe", "loop"),
        ("8e e0", "mov"),
        ("8c 23", "mov"),
        ("0f 20 c0", "mov"),
        ("0f 23 c0", "mov"),
        ("0f a0", "push"),
        ("0f a9", "pop"),
        ("ff 1b", "call far"),
        ("48 ff 2b", "jmp far"),
        ("cb", "ret far"),
        ("ca 08 00", "ret far"),
        // The register is R8, which a processor exchanges with RAX. The library
        // reads it as `pause`; either way it is not executed as something else.
        ("f3 41 90", "pause"),
    ]
    .map(|(text, name)| (hex(text), name))
    .to_vec()
}

/// @brief Instructions that the emulated processor does not have, with their
/// names.
///
/// @return Encodings and names.
pub fn absent() -> Vec<(Vec<u8>, &'static str)> {
    [
        ("f3 0f b8 c1", "popcnt"),
        ("66 0f 38 00 c1", "pshufb"),
        ("66 0f 3a 63 c1 08", "pcmpistri"),
        ("f2 0f 12 c1", "movddup"),
        ("48 0f c7 0b", "cmpxchg16b"),
        ("c5 f8 58 c1", "vaddps"),
        ("c5 f8 77", "vzeroupper"),
        ("62 f1 7c 48 58 c1", "vaddps"),
        ("c4 e2 70 f2 c2", "andn"),
        ("0f 01 d0", "xgetbv"),
        ("0f 01 f9", "rdtscp"),
        ("0f c7 f0", "rdrand"),
        ("0f c7 f8", "rdseed"),
    ]
    .map(|(text, name)| (hex(text), name))
    .to_vec()
}

/// @brief Bytes that no instruction starts with.
///
/// @return The encodings.
pub fn invalid() -> Vec<Vec<u8>> {
    [
        // Opcodes that 64-bit mode removed. The next byte is not needed.
        "06",
        "0e",
        "27",
        "60",
        "9a",
        "ce",
        "d6",
        "0f 04",
        "66 06",
        // lea of a register, and lock where it is not allowed.
        "8d c0",
        "f0 01 d1",
        "f0 8b 03",
        "f0 90",
        // Sixteen bytes, and fifteen that would need another one.
        "66 66 66 66 66 66 66 66 66 66 66 66 66 66 01 d1",
        "66 66 66 66 66 66 66 66 66 66 66 66 66 66 66",
        "66 66 66 66 66 66 66 66 66 66 66 66 66 66 01",
    ]
    .map(hex)
    .to_vec()
}

/// @brief Beginnings of instructions.
///
/// @return The encodings.
pub fn incomplete() -> Vec<Vec<u8>> {
    [
        "",
        "0f",
        "48",
        "66 f3",
        "f0",
        "8b",
        "8b 04",
        "8b 83 00 00 00",
        "e8 00 00 00",
        "48 b8 00 00 00 00 00 00 00",
        "62",
        "c4 e2",
        "0f 38",
        "66 66 66 66 66 66 66 66 66 66 66 66 66 66",
    ]
    .map(hex)
    .to_vec()
}
