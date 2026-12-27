/*
 * @file flags.rs
 * @brief The status flags and the direction flag.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The status flags and the direction flag.

use core::fmt;
use core::ops::BitOr;

use crate::inst::Condition;

/// @brief A set of the flags that the instructions of the engine use.
///
/// Each one is at its position in RFLAGS.
///
/// ```
/// use tailjump_core::cpu::Flags;
/// use tailjump_core::inst::Condition;
///
/// let flags = Flags::CF | Flags::ZF;
/// assert!(flags.contains(Flags::ZF) && flags.holds(Condition::BelowOrEqual));
/// assert_eq!(flags.without(Flags::CF), Flags::ZF);
/// assert_eq!(flags.to_string(), "CF ZF");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Flags(u64);

impl Flags {
    /// @brief No flag.
    pub const NONE: Self = Self(0);
    /// @brief Carry: the result does not fit as an unsigned number.
    pub const CF: Self = Self(1);
    /// @brief Parity: the low byte of the result has an even number of ones.
    pub const PF: Self = Self(1 << 2);
    /// @brief Auxiliary carry: a carry out of bit 3.
    pub const AF: Self = Self(1 << 4);
    /// @brief Zero: the result is zero.
    pub const ZF: Self = Self(1 << 6);
    /// @brief Sign: the highest bit of the result.
    pub const SF: Self = Self(1 << 7);
    /// @brief Direction: the string instructions go to lower addresses.
    pub const DF: Self = Self(1 << 10);
    /// @brief Overflow: the result does not fit as a signed number.
    pub const OF: Self = Self(1 << 11);
    /// @brief The six flags that describe a result: all but [`Flags::DF`].
    pub const STATUS: Self = Self::CF
        .union(Self::PF)
        .union(Self::AF)
        .union(Self::ZF)
        .union(Self::SF)
        .union(Self::OF);
    /// @brief Every flag.
    pub const ALL: Self = Self::STATUS.union(Self::DF);

    /// @brief Takes the flags from a value of RFLAGS.
    ///
    /// @param bits The value. The other bits are ignored.
    ///
    /// @return The flags that are set in it.
    #[must_use]
    pub const fn from_bits(bits: u64) -> Self {
        Self(bits & Self::ALL.0)
    }

    /// @brief The flags at their positions in RFLAGS.
    ///
    /// @return A value with nothing else set.
    #[must_use]
    pub const fn bits(self) -> u64 {
        self.0
    }

    /// @brief Joins two sets. It is `|` for constants.
    ///
    /// @param other The other set.
    ///
    /// @return The flags that are in either.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// @brief Removes flags.
    ///
    /// @param other The flags to remove.
    ///
    /// @return The flags that are only in the first set.
    #[must_use]
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// @brief Keeps the flags of a set, if something is true.
    ///
    /// @param condition What decides.
    ///
    /// @return The set, or [`Flags::NONE`].
    #[must_use]
    pub const fn when(self, condition: bool) -> Self {
        if condition { self } else { Self::NONE }
    }

    /// @brief Tells whether every flag of another set is in this one.
    ///
    /// @param other The other set.
    ///
    /// @return Whether they are.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// @brief Evaluates a condition of `jcc`, `setcc` or `cmovcc`.
    ///
    /// @param condition The condition.
    ///
    /// @return Whether it holds with these flags.
    #[must_use]
    pub const fn holds(self, condition: Condition) -> bool {
        let less = self.contains(Self::SF) != self.contains(Self::OF);
        match condition {
            Condition::Overflow => self.contains(Self::OF),
            Condition::NotOverflow => !self.contains(Self::OF),
            Condition::Below => self.contains(Self::CF),
            Condition::AboveOrEqual => !self.contains(Self::CF),
            Condition::Equal => self.contains(Self::ZF),
            Condition::NotEqual => !self.contains(Self::ZF),
            Condition::BelowOrEqual => self.contains(Self::CF) || self.contains(Self::ZF),
            Condition::Above => !self.contains(Self::CF) && !self.contains(Self::ZF),
            Condition::Sign => self.contains(Self::SF),
            Condition::NotSign => !self.contains(Self::SF),
            Condition::Parity => self.contains(Self::PF),
            Condition::NotParity => !self.contains(Self::PF),
            Condition::Less => less,
            Condition::GreaterOrEqual => !less,
            Condition::LessOrEqual => self.contains(Self::ZF) || less,
            Condition::Greater => !self.contains(Self::ZF) && !less,
        }
    }
}

impl BitOr for Flags {
    type Output = Self;

    /// @brief Joins two sets.
    ///
    /// @param other The other set.
    ///
    /// @return The flags that are in either.
    fn bitor(self, other: Self) -> Self {
        self.union(other)
    }
}

impl fmt::Display for Flags {
    /// @brief Writes the names of the flags, or `-` if there is none.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names = [
            (Self::CF, "CF"),
            (Self::PF, "PF"),
            (Self::AF, "AF"),
            (Self::ZF, "ZF"),
            (Self::SF, "SF"),
            (Self::DF, "DF"),
            (Self::OF, "OF"),
        ];
        let mut separator = "";
        for (flag, name) in names {
            if self.contains(flag) {
                write!(f, "{separator}{name}")?;
                separator = " ";
            }
        }
        if separator.is_empty() {
            f.write_str("-")?;
        }
        Ok(())
    }
}
