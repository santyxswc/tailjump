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
use alloc::collections::btree_map::Entry;
use alloc::sync::Arc;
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
#[derive(Clone, Default)]
pub(super) struct PageTable(BTreeMap<u64, Page>);

impl PageTable {
    /// @brief Looks for a page.
    ///
    /// @param number Its number.
    ///
    /// @return `None` if it was never written.
    pub fn get(&self, number: u64) -> Option<&Page> {
        self.0.get(&number)
    }

    /// @brief Finds the first page of a range that was written.
    ///
    /// @param numbers Numbers of the pages. The start is not above the end.
    ///
    /// @return Its number, or `None` if there is none.
    pub fn first(&self, numbers: Range<u64>) -> Option<u64> {
        self.0.range(numbers).next().map(|(number, _)| *number)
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
        let page = match self.0.entry(number) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(Page {
                version: PageVersion {
                    page: id,
                    generation: patch.generation,
                },
                frame: Frame::new(base, reservation.take()?),
            }),
        };
        if Arc::get_mut(&mut page.frame).is_none() {
            page.frame = Frame::new(page.bytes(), reservation.take()?);
        }
        page.version.generation = patch.generation;
        if let Some(target) = Arc::get_mut(&mut page.frame)
            .and_then(|frame| frame.bytes.get_mut(patch.offset..))
            .and_then(|rest| rest.get_mut(..patch.bytes.len()))
        {
            target.copy_from_slice(patch.bytes);
        }
        Ok(page.version)
    }

    /// @brief Removes the pages of a range.
    ///
    /// @param numbers Numbers of the pages. The start is not above the end.
    pub fn remove(&mut self, numbers: Range<u64>) {
        self.0.extract_if(numbers, |_, _| true).for_each(drop);
    }

    /// @brief Removes the pages from one onwards.
    ///
    /// @param number Number of the first page to remove.
    pub fn truncate(&mut self, number: u64) {
        drop(self.0.split_off(&number));
    }
}
