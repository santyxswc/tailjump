/*
 * @file float.rs
 * @brief Floating-point numbers in integer arithmetic, with the rounding and the flags of MXCSR.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief Floating-point numbers in integer arithmetic, with the rounding and
//! the flags of MXCSR.
//!
//! The numbers of Rust are not used. They always round to the nearest, they do
//! not say whether a result is exact, and they do not promise which NaN comes
//! out. The processor promises the three.
//!
//! A number is the bits that a register has, in the lower part of 64. Each
//! operation gives its result and the exceptions that it found, which are bits
//! of MXCSR. Whoever calls adds them there, and drops the result if one of them
//! is not masked.

use core::cmp::Ordering;

use crate::inst::Width;

/// @brief An operand is a signalling NaN, or the operation has no result.
const INVALID: u32 = 1 << 0;
/// @brief An operand is denormal.
const DENORMAL: u32 = 1 << 1;
/// @brief A finite number divided by zero.
const DIVIDE_BY_ZERO: u32 = 1 << 2;
/// @brief The result is too large.
const OVERFLOW: u32 = 1 << 3;
/// @brief The result is too small for all of its digits.
const UNDERFLOW: u32 = 1 << 4;
/// @brief The result was rounded.
const INEXACT: u32 = 1 << 5;
/// @brief The six exceptions. The mask of each one is [`MASKS`] places higher.
const EXCEPTIONS: u32 = 0x3f;
/// @brief Denormal operands are taken as zero.
const DENORMALS_ARE_ZERO: u32 = 1 << 6;
/// @brief Distance from an exception to its mask.
const MASKS: u32 = 7;
/// @brief Place of the two bits that choose how a result is rounded.
const ROUNDING: u32 = 13;
/// @brief A result that would be denormal is zero.
const FLUSH_TO_ZERO: u32 = 1 << 15;

/// @brief Finds the exceptions that stop the instruction.
///
/// @param found Those that the operation found.
///
/// @param mxcsr The register.
///
/// @return Those of them that are not masked.
pub const fn unmasked(found: u32, mxcsr: u32) -> u32 {
    found & EXCEPTIONS & !mxcsr.wrapping_shr(MASKS)
}

/// @brief A result with the exceptions that were found.
type Found<T> = (T, u32);

/// @brief One of the two formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    /// @brief Bits after the point.
    fraction: u32,
    /// @brief The exponent field of 1.0, which is also the largest exponent.
    bias: i32,
    /// @brief Infinity, which is the exponent field with all its bits.
    infinity: u64,
}

/// @brief 32 bits.
const SINGLE: Format = Format {
    fraction: 23,
    bias: 127,
    infinity: 0x7f80_0000,
};

/// @brief 64 bits.
const DOUBLE: Format = Format {
    fraction: 52,
    bias: 1023,
    infinity: 0x7ff0_0000_0000_0000,
};

impl Format {
    /// @brief Finds the format of a size.
    ///
    /// @param width The size.
    ///
    /// @return The format, or `None` if there is none.
    pub const fn of(width: Width) -> Option<Self> {
        match width {
            Width::W32 => Some(SINGLE),
            Width::W64 => Some(DOUBLE),
            _ => None,
        }
    }

    /// @brief The lowest bit of the exponent field. The bits below it are the
    /// fraction.
    ///
    /// @return The bit.
    const fn unit(self) -> u64 {
        1_u64.wrapping_shl(self.fraction)
    }

    /// @brief The bit of the sign.
    ///
    /// @return The bit.
    const fn sign(self) -> u64 {
        self.infinity.wrapping_add(self.unit())
    }

    /// @brief The bit that a quiet NaN has and a signalling one does not.
    ///
    /// @return The bit.
    const fn quiet(self) -> u64 {
        self.unit().wrapping_shr(1)
    }

    /// @brief The NaN of an operation that has no result. It is negative.
    ///
    /// @return Its bits.
    const fn indefinite(self) -> u64 {
        self.sign() | self.infinity | self.quiet()
    }
}

/// @brief Where a result that is between two numbers goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rounding {
    /// @brief To the nearest, and to the even one if both are at the same
    /// distance.
    Nearest,
    /// @brief To the one that is further from zero.
    Away,
    /// @brief To the one that is closer to zero.
    Towards,
}

impl Rounding {
    /// @brief Reads the mode from MXCSR.
    ///
    /// @param mxcsr The register.
    ///
    /// @param negative The sign of the result. Two of the four modes are up and
    /// down, and not away and towards.
    ///
    /// @return What to do.
    const fn new(mxcsr: u32, negative: bool) -> Self {
        match (mxcsr.wrapping_shr(ROUNDING) & 3, negative) {
            (0, _) => Self::Nearest,
            (1, true) | (2, false) => Self::Away,
            _ => Self::Towards,
        }
    }
}

/// @brief What the bits of an operand say, without the sign.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    /// @brief Zero.
    Zero,
    /// @brief A number `significand` × 2^`exponent`. The significand has as many
    /// bits as the format, and the highest is set.
    Finite {
        /// @brief The digits.
        significand: u64,
        /// @brief The power of two.
        exponent: i32,
    },
    /// @brief Infinity.
    Infinite,
    /// @brief Not a number.
    Nan,
}

/// @brief An operand.
#[derive(Debug, Clone, Copy)]
struct Number {
    /// @brief Its bits. A denormal is zero here if MXCSR says so.
    bits: u64,
    /// @brief Whether it is negative.
    negative: bool,
    /// @brief Whether it is a denormal that is used as such.
    denormal: bool,
    /// @brief What it is.
    class: Class,
}

impl Number {
    /// @brief Reads an operand.
    ///
    /// @param bits Its bits.
    ///
    /// @param format The format.
    ///
    /// @param mxcsr The register, which can turn a denormal into zero.
    ///
    /// @return The operand.
    fn new(bits: u64, format: Format, mxcsr: u32) -> Self {
        let negative = bits & format.sign() != 0;
        let magnitude = bits & !format.sign();
        let fraction = magnitude & format.unit().wrapping_sub(1);
        let field = i32::try_from(magnitude.wrapping_shr(format.fraction)).unwrap_or_default();
        // The exponent of the lowest digit when the field is 1. A denormal has
        // the same one.
        let lowest = 1_i32
            .wrapping_sub(format.bias)
            .wrapping_sub_unsigned(format.fraction);
        let small = field == 0 && fraction != 0;
        let zeroed = small && mxcsr & DENORMALS_ARE_ZERO != 0;
        let class = if magnitude == 0 || zeroed {
            Class::Zero
        } else if small {
            let missing = fraction
                .leading_zeros()
                .wrapping_sub(format.unit().leading_zeros());
            Class::Finite {
                significand: fraction.wrapping_shl(missing),
                exponent: lowest.wrapping_sub_unsigned(missing),
            }
        } else if magnitude > format.infinity {
            Class::Nan
        } else if magnitude == format.infinity {
            Class::Infinite
        } else {
            Class::Finite {
                significand: fraction | format.unit(),
                exponent: lowest.wrapping_add(field).wrapping_sub(1),
            }
        };
        Self {
            bits: if zeroed { bits & format.sign() } else { bits },
            negative,
            denormal: small && !zeroed,
            class,
        }
    }

    /// @brief Tells whether it is a NaN that raises an exception when it is used.
    ///
    /// @param format The format.
    ///
    /// @return Whether it is.
    fn is_signalling(&self, format: Format) -> bool {
        self.class == Class::Nan && self.bits & format.quiet() == 0
    }
}

/// @brief Looks for a NaN in the operands.
///
/// @param a The first operand.
///
/// @param b The second one.
///
/// @param format The format.
///
/// @return The result of an operation with them, which is the first NaN, made
/// quiet. `None` if both are numbers.
fn propagate(a: &Number, b: &Number, format: Format) -> Option<Found<u64>> {
    let nan = [a, b].into_iter().find(|it| it.class == Class::Nan)?;
    let signalling = a.is_signalling(format) || b.is_signalling(format);
    Some((
        nan.bits | format.quiet(),
        if signalling { INVALID } else { 0 },
    ))
}

/// @brief The exception of the operands that are denormal.
///
/// @param a The first operand.
///
/// @param b The second one.
///
/// @return The exception, or 0.
const fn denormal(a: &Number, b: &Number) -> u32 {
    if a.denormal || b.denormal {
        DENORMAL
    } else {
        0
    }
}

/// @brief Drops the lowest bits of a number and rounds the rest.
///
/// @param value The number.
///
/// @param dropped How many bits, at least 1.
///
/// @param rounding How.
///
/// @return The rest, and whether what was dropped was not zero.
fn shift_and_round(value: u64, dropped: u32, rounding: Rounding) -> (u64, bool) {
    let kept = value.checked_shr(dropped).unwrap_or_default();
    let below = match 1_u64.checked_shl(dropped) {
        Some(unit) => value & unit.wrapping_sub(1),
        None => value,
    };
    let half = 1_u64
        .checked_shl(dropped.wrapping_sub(1))
        .map_or(Ordering::Less, |half| below.cmp(&half));
    let up = match rounding {
        Rounding::Nearest => half.is_gt() || half.is_eq() && kept & 1 != 0,
        Rounding::Away => below != 0,
        Rounding::Towards => false,
    };
    (kept.wrapping_add(up.into()), below != 0)
}

/// @brief Turns the exact result of an operation into a number of a format.
///
/// The operations are a division and the conversion of an integer. With another
/// one, see what it says about a result that is too small.
///
/// @param negative Its sign.
///
/// @param digits The number without the power of two, which is not zero. If it
/// was not exact, its lowest bit is set and there are at least two more bits than
/// in the format.
///
/// @param exponent The power of two.
///
/// @param format The format.
///
/// @param mxcsr The register.
///
/// @return The number.
fn round(negative: bool, digits: u64, exponent: i32, format: Format, mxcsr: u32) -> Found<u64> {
    let sign = if negative { format.sign() } else { 0 };
    let rounding = Rounding::new(mxcsr, negative);
    let unused = digits.leading_zeros();
    let digits = digits.wrapping_shl(unused);
    // The number is 1.xxx × 2^exponent, and the 1 is in bit 63.
    let exponent = exponent.wrapping_sub_unsigned(unused).wrapping_add(63);
    let extra = 63_u32.wrapping_sub(format.fraction);
    let (rounded, inexact) = shift_and_round(digits, extra, rounding);
    let found = if inexact { INEXACT } else { 0 };

    let least = 1_i32.wrapping_sub(format.bias);
    if exponent < least {
        // It is too small if it still is after rounding it as if any exponent could
        // be written, and it always is. A quotient below a power of two is less
        // than all the numbers of the format between them, so it is not rounded
        // up to that power. An integer is never here.
        if unmasked(UNDERFLOW, mxcsr) != 0 {
            return (0, UNDERFLOW | found);
        }
        if mxcsr & FLUSH_TO_ZERO != 0 {
            return (sign, UNDERFLOW | INEXACT);
        }
        let extra = extra.wrapping_add(least.wrapping_sub(exponent).unsigned_abs());
        let (rounded, inexact) = shift_and_round(digits, extra, rounding);
        // With the mask, an exact one is not an exception.
        let found = if inexact { UNDERFLOW | INEXACT } else { 0 };
        return (sign | rounded, found);
    }

    let field = u64::try_from(exponent.wrapping_sub(least)).unwrap_or_default();
    // The 1 before the point adds one to the field, and so does a carry.
    let magnitude = field.wrapping_shl(format.fraction).wrapping_add(rounded);
    if magnitude < format.infinity {
        return (sign | magnitude, found);
    }
    if unmasked(OVERFLOW, mxcsr) != 0 {
        return (0, OVERFLOW | found);
    }
    // Towards zero, the next one is the largest number.
    let short = u64::from(rounding == Rounding::Towards);
    let magnitude = format.infinity.wrapping_sub(short);
    (sign | magnitude, OVERFLOW | INEXACT)
}

/// @brief `divss` and `divsd`.
///
/// @param a The dividend.
///
/// @param b The divisor.
///
/// @param format The format of both.
///
/// @param mxcsr The register.
///
/// @return The quotient.
pub fn divide(a: u64, b: u64, format: Format, mxcsr: u32) -> Found<u64> {
    let (a, b) = (Number::new(a, format, mxcsr), Number::new(b, format, mxcsr));
    if let Some(nan) = propagate(&a, &b, format) {
        return nan;
    }
    let negative = a.negative != b.negative;
    let sign = if negative { format.sign() } else { 0 };
    let denormal = denormal(&a, &b);
    match (a.class, b.class) {
        (
            Class::Finite {
                significand: dividend,
                exponent: from,
            },
            Class::Finite {
                significand: divisor,
                exponent: by,
            },
        ) => {
            // The operands are looked at before the operation is done.
            if unmasked(denormal, mxcsr) != 0 {
                return (0, denormal);
            }
            // Both have the same size, so the quotient has 62 or 63 bits.
            let dividend = u128::from(dividend).wrapping_shl(62);
            let divisor = u128::from(divisor);
            let quotient = dividend.checked_div(divisor).unwrap_or_default();
            let rest = dividend.checked_rem(divisor).unwrap_or_default();
            let digits = u64::try_from(quotient).unwrap_or_default() | u64::from(rest != 0);
            let exponent = from.wrapping_sub(by).wrapping_sub(62);
            let (quotient, found) = round(negative, digits, exponent, format, mxcsr);
            (quotient, denormal | found)
        }
        (Class::Zero, Class::Zero) | (Class::Infinite, Class::Infinite) => {
            (format.indefinite(), INVALID)
        }
        (Class::Finite { .. }, Class::Zero) => (sign | format.infinity, DIVIDE_BY_ZERO),
        (Class::Infinite, _) => (sign | format.infinity, denormal),
        _ => (sign, denormal),
    }
}

/// @brief `ucomiss` and `ucomisd`.
///
/// @param a The first operand.
///
/// @param b The second one.
///
/// @param format The format of both.
///
/// @param mxcsr The register.
///
/// @return How the first is with regard to the second, or `None` if one of them
/// is a NaN.
pub fn compare(a: u64, b: u64, format: Format, mxcsr: u32) -> Found<Option<Ordering>> {
    let (a, b) = (Number::new(a, format, mxcsr), Number::new(b, format, mxcsr));
    if let Some((_, found)) = propagate(&a, &b, format) {
        return (None, found);
    }
    // Without the sign, the order of the numbers is that of their bits.
    let key = |number: &Number| {
        let magnitude = i128::from(number.bits & !format.sign());
        if number.negative {
            magnitude.wrapping_neg()
        } else {
            magnitude
        }
    };
    (Some(key(&a).cmp(&key(&b))), denormal(&a, &b))
}

/// @brief `cvtsi2ss` and `cvtsi2sd`.
///
/// @param value The integer.
///
/// @param format The format of the result.
///
/// @param mxcsr The register.
///
/// @return The number.
pub fn from_integer(value: i64, format: Format, mxcsr: u32) -> Found<u64> {
    if value == 0 {
        return (0, 0);
    }
    round(value < 0, value.unsigned_abs(), 0, format, mxcsr)
}
