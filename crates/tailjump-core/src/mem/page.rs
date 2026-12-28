/*
 * @file page.rs
 * @brief Pages of content, their identity, and tables of them.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Pages of content, their identity, and tables of them.

use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ops::Range;

use super::limit::{Charge, Limit, Reservation};
use super::object::ObjectId;
use super::range::PAGE_BYTES;

/// @brief The content of a page.
pub(super) type Bytes = [u8; PAGE_BYTES];

/// @brief The content of every page that was never written.
pub(super) static ZEROS: Bytes = [0; PAGE_BYTES];

/// @brief Which page an address leads to, whatever the address is.
///
/// It plays the role of a physical address. Two mappings of one object lead to
/// the same page, and the page keeps its identity when it is unmapped and
/// mapped again somewhere else. A private copy is another page than the one it
/// was copied from.
///
/// An identity is never used again for another page within one history. A
/// snapshot starts from the same identities, and after it the two histories can
/// give the same new identity to different pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PageId {
    /// @brief The page of zeros behind all anonymous memory that was never
    /// written.
    Zero,
    /// @brief A page of an object.
    Object {
        /// @brief The object.
        object: ObjectId,
        /// @brief Offset in the object divided by the page size.
        index: u64,
    },
    /// @brief The copy that a private mapping made when it was written.
    Private {
        /// @brief Number of the copy.
        serial: u64,
    },
}

/// @brief A page and the state of its content.
///
/// Within one history, two equal values mean equal content. That makes it a key
/// for what was computed from the content, such as decoded instructions. It
/// does not hold across a restored snapshot: a cache with this key has to be
/// emptied, or stored in the snapshot, when the history changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PageVersion {
    /// @brief The page.
    pub page: PageId,
    /// @brief Grows with each write to the page. The numbers are not
    /// consecutive.
    pub generation: u64,
}

/// @brief The part of an access that falls in one page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PageSpan {
    /// @brief The page, and its generation after the access.
    pub version: PageVersion,
    /// @brief Position of the first byte in the page.
    pub offset: usize,
    /// @brief Number of bytes.
    pub length: usize,
    /// @brief The page this one was copied from, if this access made the copy.
    /// What is known about the bytes of that page is also true for those of
    /// this one that the access did not write.
    pub copied_from: Option<PageId>,
}

/// @brief The memory of a page. It is shared between snapshots.
struct Frame {
    /// @brief The content.
    bytes: Bytes,
    /// @brief Keeps the page in the count of the pool.
    _charge: Charge,
}

impl Frame {
    /// @brief Makes a page.
    ///
    /// @param bytes The content.
    ///
    /// @param charge What pays for it.
    ///
    /// @return The page.
    fn new(bytes: &Bytes, charge: Charge) -> Arc<Self> {
        Arc::new(Self {
            bytes: *bytes,
            _charge: charge,
        })
    }
}

/// @brief A page in a table.
#[derive(Clone)]
pub(super) struct Page {
    /// @brief Its identity and generation.
    pub version: PageVersion,
    /// @brief Its memory.
    frame: Arc<Frame>,
}

impl Page {
    /// @brief Gives the content.
    ///
    /// @return The bytes.
    pub fn bytes(&self) -> &Bytes {
        &self.frame.bytes
    }
}

/// @brief A write inside one page.
pub(super) struct Patch<'a> {
    /// @brief Position of the first byte in the page.
    pub offset: usize,
    /// @brief The new bytes. They do not go past the end of the page.
    pub bytes: &'a [u8],
    /// @brief Generation of the page after the write.
    pub generation: u64,
}

/// @brief Pages by number. A page that is not here was never written.
///
/// A page keeps its position from the moment it is made until it is removed,
/// also when its content is separated from a snapshot. So a position that was
/// found once leads to the page without a search.
#[derive(Clone, Default)]
pub(super) struct PageTable {
    /// @brief The position of each page.
    positions: BTreeMap<u64, usize>,
    /// @brief The pages, and the positions that are free.
    pages: Vec<Option<Page>>,
    /// @brief The positions that are free.
    free: Vec<usize>,
}

impl PageTable {
    /// @brief Looks for a page.
    ///
    /// @param number Its number.
    ///
    /// @return `None` if it was never written.
    pub fn get(&self, number: u64) -> Option<&Page> {
        self.at(self.position(number)?)
    }

    /// @brief Finds the position of a page.
    ///
    /// @param number Its number.
    ///
    /// @return `None` if it was never written.
    pub fn position(&self, number: u64) -> Option<usize> {
        self.positions.get(&number).copied()
    }

    /// @brief Gives the page at a position.
    ///
    /// @param position What [`PageTable::position`] gave.
    ///
    /// @return `None` if it was removed.
    #[inline]
    pub fn at(&self, position: usize) -> Option<&Page> {
        self.pages.get(position)?.as_ref()
    }

    /// @brief Finds the first page of a range that was written.
    ///
    /// @param numbers Numbers of the pages. The start is not above the end.
    ///
    /// @return Its number, or `None` if there is none.
    pub fn first(&self, numbers: Range<u64>) -> Option<u64> {
        let (number, _) = self.positions.range(numbers).next()?;
        Some(*number)
    }

    /// @brief Tells whether a write to a page needs new memory.
    ///
    /// @param number Number of the page.
    ///
    /// @return `true` if the page does not exist or a snapshot also has it.
    pub fn needs_frame(&self, number: u64) -> bool {
        self.get(number)
            .is_none_or(|page| Arc::strong_count(&page.frame) > 1)
    }

    /// @brief Writes inside a page.
    ///
    /// @param number Number of the page.
    ///
    /// @param id Identity of the page if it has to be made.
    ///
    /// @param base Content of the page before the write if it has to be made.
    ///
    /// @param patch The write.
    ///
    /// @param reservation Pays for the memory. One page is enough.
    ///
    /// @return The identity and the generation of the page.
    ///
    /// @retval `Err(Limit::Pages)` Memory is needed and the reservation is
    /// empty. Nothing was written.
    pub fn write(
        &mut self,
        number: u64,
        id: PageId,
        base: &Bytes,
        patch: &Patch,
        reservation: &mut Reservation,
    ) -> Result<PageVersion, Limit> {
        let position = self.position(number);
        if let Some(version) = position.and_then(|position| self.write_at(position, patch)) {
            return Ok(version);
        }
        let old = position.and_then(|position| self.at(position));
        let page = Page {
            version: old.map_or(
                PageVersion {
                    page: id,
                    generation: patch.generation,
                },
                |old| old.version,
            ),
            frame: Frame::new(old.map_or(base, Page::bytes), reservation.take()?),
        };
        let version = page.version;
        let position = position.or_else(|| self.free.pop()).unwrap_or_else(|| {
            self.pages.push(None);
            self.pages.len().saturating_sub(1)
        });
        if let Some(place) = self.pages.get_mut(position) {
            *place = Some(page);
        }
        self.positions.insert(number, position);
        // The page is new, so no snapshot has it.
        Ok(self.write_at(position, patch).unwrap_or(version))
    }

    /// @brief Writes inside a page that exists and that no snapshot has.
    ///
    /// @param position Position of the page.
    ///
    /// @param patch The write.
    ///
    /// @return The identity and the generation of the page, or `None` if the
    /// page needs new memory or the write is not inside it. Nothing was written
    /// then.
    #[inline]
    pub fn write_at(&mut self, position: usize, patch: &Patch) -> Option<PageVersion> {
        let page = self.pages.get_mut(position)?.as_mut()?;
        Arc::get_mut(&mut page.frame)?
            .bytes
            .get_mut(patch.offset..)?
            .get_mut(..patch.bytes.len())?
            .copy_from_slice(patch.bytes);
        page.version.generation = patch.generation;
        Some(page.version)
    }

    /// @brief Removes the pages of a range.
    ///
    /// @param numbers Numbers of the pages. The start is not above the end.
    pub fn remove(&mut self, numbers: Range<u64>) {
        for (_, position) in self.positions.extract_if(numbers, |_, _| true) {
            if let Some(place) = self.pages.get_mut(position) {
                *place = None;
            }
            self.free.push(position);
        }
    }

    /// @brief Removes the pages from one onwards.
    ///
    /// @param number Number of the first page to remove.
    pub fn truncate(&mut self, number: u64) {
        self.remove(number..u64::MAX);
    }
}
