/*
 * @file packed.rs
 * @brief Operations on the elements of a vector register, without operands.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief Operations on the elements of a vector register, without operands.
//!
//! A register is a number of 128 bits, and its element 0 is in the lowest ones.
//! None of these operations reads or changes a flag, or can fail.

/// @brief Size of a register in bits.
const BITS: u32 = 128;

/// @brief Takes an element.
///
/// @param value The register.
///
/// @param bits Size of the elements, 64 at most.
///
/// @param index Its number.
///
/// @return The element, with zeros above it.
fn element(value: u128, bits: u32, index: u32) -> u64 {
    let unused = 64_u32.saturating_sub(bits);
    let moved = value.wrapping_shr(bits.wrapping_mul(index)) & u128::from(u64::MAX);
    // It always fits after the mask.
    let low = u64::try_from(moved).unwrap_or_default();
    low.wrapping_shl(unused).wrapping_shr(unused)
}

/// @brief Takes the lower half.
///
/// @param value The register.
///
/// @return The half.
pub fn low(value: u128) -> u64 {
    element(value, 64, 0)
}

/// @brief Makes a register from its elements.
///
/// @param bits Size of the elements, 64 at most.
///
/// @param of Gives the element with each number. What does not fit is dropped.
///
/// @return The register.
fn build(bits: u32, of: impl Fn(u32) -> u64) -> u128 {
    let count = BITS.checked_div(bits).unwrap_or_default();
    (0..count).rev().fold(0, |above, index| {
        above.wrapping_shl(bits) | u128::from(element(of(index).into(), bits, 0))
    })
}

/// @brief Applies an operation to each pair of elements.
///
/// @param a The first register.
///
/// @param b The second one.
///
/// @param bits Size of the elements.
///
/// @param operation The operation.
///
/// @return The results.
fn each(a: u128, b: u128, bits: u32, operation: fn(u64, u64) -> u64) -> u128 {
    build(bits, |index| {
        operation(element(a, bits, index), element(b, bits, index))
    })
}

/// @brief `paddd`.
///
/// @param a The first register.
///
/// @param b The second one.
///
/// @return The sums.
pub fn paddd(a: u128, b: u128) -> u128 {
    each(a, b, 32, u64::wrapping_add)
}

/// @brief `psubb`.
///
/// @param a The first register.
///
/// @param b The second one.
///
/// @return The differences.
pub fn psubb(a: u128, b: u128) -> u128 {
    each(a, b, 8, u64::wrapping_sub)
}

/// @brief `pand`.
///
/// @param a The first register.
///
/// @param b The second one.
///
/// @return The bits that are set in both.
pub const fn pand(a: u128, b: u128) -> u128 {
    a & b
}

/// @brief `por`.
///
/// @param a The first register.
///
/// @param b The second one.
///
/// @return The bits that are set in either.
pub const fn por(a: u128, b: u128) -> u128 {
    a | b
}

/// @brief `pxor`.
///
/// @param a The first register.
///
/// @param b The second one.
///
/// @return The bits that are different.
pub const fn pxor(a: u128, b: u128) -> u128 {
    a ^ b
}

/// @brief Fills an element if two are equal.
///
/// @param a The first one.
///
/// @param b The second one.
///
/// @return All ones, or zero.
fn equal(a: u64, b: u64) -> u64 {
    if a == b { u64::MAX } else { 0 }
}

/// @brief `pcmpeqb`.
///
/// @param a The first register.
///
/// @param b The second one.
///
/// @return All ones in the bytes that are equal.
pub fn pcmpeqb(a: u128, b: u128) -> u128 {
    each(a, b, 8, equal)
}

/// @brief `pcmpeqd`.
///
/// @param a The first register.
///
/// @param b The second one.
///
/// @return All ones in the elements that are equal.
pub fn pcmpeqd(a: u128, b: u128) -> u128 {
    each(a, b, 32, equal)
}

/// @brief `pmovmskb`.
///
/// @param a The register.
///
/// @return The highest bit of each byte, that of the byte 0 the lowest.
pub fn pmovmskb(a: u128) -> u64 {
    a.to_be_bytes()
        .into_iter()
        .fold(0, |mask, byte| (mask << 1) | u64::from(byte >> 7))
}

/// @brief `pslld`.
///
/// @param a The register.
///
/// @param count How many bits each element moves.
///
/// @return The elements moved to the left, or zero with 32 or more.
pub fn pslld(a: u128, count: u64) -> u128 {
    let by = u32::try_from(count).unwrap_or(u32::MAX);
    build(32, |index| {
        element(a, 32, index).checked_shl(by).unwrap_or_default()
    })
}

/// @brief `psrld`.
///
/// @param a The register.
///
/// @param count How many bits each element moves.
///
/// @return The elements moved to the right, or zero with 32 or more.
pub fn psrld(a: u128, count: u64) -> u128 {
    let by = u32::try_from(count).unwrap_or(u32::MAX);
    build(32, |index| {
        element(a, 32, index).checked_shr(by).unwrap_or_default()
    })
}

/// @brief `pslldq`.
///
/// @param a The register.
///
/// @param count How many bytes it moves.
///
/// @return The register moved to the left.
pub fn pslldq(a: u128, count: u64) -> u128 {
    a.checked_shl(bits(count)).unwrap_or_default()
}

/// @brief `psrldq`.
///
/// @param a The register.
///
/// @param count How many bytes it moves.
///
/// @return The register moved to the right.
pub fn psrldq(a: u128, count: u64) -> u128 {
    a.checked_shr(bits(count)).unwrap_or_default()
}

/// @brief Turns a count of bytes into one of bits.
///
/// @param count The count.
///
/// @return The bits, 128 or more if nothing is left.
fn bits(count: u64) -> u32 {
    u32::try_from(count).unwrap_or(BITS).saturating_mul(8)
}

/// @brief Interleaves the elements of two halves.
///
/// @param a Where the elements with an even number come from.
///
/// @param b Where the others come from.
///
/// @param bits Size of the elements.
///
/// @param first Number of the first element that is taken from each one.
///
/// @return The elements.
fn interleave(a: u128, b: u128, bits: u32, first: u32) -> u128 {
    build(bits, |index| {
        let from = if index & 1 == 0 { a } else { b };
        element(from, bits, first.wrapping_add(index >> 1))
    })
}

/// @brief `punpcklbw`.
///
/// @param a The first register.
///
/// @param b The second one.
///
/// @return The bytes of the lower halves.
pub fn punpcklbw(a: u128, b: u128) -> u128 {
    interleave(a, b, 8, 0)
}

/// @brief `punpcklwd`.
///
/// @param a The first register.
///
/// @param b The second one.
///
/// @return The elements of 16 bits of the lower halves.
pub fn punpcklwd(a: u128, b: u128) -> u128 {
    interleave(a, b, 16, 0)
}

/// @brief `punpckldq`.
///
/// @param a The first register.
///
/// @param b The second one.
///
/// @return The elements of 32 bits of the lower halves.
pub fn punpckldq(a: u128, b: u128) -> u128 {
    interleave(a, b, 32, 0)
}

/// @brief `punpcklqdq`.
///
/// @param a The first register.
///
/// @param b The second one.
///
/// @return The two lower halves.
pub fn punpcklqdq(a: u128, b: u128) -> u128 {
    interleave(a, b, 64, 0)
}

/// @brief `punpckhbw`.
///
/// @param a The first register.
///
/// @param b The second one.
///
/// @return The bytes of the upper halves.
pub fn punpckhbw(a: u128, b: u128) -> u128 {
    interleave(a, b, 8, 8)
}

/// @brief `punpckhwd`.
///
/// @param a The first register.
///
/// @param b The second one.
///
/// @return The elements of 16 bits of the upper halves.
pub fn punpckhwd(a: u128, b: u128) -> u128 {
    interleave(a, b, 16, 4)
}

/// @brief `punpckhdq`.
///
/// @param a The first register.
///
/// @param b The second one.
///
/// @return The elements of 32 bits of the upper halves.
pub fn punpckhdq(a: u128, b: u128) -> u128 {
    interleave(a, b, 32, 2)
}

/// @brief Chooses elements of 32 bits.
///
/// @param low Where the two lower elements come from.
///
/// @param high Where the two upper ones come from.
///
/// @param order The number of each element, in two bits.
///
/// @return The elements.
fn choose(low: u128, high: u128, order: u64) -> u128 {
    build(32, |index| {
        let from = if index < 2 { low } else { high };
        let number = element(order.into(), 2, index);
        element(from, 32, u32::try_from(number).unwrap_or_default())
    })
}

/// @brief `pshufd`.
///
/// @param _to What the destination has, which is not used.
///
/// @param from The register that the elements come from.
///
/// @param order The number of each element, in two bits.
///
/// @return The elements.
pub fn pshufd(_to: u128, from: u128, order: u64) -> u128 {
    choose(from, from, order)
}

/// @brief `shufps`.
///
/// @param to Where the two lower elements come from.
///
/// @param from Where the two upper ones come from.
///
/// @param order The number of each element, in two bits.
///
/// @return The elements.
pub fn shufps(to: u128, from: u128, order: u64) -> u128 {
    choose(to, from, order)
}
