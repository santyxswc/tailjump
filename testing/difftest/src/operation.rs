/*
 * @file operation.rs
 * @brief The operations under test and the encodings that each one has.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The operations under test and the encodings that each one has.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use iced_x86::{Code, OpCodeOperandKind as Kind};
use tailjump_core::inst::{Condition, Mnemonic};

/// @brief The operations of the engine whose answer is another one in each
/// processor: which one it is, and how long it has been working.
pub const NOT_COMPARED: [&str; 2] = ["cpuid", "rdtsc"];

/// @brief The encodings under test that the emulator refuses: `loop` with the
/// prefix 67, which counts in ECX. It has no representation for it.
pub const REFUSED: [Code; 1] = [Code::Loop_rel8_64_ECX];

/// @brief The operations under test, which are those of the engine.
///
/// A family with a condition is one operation, and so are the widths of a string
/// instruction.
///
/// @return Their names, sorted, as [`Mnemonic::name`] gives them. Those of
/// `NOT_COMPARED` are not here.
#[must_use]
pub fn operations() -> Vec<&'static str> {
    let mut names: Vec<&str> = Mnemonic::ALL.iter().map(|m| m.name()).collect();
    names.retain(|name| !NOT_COMPARED.contains(name));
    names.sort_unstable();
    names.dedup();
    names
}

/// @brief Collects the names that iced-x86 uses for the operations.
///
/// @return Each one, in lower case, with the name of the operation.
fn names() -> BTreeMap<String, &'static str> {
    let mut names = BTreeMap::new();
    for operation in operations() {
        match operation {
            "cmps" | "lods" | "movs" | "scas" | "stos" => {
                for suffix in ["b", "w", "d", "q"] {
                    names.insert(format!("{operation}{suffix}"), operation);
                }
            }
            "cmovcc" | "jcc" | "setcc" => {
                let stem = operation.trim_end_matches("cc");
                for condition in Condition::ALL {
                    names.insert(format!("{stem}{}", condition.suffix()), operation);
                }
            }
            _ => {
                names.insert(operation.to_owned(), operation);
            }
        }
    }
    for (name, operation) in [
        ("cvtsi2sd", "cvtsi2ss"),
        ("divsd", "divss"),
        ("ucomisd", "ucomiss"),
        ("cbw", "cdqe"),
        ("cwde", "cdqe"),
        ("cwd", "cqo"),
        ("cdq", "cqo"),
        ("movsxd", "movsx"),
        ("sal", "shl"),
        ("movq", "movd"),
        ("movaps", "movdqa"),
        ("movapd", "movdqa"),
        ("movups", "movdqu"),
        ("movupd", "movdqu"),
        ("movhpd", "movhps"),
        ("movlpd", "movlps"),
        ("andps", "pand"),
        ("andpd", "pand"),
        ("orps", "por"),
        ("orpd", "por"),
        ("xorps", "pxor"),
        ("xorpd", "pxor"),
    ] {
        names.insert(name.to_owned(), operation);
    }
    names
}

/// @brief What the opcode table says about the operations.
struct Table {
    /// @brief The operation of each encoding.
    operations: BTreeMap<Code, &'static str>,
    /// @brief The encodings of each operation.
    forms: BTreeMap<&'static str, Vec<Code>>,
}

/// @brief The table, built once.
static TABLE: LazyLock<Table> = LazyLock::new(|| {
    let names = names();
    let mut table = Table {
        operations: BTreeMap::new(),
        forms: BTreeMap::new(),
    };
    for code in Code::values() {
        let info = code.op_code();
        let name = format!("{:?}", code.mnemonic()).to_lowercase();
        let vector = info.op_kinds().contains(&Kind::xmm_reg);
        let operation = match names.get(&name) {
            // The name is also that of a string instruction.
            Some(_) if name == "movsd" && vector => "movss",
            Some(operation) => *operation,
            None => continue,
        };
        if info.intel_decoder64() && info.op_kinds().iter().all(|k| expressible(*k, operation)) {
            table.operations.insert(code, operation);
            table.forms.entry(operation).or_default().push(code);
        }
    }
    table
});

/// @brief The encodings of an operation.
///
/// @param operation Its name.
///
/// @return The forms of the opcode table that `tailjump-core` can represent. It
/// is empty if the name is unknown.
pub fn forms(operation: &str) -> &'static [Code] {
    TABLE.forms.get(operation).map_or(&[], Vec::as_slice)
}

/// @brief Finds the operation of a decoded instruction.
///
/// @param code Its form.
///
/// @return The name, or `None` if it is not under test.
pub fn operation_of(code: Code) -> Option<&'static str> {
    TABLE.operations.get(&code).copied()
}

/// @brief Tells whether the representation of the engine has a kind of operand.
///
/// @param kind The kind.
///
/// @param operation The operation. A memory operand without a size is a far
/// pointer, except for a few. `cmpsd` is also the name of an instruction with
/// vector registers, which the engine does not have.
///
/// @return Whether it does.
fn expressible(kind: Kind, operation: &str) -> bool {
    use Kind as K;
    match kind {
        K::mem => matches!(operation, "lea" | "movhps" | "movlps"),
        K::xmm_reg | K::xmm_rm | K::xmm_or_mem => operation != "cmps",
        K::r8_or_mem
        | K::r16_or_mem
        | K::r32_or_mem
        | K::r64_or_mem
        | K::r8_reg
        | K::r8_opcode
        | K::r16_reg
        | K::r16_rm
        | K::r16_opcode
        | K::r32_reg
        | K::r32_rm
        | K::r32_opcode
        | K::r64_reg
        | K::r64_rm
        | K::r64_opcode
        | K::al
        | K::cl
        | K::ax
        | K::eax
        | K::rax
        | K::imm8
        | K::imm8_const_1
        | K::imm8sex16
        | K::imm8sex32
        | K::imm8sex64
        | K::imm16
        | K::imm32
        | K::imm32sex64
        | K::imm64
        | K::mem_offs
        | K::es_rDI
        | K::seg_rSI
        | K::br64_1
        | K::br64_4 => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_operation_has_forms() {
        for operation in operations() {
            assert!(!forms(operation).is_empty(), "{operation}");
        }
        assert_eq!(forms("cpuid"), []);
        assert_eq!(forms("emms"), []);
    }

    #[test]
    fn a_name_is_not_enough_to_be_under_test() {
        assert_eq!(operation_of(Code::Movsd_m32_m32), Some("movs"));
        // The SSE2 instructions with the same name, and a control register.
        assert_eq!(operation_of(Code::Movsd_xmm_xmmm64), Some("movss"));
        assert_eq!(operation_of(Code::Movsd_xmmm64_xmm), Some("movss"));
        assert_eq!(operation_of(Code::Cmpsd_m32_m32), Some("cmps"));
        assert_eq!(operation_of(Code::Cmpsd_xmm_xmmm64_imm8), None);
        assert_eq!(operation_of(Code::Mov_cr_r64), None);
        assert_eq!(operation_of(Code::Jne_rel8_64), Some("jcc"));
        assert_eq!(operation_of(Code::Cpuid), None);
    }
}
