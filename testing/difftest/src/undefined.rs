/*
 * @file undefined.rs
 * @brief What the architecture leaves undefined after each instruction.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief What the architecture leaves undefined after each instruction.
//!
//! The table is data, so that it can be printed in `docs/fidelity.md` and
//! compared with the one of the emulator. It was written from the description
//! of each instruction in volume 2 of the Intel SDM.

use crate::{Flag, STATUS_FLAGS, Subject};

/// @brief When a rule holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// @brief Always.
    Always,
    /// @brief The masked count of a shift is not 0. With 0, no flag changes.
    CountNotZero,
    /// @brief The masked count is more than 1.
    CountAboveOne,
    /// @brief The masked count is the operand size or more.
    CountReachesWidth,
    /// @brief The masked count is more than the operand size.
    CountAboveWidth,
    /// @brief The source operand is 0.
    SourceZero,
    /// @brief The operand size is 16 bits.
    Width16,
}

impl When {
    /// @brief The condition in words.
    ///
    /// @return A phrase for the table of `docs/fidelity.md`.
    #[must_use]
    pub const fn describe(self) -> &'static str {
        match self {
            Self::Always => "always",
            Self::CountNotZero => "the masked count is not 0",
            Self::CountAboveOne => "the masked count is more than 1",
            Self::CountReachesWidth => "the masked count is the operand size or more",
            Self::CountAboveWidth => "the masked count is more than the operand size",
            Self::SourceZero => "the source is 0",
            Self::Width16 => "the operand size is 16 bits",
        }
    }

    /// @brief Tells whether the condition holds.
    ///
    /// @param subject The instruction and the state before it.
    ///
    /// @return Whether it does.
    fn holds(self, subject: &Subject<'_>) -> bool {
        match self {
            Self::Always => true,
            Self::CountNotZero => subject.count() != 0,
            Self::CountAboveOne => subject.count() > 1,
            Self::CountReachesWidth => subject.count() >= subject.width(),
            Self::CountAboveWidth => subject.count() > subject.width(),
            Self::SourceZero => subject.value(1) == Some(0),
            Self::Width16 => subject.width() == 16,
        }
    }
}

/// @brief One line of the table.
#[derive(Debug, Clone, Copy)]
pub struct Rule {
    /// @brief The operations it is about.
    pub operations: &'static [&'static str],
    /// @brief When it holds.
    pub when: When,
    /// @brief The flags whose value is undefined.
    pub flags: u64,
    /// @brief Whether the destination operand is undefined.
    pub destination: bool,
}

/// @brief Builds a line about flags only.
///
/// @param operations The operations.
///
/// @param when When it holds.
///
/// @param flags The flags.
///
/// @return The line.
const fn flags(operations: &'static [&'static str], when: When, flags: u64) -> Rule {
    Rule {
        operations,
        when,
        flags,
        destination: false,
    }
}

/// @brief The table. The rules that hold for an instruction add up.
pub const RULES: &[Rule] = &[
    flags(&["and", "or", "test", "xor"], When::Always, Flag::Af.bit()),
    flags(
        &["sar", "shl", "shld", "shr", "shrd"],
        When::CountNotZero,
        Flag::Af.bit(),
    ),
    flags(
        &["sar", "shl", "shld", "shr", "shrd"],
        When::CountAboveOne,
        Flag::Of.bit(),
    ),
    flags(&["shl", "shr"], When::CountReachesWidth, Flag::Cf.bit()),
    Rule {
        operations: &["shld", "shrd"],
        when: When::CountAboveWidth,
        flags: STATUS_FLAGS,
        destination: true,
    },
    flags(
        &["imul", "mul"],
        When::Always,
        Flag::Sf.bit() | Flag::Zf.bit() | Flag::Af.bit() | Flag::Pf.bit(),
    ),
    flags(&["div", "idiv"], When::Always, STATUS_FLAGS),
    flags(&["rol", "ror"], When::CountAboveOne, Flag::Of.bit()),
    flags(
        &["bsf", "bsr"],
        When::Always,
        STATUS_FLAGS & !Flag::Zf.bit(),
    ),
    Rule {
        operations: &["bsf", "bsr"],
        when: When::SourceZero,
        flags: 0,
        destination: true,
    },
    flags(
        &["bt", "btr", "bts"],
        When::Always,
        Flag::Of.bit() | Flag::Sf.bit() | Flag::Af.bit() | Flag::Pf.bit(),
    ),
    Rule {
        operations: &["bswap"],
        when: When::Width16,
        flags: 0,
        destination: true,
    },
];

/// @brief What is undefined after one instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Undefined {
    /// @brief The flags.
    pub flags: u64,
    /// @brief Whether the destination operand is.
    pub destination: bool,
}

/// @brief Applies the table.
///
/// @param subject The instruction and the state before it.
///
/// @return What is undefined if the instruction completes.
#[must_use]
pub fn undefined(subject: &Subject<'_>) -> Undefined {
    let mut result = Undefined::default();
    for rule in RULES {
        if rule.operations.contains(&subject.operation) && rule.when.holds(subject) {
            result.flags |= rule.flags;
            result.destination |= rule.destination;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Case, operations};

    /// @brief What is undefined after the instruction of a case.
    fn after(text: &str) -> (String, bool) {
        let case: Case = text.parse().unwrap();
        let state = case.machine();
        let result = undefined(&Subject::new(&case.code, &state).unwrap());
        (Flag::names(result.flags), result.destination)
    }

    #[test]
    fn the_rules_name_operations_that_exist() {
        for name in RULES.iter().flat_map(|rule| rule.operations) {
            assert!(operations().contains(name), "{name}");
        }
    }

    #[test]
    fn shifts_depend_on_the_count() {
        // shl ax, cl
        let shl = |count| after(&format!("code 66 d3 e0\nrcx {count:#x}")).0;
        assert_eq!(shl(0), "");
        assert_eq!(shl(32), "");
        assert_eq!(shl(1), "AF");
        assert_eq!(shl(15), "AF OF");
        assert_eq!(shl(16), "CF AF OF");
        // sar defines CF for every count.
        assert_eq!(after("code 66 d3 f8\nrcx 0x1f").0, "AF OF");
        // shld ax, bx, cl
        let shld = |count| after(&format!("code 66 0f a5 d8\nrcx {count:#x}"));
        assert_eq!(shld(16), ("AF OF".to_owned(), false));
        assert_eq!(shld(17), ("CF PF AF ZF SF OF".to_owned(), true));
    }

    #[test]
    fn destinations() {
        // bsf rax, rbx
        assert_eq!(
            after("code 48 0f bc c3\nrbx 0x2"),
            ("CF PF AF SF OF".to_owned(), false)
        );
        assert!(after("code 48 0f bc c3").1);
        // bswap ax; bswap eax
        assert!(after("code 66 0f c8").1);
        assert!(!after("code 0f c8").1);
        // add defines everything.
        assert_eq!(after("code 01 d8"), (String::new(), false));
    }
}
