/*
 * @file range.rs
 * @brief Page-aligned ranges, and the split of a byte range into pages.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Page-aligned ranges, and the split of a byte range into pages.

use core::error::Error;
use core::fmt;
use core::iter;
use core::ops::Range;

#[cfg(kani)]
mod proofs;

/// @brief Size of a page in bytes, as in the smallest page of x86-64.
pub const PAGE_SIZE: u64 = 4096;

/// @brief [`PAGE_SIZE`] with the type of a slice length.
pub(super) const PAGE_BYTES: usize = 4096;

/// @brief Converts a length to 64 bits.
///
/// @param length The length.
///
/// @return The same number. `usize` has at most 64 bits on every host.
pub(super) fn wide(length: usize) -> u64 {
    u64::try_from(length).unwrap_or(u64::MAX)
}

/// @brief Number of the page that contains an address or an offset.
///
/// @param position Address or offset.
///
/// @return The position divided by the page size.
pub(super) const fn page_number(position: u64) -> u64 {
    position >> 12
}

/// @brief Position of an address or an offset inside its page.
///
/// @param position Address or offset.
///
/// @return The low 12 bits.
pub(super) fn page_offset(position: u64) -> usize {
    let [low, high, ..] = position.to_le_bytes();
    usize::from(u16::from_le_bytes([low, high & 0x0f]))
}

/// @brief The part of a byte range that falls in one page.
pub(super) struct Piece {
    /// @brief Address or offset of its first byte.
    pub position: u64,
    /// @brief Place of its bytes in the buffer of the caller.
    pub buffer: Range<usize>,
}

/// @brief Splits a byte range where it crosses from a page to the next one.
///
/// @param position Address or offset of the first byte.
///
/// @param length Number of bytes.
///
/// @return The parts in order. There are none if the length is zero.
pub(super) fn pieces(position: u64, length: usize) -> impl Iterator<Item = Piece> {
    let mut done = 0_usize;
    iter::from_fn(move || {
        let left = length.checked_sub(done).filter(|left| *left > 0)?;
        let position = position.wrapping_add(wide(done));
        let room = PAGE_BYTES.saturating_sub(page_offset(position));
        let end = done.saturating_add(left.min(room));
        let buffer = done..end;
        done = end;
        Some(Piece { position, buffer })
    })
}

/// @brief A range of whole pages that is not empty and does not wrap around.
///
/// Every operation on mappings takes one, so none of them has to deal with a
/// range that makes no sense.
///
/// ```
/// use tailjump_core::mem::{PageRange, RangeError};
///
/// let range = PageRange::new(0x40_0000, 0x2000)?;
/// assert_eq!((range.start(), range.end(), range.size()), (0x40_0000, 0x40_2000, 0x2000));
/// assert_eq!(PageRange::covering(0x40_0fff, 2)?, range);
/// assert_eq!(PageRange::new(0x40_0000, 0), Err(RangeError::Empty));
/// # Ok::<(), RangeError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PageRange {
    /// @brief First address.
    start: u64,
    /// @brief First address after the range.
    end: u64,
}

impl PageRange {
    /// @brief Makes a range from its first address and its size.
    ///
    /// @param start First address, a multiple of the page size.
    ///
    /// @param size Size in bytes, a multiple of the page size.
    ///
    /// @return The range.
    ///
    /// @retval `Err(RangeError::Unaligned)` One of them is not a multiple.
    ///
    /// @retval `Err(RangeError::Empty)` The size is zero.
    ///
    /// @retval `Err(RangeError::Overflow)` The end does not fit in 64 bits. The
    /// last page of the 64-bit space cannot be part of a range.
    pub fn new(start: u64, size: u64) -> Result<Self, RangeError> {
        if page_offset(start) != 0 || page_offset(size) != 0 {
            return Err(RangeError::Unaligned);
        }
        if size == 0 {
            return Err(RangeError::Empty);
        }
        let end = start.checked_add(size).ok_or(RangeError::Overflow)?;
        Ok(Self { start, end })
    }

    /// @brief Makes the smallest range that contains some bytes.
    ///
    /// @param address Address of the first byte.
    ///
    /// @param size Number of bytes.
    ///
    /// @return The range.
    ///
    /// @retval `Err(RangeError::Empty)` The size is zero.
    ///
    /// @retval `Err(RangeError::Overflow)` The end does not fit in 64 bits.
    pub fn covering(address: u64, size: u64) -> Result<Self, RangeError> {
        if size == 0 {
            return Err(RangeError::Empty);
        }
        let end = address
            .checked_add(size)
            .and_then(|end| end.checked_next_multiple_of(PAGE_SIZE))
            .ok_or(RangeError::Overflow)?;
        let start = address & !0xfff;
        Ok(Self { start, end })
    }

    /// @brief Gives the first address.
    ///
    /// @return A multiple of the page size.
    #[must_use]
    pub const fn start(&self) -> u64 {
        self.start
    }

    /// @brief Gives the first address after the range.
    ///
    /// @return A multiple of the page size, above the start.
    #[must_use]
    pub const fn end(&self) -> u64 {
        self.end
    }

    /// @brief Gives the size.
    ///
    /// @return The number of bytes, which is not zero.
    #[must_use]
    pub const fn size(&self) -> u64 {
        self.end.saturating_sub(self.start)
    }

    /// @brief Tells whether an address is in the range.
    ///
    /// @param address The address.
    ///
    /// @return `true` if it is.
    #[must_use]
    pub const fn contains(&self, address: u64) -> bool {
        self.start <= address && address < self.end
    }

    /// @brief Gives the part that two ranges have in common.
    ///
    /// @param other The other range.
    ///
    /// @return `None` if they have no page in common.
    #[must_use]
    pub fn intersection(&self, other: &Self) -> Option<Self> {
        Self::between(self.start.max(other.start), self.end.min(other.end))
    }

    /// @brief Makes a range from two addresses that are already aligned.
    ///
    /// @param start First address.
    ///
    /// @param end First address after the range.
    ///
    /// @return `None` if there is nothing between them.
    pub(super) fn between(start: u64, end: u64) -> Option<Self> {
        (start < end).then_some(Self { start, end })
    }

    /// @brief Gives the numbers of the pages.
    ///
    /// @return A range that is not empty.
    pub(super) const fn page_numbers(&self) -> Range<u64> {
        page_number(self.start)..page_number(self.end)
    }
}

impl fmt::Display for PageRange {
    /// @brief Writes the two addresses in hexadecimal, the end excluded.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#x}-{:#x}", self.start, self.end)
    }
}

/// @brief Why some numbers do not describe a range of pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum RangeError {
    /// @brief The start or the size is not a multiple of the page size.
    Unaligned,
    /// @brief The range has no bytes.
    Empty,
    /// @brief The range goes past the end of the 64-bit space.
    Overflow,
}

impl fmt::Display for RangeError {
    /// @brief Writes a sentence that explains the error.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unaligned => "the range is not made of whole pages",
            Self::Empty => "the range is empty",
            Self::Overflow => "the range goes past the end of the 64-bit address space",
        })
    }
}

impl Error for RangeError {}
