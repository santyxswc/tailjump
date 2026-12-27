/*
 * @file object.rs
 * @brief Objects made of bytes: files, and memory that is shared.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Objects made of bytes: files, and memory that is shared.

use core::error::Error;
use core::fmt;

use super::limit::{Limit, Reservation};
use super::page::{PageId, PageSpan, PageTable, PageVersion, Patch, ZEROS};
use super::range::{PAGE_SIZE, page_number, page_offset, pieces, wide};

/// @brief Names an object of an address space.
///
/// It is not used again after the object is gone. It is only valid in the
/// address space that gave it, and in the snapshots taken from then on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ObjectId(pub(super) u64);

impl ObjectId {
    /// @brief Gives a number for the object, for example to show it as an inode.
    ///
    /// @return The number. No other object of the address space has it.
    #[must_use]
    pub const fn number(self) -> u64 {
        self.0
    }
}

impl fmt::Display for ObjectId {
    /// @brief Writes the number of the object.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// @brief Why an operation on an object was not done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ObjectError {
    /// @brief There is no such object, or not any more.
    Unknown(ObjectId),
    /// @brief The object is only alive because it is mapped, so there is no
    /// hold to release.
    NotHeld(ObjectId),
    /// @brief A limit would be exceeded.
    Limit(Limit),
}

impl fmt::Display for ObjectError {
    /// @brief Writes a sentence that explains the error.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(object) => write!(f, "there is no object {object}"),
            Self::NotHeld(object) => write!(f, "nobody holds object {object}"),
            Self::Limit(limit) => limit.fmt(f),
        }
    }
}

impl Error for ObjectError {}

impl From<Limit> for ObjectError {
    /// @brief Wraps a limit.
    ///
    /// @param limit The limit.
    ///
    /// @return The error.
    fn from(limit: Limit) -> Self {
        Self::Limit(limit)
    }
}

/// @brief The state of an object.
#[derive(Clone)]
pub(super) struct Object {
    /// @brief Size in bytes.
    pub size: u64,
    /// @brief The pages that were written. The others are zeros.
    pub pages: PageTable,
    /// @brief How many times it was created or retained and not released.
    pub holds: u64,
    /// @brief How many mappings point at it.
    pub mappings: u64,
    /// @brief Generation of the pages that are not in the table.
    absent_generation: u64,
}

impl Object {
    /// @brief Makes an empty object that is held once.
    ///
    /// @return The object.
    pub fn new() -> Self {
        Self {
            size: 0,
            pages: PageTable::default(),
            holds: 1,
            mappings: 0,
            absent_generation: 0,
        }
    }

    /// @brief Gives the number of pages, counting the last one if it is not
    /// full.
    ///
    /// @return The first page number that is past the end.
    pub const fn page_count(&self) -> u64 {
        self.size.div_ceil(PAGE_SIZE)
    }

    /// @brief Gives the identity and the generation of a page.
    ///
    /// @param object Name of this object.
    ///
    /// @param index Number of the page.
    ///
    /// @return The version, also if the page was never written.
    pub fn version(&self, object: ObjectId, index: u64) -> PageVersion {
        self.pages.get(index).map_or(
            PageVersion {
                page: PageId::Object { object, index },
                generation: self.absent_generation,
            },
            |page| page.version,
        )
    }

    /// @brief Finds the page with bytes that must be zero after a resize.
    ///
    /// A shared mapping can write after the end of the object, in its last
    /// page. Those bytes do not become part of the object when it grows.
    ///
    /// @param end The old size or the new one, whichever is lower.
    ///
    /// @return `None` if there is nothing to clear.
    fn dirty_tail(&self, end: u64) -> Option<u64> {
        let offset = page_offset(end);
        let index = page_number(end);
        let mut tail = self.pages.get(index)?.bytes().iter().skip(offset);
        (offset > 0 && tail.any(|byte| *byte != 0)).then_some(index)
    }

    /// @brief Counts the memory that [`Object::resize`] needs.
    ///
    /// @param size The new size.
    ///
    /// @return A number of pages, zero or one.
    pub fn frames_to_resize(&self, size: u64) -> usize {
        let tail = self.dirty_tail(self.size.min(size));
        usize::from(tail.is_some_and(|index| self.pages.needs_frame(index)))
    }

    /// @brief Changes the size. New bytes are zero.
    ///
    /// @param object Name of this object.
    ///
    /// @param size The new size.
    ///
    /// @param generation Generation of the pages that change.
    ///
    /// @param reservation Pays for the memory.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(Limit::Pages)` The reservation is too small.
    pub fn resize(
        &mut self,
        object: ObjectId,
        size: u64,
        generation: u64,
        reservation: &mut Reservation,
    ) -> Result<(), Limit> {
        let end = self.size.min(size);
        if let Some(index) = self.dirty_tail(end) {
            let offset = page_offset(end);
            let patch = Patch {
                offset,
                bytes: ZEROS.get(offset..).unwrap_or_default(),
                generation,
            };
            let id = PageId::Object { object, index };
            self.pages.write(index, id, &ZEROS, &patch, reservation)?;
        }
        if size < self.size {
            self.pages.truncate(size.div_ceil(PAGE_SIZE));
            self.absent_generation = generation;
        }
        self.size = size;
        Ok(())
    }

    /// @brief Counts the memory that [`Object::write`] needs.
    ///
    /// @param offset Offset of the first byte.
    ///
    /// @param length Number of bytes, not zero.
    ///
    /// @return A number of pages.
    pub fn frames_to_write(&self, offset: u64, length: usize) -> usize {
        let written = pieces(offset, length)
            .filter(|piece| self.pages.needs_frame(page_number(piece.position)))
            .count();
        // The object grows first. The page where it ended is one more, unless
        // the write also covers it.
        let end = offset.saturating_add(wide(length));
        let grows = end > self.size && page_number(self.size) < page_number(offset);
        let tail = if grows { self.frames_to_resize(end) } else { 0 };
        written.saturating_add(tail)
    }

    /// @brief Writes bytes, and grows the object if they go past its end.
    ///
    /// @param object Name of this object.
    ///
    /// @param offset Offset of the first byte.
    ///
    /// @param bytes The bytes, at least one.
    ///
    /// @param generation Generation of the pages that change.
    ///
    /// @param reservation Pays for the memory.
    ///
    /// @param observe Receives each part of the write, in order.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(Limit::Pages)` The reservation is too small.
    pub fn write(
        &mut self,
        object: ObjectId,
        offset: u64,
        bytes: &[u8],
        generation: u64,
        reservation: &mut Reservation,
        mut observe: impl FnMut(PageSpan),
    ) -> Result<(), Limit> {
        let end = offset.saturating_add(wide(bytes.len()));
        if end > self.size {
            self.resize(object, end, generation, reservation)?;
        }
        for piece in pieces(offset, bytes.len()) {
            let index = page_number(piece.position);
            let (offset, length) = (page_offset(piece.position), piece.buffer.len());
            let patch = Patch {
                offset,
                bytes: bytes.get(piece.buffer).unwrap_or_default(),
                generation,
            };
            let id = PageId::Object { object, index };
            let version = self.pages.write(index, id, &ZEROS, &patch, reservation)?;
            observe(PageSpan {
                version,
                offset,
                length,
                copied_from: None,
            });
        }
        Ok(())
    }
}
