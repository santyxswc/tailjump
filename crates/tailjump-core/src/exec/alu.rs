/*
 * @file alu.rs
 * @brief Arithmetic and logic: results and flags, without operands.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Arithmetic and logic: results and flags, without operands.
//!
//! Every function takes values that fit in the width and returns one that does.
//! The flags that the architecture leaves undefined are given the values of
//! the table in [`super::undefined`].

use crate::cpu::Flags;
use crate::inst::Width;

/// @brief A result and all the flags after it.
pub type Outcome = (u64, Flags);

/// @brief Tells whether the highest bit of a value is set.
///
/// @param value The value.
///
/// @param width Its size.
///
/// @return Whether the value is negative as a signed number.
const fn negative(value: u64, width: Width) -> bool {
    value & (width.mask() ^ (width.mask() >> 1)) != 0
}

/// @brief Extends a value with its sign.
///
/// @param value The value.
///
/// @param width Its size.
///
/// @return The same number with 64 bits.
pub const fn sign_extend(value: u64, width: Width) -> i64 {
    let unused = 64_u32.wrapping_sub(width.bits());
    value
        .wrapping_shl(unused)
        .cast_signed()
        .wrapping_shr(unused)
}

/// @brief The low 64 bits of a value.
///
/// @param value The value.
///
/// @return The bits.
fn low(value: u128) -> u64 {
    // It always fits after the mask.
    u64::try_from(value & u128::from(u64::MAX)).unwrap_or_default()
}

/// @brief SF, ZF and PF of a result.
///
/// @param result The result.
///
/// @param width Its size.
///
/// @return The ones that are set.
fn describe(result: u64, width: Width) -> Flags {
    let [byte, ..] = result.to_le_bytes();
    Flags::SF.when(negative(result, width))
        | Flags::ZF.when(result == 0)
        | Flags::PF.when(byte.count_ones() & 1 == 0)
}

/// @brief Replaces the six status flags and keeps the others.
///
/// @param before The flags before the instruction.
///
/// @param status The status flags after it.
///
/// @return All the flags after it.
fn replace(before: Flags, status: Flags) -> Flags {
    before.without(Flags::STATUS) | status
}

/// @brief Adds with a carry.
///
/// @param a The first number.
///
/// @param b The second one.
///
/// @param carry What is added to both.
///
/// @param width The size.
///
/// @param before The flags before the instruction.
///
/// @return The sum.
fn sum(a: u64, b: u64, carry: bool, width: Width, before: Flags) -> Outcome {
    let result = a.wrapping_add(b).wrapping_add(u64::from(carry)) & width.mask();
    // The carry out of each bit.
    let carries = (a & b) | ((a | b) & !result);
    let status = describe(result, width)
        | Flags::CF.when(negative(carries, width))
        | Flags::AF.when(carries & 8 != 0)
        | Flags::OF.when(negative((a ^ result) & (b ^ result), width));
    (result, replace(before, status))
}

/// @brief Subtracts with a borrow.
///
/// @param a The first number.
///
/// @param b What is subtracted from it.
///
/// @param borrow What is subtracted as well.
///
/// @param width The size.
///
/// @param before The flags before the instruction.
///
/// @return The difference.
fn difference(a: u64, b: u64, borrow: bool, width: Width, before: Flags) -> Outcome {
    let result = a.wrapping_sub(b).wrapping_sub(u64::from(borrow)) & width.mask();
    // The borrow out of each bit.
    let borrows = (!a & b) | ((!a | b) & result);
    let status = describe(result, width)
        | Flags::CF.when(negative(borrows, width))
        | Flags::AF.when(borrows & 8 != 0)
        | Flags::OF.when(negative((a ^ b) & (a ^ result), width));
    (result, replace(before, status))
}

/// @brief `add`.
///
/// @param a The first number.
///
/// @param b The second one.
///
/// @param width The size.
///
/// @param before The flags before the instruction.
///
/// @return The sum.
pub fn add(a: u64, b: u64, width: Width, before: Flags) -> Outcome {
    sum(a, b, false, width, before)
}

/// @brief `adc`.
///
/// @param a The first number.
///
/// @param b The second one.
///
/// @param width The size.
///
/// @param before The flags before the instruction, with the carry.
///
/// @return The sum.
pub fn adc(a: u64, b: u64, width: Width, before: Flags) -> Outcome {
    sum(a, b, before.contains(Flags::CF), width, before)
}

/// @brief `sub` and `cmp`.
///
/// @param a The first number.
///
/// @param b What is subtracted from it.
///
/// @param width The size.
///
/// @param before The flags before the instruction.
///
/// @return The difference.
pub fn sub(a: u64, b: u64, width: Width, before: Flags) -> Outcome {
    difference(a, b, false, width, before)
}

/// @brief `sbb`.
///
/// @param a The first number.
///
/// @param b What is subtracted from it.
///
/// @param width The size.
///
/// @param before The flags before the instruction, with the borrow.
///
/// @return The difference.
pub fn sbb(a: u64, b: u64, width: Width, before: Flags) -> Outcome {
    difference(a, b, before.contains(Flags::CF), width, before)
}

/// @brief Gives the flags of a bitwise operation: CF and OF are cleared.
///
/// @param result The result.
///
/// @param width The size.
///
/// @param before The flags before the instruction.
///
/// @return The result with its flags.
fn logic(result: u64, width: Width, before: Flags) -> Outcome {
    (result, replace(before, describe(result, width)))
}

/// @brief `and` and `test`.
///
/// @param a The first value.
///
/// @param b The second one.
///
/// @param width The size.
///
/// @param before The flags before the instruction.
///
/// @return The bits that are set in both.
pub fn and(a: u64, b: u64, width: Width, before: Flags) -> Outcome {
    logic(a & b, width, before)
}

/// @brief `or`.
///
/// @param a The first value.
///
/// @param b The second one.
///
/// @param width The size.
///
/// @param before The flags before the instruction.
///
/// @return The bits that are set in either.
pub fn or(a: u64, b: u64, width: Width, before: Flags) -> Outcome {
    logic(a | b, width, before)
}

/// @brief `xor`.
///
/// @param a The first value.
///
/// @param b The second one.
///
/// @param width The size.
///
/// @param before The flags before the instruction.
///
/// @return The bits that are different.
pub fn xor(a: u64, b: u64, width: Width, before: Flags) -> Outcome {
    logic(a ^ b, width, before)
}

/// @brief `inc`, which keeps CF.
///
/// @param a The number.
///
/// @param width The size.
///
/// @param before The flags before the instruction.
///
/// @return The next number.
pub fn inc(a: u64, width: Width, before: Flags) -> Outcome {
    let (result, after) = add(a, 1, width, before);
    (result, keep_carry(before, after))
}

/// @brief `dec`, which keeps CF.
///
/// @param a The number.
///
/// @param width The size.
///
/// @param before The flags before the instruction.
///
/// @return The previous number.
pub fn dec(a: u64, width: Width, before: Flags) -> Outcome {
    let (result, after) = sub(a, 1, width, before);
    (result, keep_carry(before, after))
}

/// @brief Takes CF from one set of flags and the rest from another.
///
/// @param before Where CF comes from.
///
/// @param after Where the others come from.
///
/// @return The flags.
fn keep_carry(before: Flags, after: Flags) -> Flags {
    after.without(Flags::CF) | Flags::CF.when(before.contains(Flags::CF))
}

/// @brief `neg`.
///
/// @param a The number.
///
/// @param width The size.
///
/// @param before The flags before the instruction.
///
/// @return Zero minus the number.
pub fn neg(a: u64, width: Width, before: Flags) -> Outcome {
    sub(0, a, width, before)
}

/// @brief `not`, which changes no flag.
///
/// @param a The value.
///
/// @param width The size.
///
/// @param before The flags before the instruction.
///
/// @return The value with each bit changed.
pub fn not(a: u64, width: Width, before: Flags) -> Outcome {
    (!a & width.mask(), before)
}

/// @brief Reduces the count of a shift as the processor does.
///
/// @param count The count that the instruction has.
///
/// @param width Size of the operand.
///
/// @return Its low 5 bits, or 6 for an operand of 64 bits.
pub fn shift_count(count: u64, width: Width) -> u32 {
    let mask = if width == Width::W64 { 0x3f } else { 0x1f };
    let [byte, ..] = count.to_le_bytes();
    u32::from(byte) & mask
}

/// @brief Gives the flags of a shift by one or more.
///
/// @param result The result.
///
/// @param carry The last bit that was shifted out.
///
/// @param overflow OF.
///
/// @param width The size.
///
/// @param before The flags before the instruction.
///
/// @return The result with its flags. AF is undefined, and is set.
fn shifted(result: u64, carry: bool, overflow: bool, width: Width, before: Flags) -> Outcome {
    let status =
        describe(result, width) | Flags::CF.when(carry) | Flags::AF | Flags::OF.when(overflow);
    (result, replace(before, status))
}

/// @brief Gives the flags of a shift to the right by one or more.
///
/// The two highest bits of the result are different when a shift by one
/// changes the sign. The same rule is used for the other counts.
///
/// @param result The result.
///
/// @param carry The last bit that was shifted out.
///
/// @param width The size.
///
/// @param before The flags before the instruction.
///
/// @return The result with its flags.
fn shifted_right(result: u64, carry: bool, width: Width, before: Flags) -> Outcome {
    let overflow = negative(result, width) != negative(result << 1, width);
    shifted(result, carry, overflow, width, before)
}

/// @brief `shl`.
///
/// @param a The value.
///
/// @param count The count, not reduced yet.
///
/// @param width The size.
///
/// @param before The flags before the instruction. A count of zero keeps them.
///
/// @return The shifted value.
pub fn shl(a: u64, count: u64, width: Width, before: Flags) -> Outcome {
    let count = shift_count(count, width);
    if count == 0 {
        return (a, before);
    }
    let wide = u128::from(a).wrapping_shl(count);
    let result = low(wide) & width.mask();
    let carry = wide.wrapping_shr(width.bits()) & 1 != 0;
    let overflow = negative(result, width) != carry;
    shifted(result, carry, overflow, width, before)
}

/// @brief `shr`.
///
/// @param a The value.
///
/// @param count The count, not reduced yet.
///
/// @param width The size.
///
/// @param before The flags before the instruction. A count of zero keeps them.
///
/// @return The shifted value.
pub fn shr(a: u64, count: u64, width: Width, before: Flags) -> Outcome {
    let count = shift_count(count, width);
    if count == 0 {
        return (a, before);
    }
    let last = a.wrapping_shr(count.wrapping_sub(1));
    shifted_right(last >> 1, last & 1 != 0, width, before)
}

/// @brief `sar`.
///
/// @param a The value.
///
/// @param count The count, not reduced yet.
///
/// @param width The size.
///
/// @param before The flags before the instruction. A count of zero keeps them.
///
/// @return The shifted value.
pub fn sar(a: u64, count: u64, width: Width, before: Flags) -> Outcome {
    let count = shift_count(count, width);
    if count == 0 {
        return (a, before);
    }
    let last = sign_extend(a, width).wrapping_shr(count.wrapping_sub(1));
    let result = (last >> 1).cast_unsigned() & width.mask();
    shifted_right(result, last & 1 != 0, width, before)
}

/// @brief Joins two values.
///
/// @param high The upper half.
///
/// @param low The lower half.
///
/// @param width Size of each one.
///
/// @return A value of twice the size.
fn join(high: u64, low: u64, width: Width) -> u128 {
    u128::from(high).wrapping_shl(width.bits()) | u128::from(low)
}

/// @brief `shld`.
///
/// @param a The value.
///
/// @param fill What comes in from the right. For a count greater than the
/// width, which is undefined, it comes in twice.
///
/// @param count The count, not reduced yet.
///
/// @param width The size.
///
/// @param before The flags before the instruction. A count of zero keeps them.
///
/// @return The shifted value.
pub fn shld(a: u64, fill: u64, count: u64, width: Width, before: Flags) -> Outcome {
    let count = shift_count(count, width);
    if count == 0 {
        return (a, before);
    }
    let bits = width.bits();
    let (a, count, defined) = match count.checked_sub(bits) {
        Some(rest) if rest > 0 => (fill, rest, false),
        _ => (a, count, true),
    };
    let wide = join(a, fill, width).wrapping_shl(count);
    let result = low(wide.wrapping_shr(bits)) & width.mask();
    let carry = defined && a.wrapping_shr(bits.wrapping_sub(count)) & 1 != 0;
    let overflow = defined && negative(result, width) != carry;
    shifted(result, carry, overflow, width, before)
}

/// @brief `shrd`.
///
/// @param a The value.
///
/// @param fill What comes in from the left. For a count greater than the
/// width, which is undefined, it comes in twice.
///
/// @param count The count, not reduced yet.
///
/// @param width The size.
///
/// @param before The flags before the instruction. A count of zero keeps them.
///
/// @return The shifted value.
pub fn shrd(a: u64, fill: u64, count: u64, width: Width, before: Flags) -> Outcome {
    let count = shift_count(count, width);
    if count == 0 {
        return (a, before);
    }
    let (a, count, defined) = match count.checked_sub(width.bits()) {
        Some(rest) if rest > 0 => (fill, rest, false),
        _ => (a, count, true),
    };
    let last = join(fill, a, width).wrapping_shr(count.wrapping_sub(1));
    let result = low(last >> 1) & width.mask();
    shifted_right(result, defined && last & 1 != 0, width, before)
}

/// @brief A product of twice the size of its factors.
#[derive(Clone, Copy)]
pub struct Product {
    /// @brief The lower half.
    pub low: u64,
    /// @brief The upper half.
    pub high: u64,
    /// @brief Whether the lower half is not enough to hold the number.
    pub overflow: bool,
}

/// @brief `mul`.
///
/// @param a The first factor.
///
/// @param b The second one.
///
/// @param width The size of both.
///
/// @return The product.
pub fn mul(a: u64, b: u64, width: Width) -> Product {
    let product = u128::from(a).wrapping_mul(u128::from(b));
    let high = low(product.wrapping_shr(width.bits())) & width.mask();
    Product {
        low: low(product) & width.mask(),
        high,
        overflow: high != 0,
    }
}

/// @brief `imul`.
///
/// @param a The first factor.
///
/// @param b The second one.
///
/// @param width The size of both.
///
/// @return The product, with its sign.
pub fn imul(a: u64, b: u64, width: Width) -> Product {
    let factor = |value| i128::from(sign_extend(value, width));
    let product = factor(a).wrapping_mul(factor(b));
    let half = low(product.cast_unsigned()) & width.mask();
    let high = product.wrapping_shr(width.bits()).cast_unsigned();
    Product {
        low: half,
        high: low(high) & width.mask(),
        overflow: factor(half) != product,
    }
}

/// @brief The flags after a multiplication.
///
/// @param overflow Whether the lower half is not enough.
///
/// @param before The flags before it. SF, ZF, AF and PF are undefined, and are
/// kept.
///
/// @return The flags.
pub fn after_product(overflow: bool, before: Flags) -> Flags {
    let changed = Flags::CF | Flags::OF;
    before.without(changed) | changed.when(overflow)
}

/// @brief A division: from the upper half of the dividend, the lower one and
/// the divisor, to the quotient and the remainder.
pub type Division = fn(u64, u64, u64, Width) -> Option<(u64, u64)>;

/// @brief `div`.
///
/// @param high The upper half of the dividend.
///
/// @param low_half The lower half.
///
/// @param divisor The divisor.
///
/// @param width The size of each one.
///
/// @return The quotient and the remainder, or `None` if the divisor is zero or
/// the quotient does not fit.
pub fn div(high: u64, low_half: u64, divisor: u64, width: Width) -> Option<(u64, u64)> {
    let dividend = join(high, low_half, width);
    let quotient = u64::try_from(dividend.checked_div(divisor.into())?).ok()?;
    let remainder = low(dividend.checked_rem(divisor.into())?);
    (quotient <= width.mask()).then_some((quotient, remainder))
}

/// @brief `idiv`.
///
/// @param high The upper half of the dividend.
///
/// @param low_half The lower half.
///
/// @param divisor The divisor.
///
/// @param width The size of each one.
///
/// @return The quotient, rounded towards zero, and the remainder, or `None` if
/// the divisor is zero or the quotient does not fit.
pub fn idiv(high: u64, low_half: u64, divisor: u64, width: Width) -> Option<(u64, u64)> {
    let unused = 128_u32.wrapping_sub(width.bits().wrapping_mul(2));
    let dividend = join(high, low_half, width)
        .wrapping_shl(unused)
        .cast_signed()
        .wrapping_shr(unused);
    let divisor = i128::from(sign_extend(divisor, width));
    let quotient = dividend.checked_div(divisor)?;
    let remainder = dividend.checked_rem(divisor)?;
    let cut = |value: i128| low(value.cast_unsigned()) & width.mask();
    let fits = i128::from(sign_extend(cut(quotient), width)) == quotient;
    fits.then_some((cut(quotient), cut(remainder)))
}

/// @brief The flags after a division, which are all undefined.
///
/// @param before The flags before it.
///
/// @return CF and OF as they were, AF set, and SF, ZF and PF clear.
pub fn after_division(before: Flags) -> Flags {
    before.without(Flags::SF | Flags::ZF | Flags::PF) | Flags::AF
}

/// @brief Rotates to the left inside the width.
///
/// @param a The value.
///
/// @param count How much, less than the width.
///
/// @param width The size.
///
/// @return The rotated value.
fn turn(a: u64, count: u32, width: Width) -> u64 {
    let twice = join(a, a, width).wrapping_shl(count);
    low(twice.wrapping_shr(width.bits())) & width.mask()
}

/// @brief Gives the flags of a rotation by one or more: only CF and OF change.
///
/// @param result The result.
///
/// @param carry The last bit that went from one end to the other.
///
/// @param overflow OF.
///
/// @param before The flags before the instruction.
///
/// @return The result with its flags.
fn rotated(result: u64, carry: bool, overflow: bool, before: Flags) -> Outcome {
    let flags = before.without(Flags::CF | Flags::OF);
    (
        result,
        flags | Flags::CF.when(carry) | Flags::OF.when(overflow),
    )
}

/// @brief `rol`.
///
/// @param a The value.
///
/// @param count The count, not reduced yet.
///
/// @param width The size.
///
/// @param before The flags before the instruction. A count of zero keeps them,
/// but one that is a multiple of the width does not.
///
/// @return The rotated value.
pub fn rol(a: u64, count: u64, width: Width, before: Flags) -> Outcome {
    let count = shift_count(count, width);
    if count == 0 {
        return (a, before);
    }
    let result = turn(a, count & width.bits().wrapping_sub(1), width);
    let carry = result & 1 != 0;
    rotated(result, carry, negative(result, width) != carry, before)
}

/// @brief `ror`.
///
/// @param a The value.
///
/// @param count The count, not reduced yet.
///
/// @param width The size.
///
/// @param before The flags before the instruction. A count of zero keeps them,
/// but one that is a multiple of the width does not.
///
/// @return The rotated value.
pub fn ror(a: u64, count: u64, width: Width, before: Flags) -> Outcome {
    let count = shift_count(count, width);
    if count == 0 {
        return (a, before);
    }
    let bits = width.bits();
    let left = bits.wrapping_sub(count & bits.wrapping_sub(1));
    let result = turn(a, left & bits.wrapping_sub(1), width);
    let carry = negative(result, width);
    let overflow = negative(result << 1, width) != carry;
    rotated(result, carry, overflow, before)
}
