/*
 * @file condition.rs
 * @brief Conditions of the instructions that depend on the flags.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Conditions of the instructions that depend on the flags.

/// @brief A condition of `jcc`, `setcc` and `cmovcc`, in the order of the
/// encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Condition {
    /// @brief `o`: OF is 1.
    Overflow,
    /// @brief `no`: OF is 0.
    NotOverflow,
    /// @brief `b`: CF is 1.
    Below,
    /// @brief `ae`: CF is 0.
    AboveOrEqual,
    /// @brief `e`: ZF is 1.
    Equal,
    /// @brief `ne`: ZF is 0.
    NotEqual,
    /// @brief `be`: CF or ZF is 1.
    BelowOrEqual,
    /// @brief `a`: CF and ZF are 0.
    Above,
    /// @brief `s`: SF is 1.
    Sign,
    /// @brief `ns`: SF is 0.
    NotSign,
    /// @brief `p`: PF is 1.
    Parity,
    /// @brief `np`: PF is 0.
    NotParity,
    /// @brief `l`: SF is not OF.
    Less,
    /// @brief `ge`: SF is OF.
    GreaterOrEqual,
    /// @brief `le`: ZF is 1 or SF is not OF.
    LessOrEqual,
    /// @brief `g`: ZF is 0 and SF is OF.
    Greater,
}

impl Condition {
    /// @brief Every condition, in the order of the encoding.
    pub const ALL: [Self; 16] = [
        Self::Overflow,
        Self::NotOverflow,
        Self::Below,
        Self::AboveOrEqual,
        Self::Equal,
        Self::NotEqual,
        Self::BelowOrEqual,
        Self::Above,
        Self::Sign,
        Self::NotSign,
        Self::Parity,
        Self::NotParity,
        Self::Less,
        Self::GreaterOrEqual,
        Self::LessOrEqual,
        Self::Greater,
    ];

    /// @brief The letters that the condition adds to a mnemonic.
    ///
    /// @return For example `ne`, as in `jne`.
    #[must_use]
    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Overflow => "o",
            Self::NotOverflow => "no",
            Self::Below => "b",
            Self::AboveOrEqual => "ae",
            Self::Equal => "e",
            Self::NotEqual => "ne",
            Self::BelowOrEqual => "be",
            Self::Above => "a",
            Self::Sign => "s",
            Self::NotSign => "ns",
            Self::Parity => "p",
            Self::NotParity => "np",
            Self::Less => "l",
            Self::GreaterOrEqual => "ge",
            Self::LessOrEqual => "le",
            Self::Greater => "g",
        }
    }
}
