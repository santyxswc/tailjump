/*
 * @file proofs.rs
 * @brief Bounded proofs about ranges of pages, for Kani.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 0.7.0
 * @copyright Apache-2.0
 */

//! @brief Bounded proofs about ranges of pages, for Kani.
//!
//! Only `cargo kani` compiles this module. Every value that comes from
//! `kani::any` is any value of its type, so a proof is about all of them and not
//! about a sample. See `docs/performance.md`, "Bounded proofs".

use super::{PAGE_BYTES, PAGE_SIZE, PageRange, RangeError, page_number, page_offset, pieces, wide};

/// @brief The most pages that a proof about pieces walks.
const PAGES: usize = 3;

/// @brief Makes any range that the public constructor accepts.
///
/// @return The range.
fn any_range() -> PageRange {
    let made = PageRange::new(kani::any(), kani::any());
    kani::assume(made.is_ok());
    made.unwrap()
}

/// @brief The number of a page and the position in it are the whole position.
///
/// It covers every position of 64 bits.
#[kani::proof]
fn a_position_is_its_page_and_its_offset() {
    let position: u64 = kani::any();
    let offset = page_offset(position);
    assert!(offset < PAGE_BYTES);
    assert_eq!(page_number(position) * PAGE_SIZE + wide(offset), position);
}

/// @brief A range that is accepted is aligned, is not empty and does not wrap,
/// and each refusal has its cause.
///
/// It covers every start and every size of 64 bits.
#[kani::proof]
fn a_range_is_whole_pages_or_an_error() {
    let (start, size): (u64, u64) = (kani::any(), kani::any());
    let aligned = start % PAGE_SIZE == 0 && size % PAGE_SIZE == 0;
    match PageRange::new(start, size) {
        Ok(range) => {
            assert!(aligned && range.start() < range.end());
            assert_eq!((range.start(), range.size()), (start, size));
        }
        Err(RangeError::Unaligned) => assert!(!aligned),
        Err(RangeError::Empty) => assert!(aligned && size == 0),
        Err(RangeError::Overflow) => assert!(aligned && start.checked_add(size).is_none()),
    }
}

/// @brief The range that covers some bytes has all of them and no page more.
///
/// It covers every address and every size of 64 bits.
#[kani::proof]
fn a_covering_range_is_the_smallest() {
    let (address, size): (u64, u64) = (kani::any(), kani::any());
    match PageRange::covering(address, size) {
        Ok(range) => {
            assert_eq!(page_offset(range.start()), 0);
            assert_eq!(page_offset(range.end()), 0);
            let last = address + (size - 1);
            assert!(range.contains(address) && range.contains(last));
            assert!(address - range.start() < PAGE_SIZE);
            assert!(range.end() - last <= PAGE_SIZE);
        }
        Err(RangeError::Empty) => assert_eq!(size, 0),
        Err(RangeError::Overflow) => {
            // The end, or the end of its page, does not fit.
            assert!(
                address
                    .checked_add(size)
                    .is_none_or(|end| end > u64::MAX - 0xfff)
            );
        }
        Err(RangeError::Unaligned) => unreachable!(),
    }
}

/// @brief An address is in the intersection when it is in both ranges, and only
/// then. That is what the overlap of two mappings means.
///
/// It covers every pair of ranges and every address.
#[kani::proof]
fn an_intersection_is_what_both_have() {
    let (one, other) = (any_range(), any_range());
    let address: u64 = kani::any();
    let both = one.contains(address) && other.contains(address);
    let common = one.intersection(&other);
    assert_eq!(common.is_some_and(|range| range.contains(address)), both);
    assert_eq!(common, other.intersection(&one));
    if let Some(range) = common {
        assert!(range.start() < range.end());
        assert_eq!(page_offset(range.start()) + page_offset(range.end()), 0);
    }
}

/// @brief The pieces of a range of bytes are all of it, in order, and none of
/// them crosses a page.
///
/// It covers every position, also one that wraps around, and every length up to
/// [`PAGES`] pages. The bound is what makes the loop finite.
#[kani::proof]
#[kani::unwind(6)]
fn pieces_are_all_the_bytes_once() {
    let (position, length): (u64, usize) = (kani::any(), kani::any());
    kani::assume(length <= PAGES * PAGE_BYTES);
    let mut done = 0;
    for piece in pieces(position, length) {
        assert_eq!(piece.buffer.start, done);
        assert!(piece.buffer.end > done && piece.buffer.end <= length);
        assert_eq!(piece.position, position.wrapping_add(wide(done)));
        let size = piece.buffer.end - piece.buffer.start;
        assert!(page_offset(piece.position) + size <= PAGE_BYTES);
        done = piece.buffer.end;
    }
    assert_eq!(done, length);
}
