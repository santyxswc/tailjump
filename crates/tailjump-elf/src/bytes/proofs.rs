/*
 * @file proofs.rs
 * @brief Bounded proofs about the ranges of a file, for Kani.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 0.7.0
 * @copyright Apache-2.0
 */

//! @brief Bounded proofs about the ranges of a file, for Kani.
//!
//! Only `cargo kani` compiles this module. See `docs/performance.md`, "Bounded
//! proofs".

use super::{Reader, length, range};

/// @brief The longest file of the proofs. The offset and the size are any value
/// of 64 bits, and only their relation with the length matters.
const LONGEST: usize = 16;

/// @brief A range is given when all of it is in the file, and only then, and it
/// is the bytes that were asked for.
///
/// It covers every offset and every size of 64 bits, so also the sums that do
/// not fit, and every file up to [`LONGEST`] bytes.
#[kani::proof]
fn a_range_is_in_the_file_or_is_not_given() {
    let bytes: [u8; LONGEST] = kani::any();
    let size_of_file: usize = kani::any();
    kani::assume(size_of_file <= LONGEST);
    let file = &bytes[..size_of_file];
    let (offset, size): (u64, u64) = (kani::any(), kani::any());

    // The same question in 128 bits, where nothing overflows.
    let fits = u128::from(offset) + u128::from(size) <= u128::from(length(file));
    let given = range(file, offset, size);
    assert_eq!(given.is_some(), fits);
    if let Some(given) = given {
        assert_eq!(length(given), size);
        let index: usize = kani::any();
        kani::assume(index < given.len());
        assert_eq!(given[index], file[usize::try_from(offset).unwrap() + index]);
    }
}

/// @brief Reading past the end gives zeros, and never bytes of another field.
///
/// It covers every file up to nine bytes, which is one more than the field.
#[kani::proof]
fn a_short_field_is_zero() {
    let bytes: [u8; 9] = kani::any();
    let size: usize = kani::any();
    kani::assume(size <= bytes.len());
    let mut reader = Reader::new(&bytes[..size]);
    let value = reader.u64();
    let whole = [
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ];
    assert_eq!(
        value,
        if size < 8 {
            0
        } else {
            u64::from_le_bytes(whole)
        }
    );
    // Only one byte can be left, and it is not enough for another field.
    assert_eq!(reader.u16(), 0);
}
