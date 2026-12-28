/*
 * @file space.rs
 * @brief The address space: operations on mappings and objects.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief The address space: operations on mappings and objects.

use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;

use super::bounds::Bounds;
use super::limit::{Limit, Limits, Pool};
use super::mapping::{Backing, MapError, Mapping, Overlap, Permissions, ProtectError, Search};
use super::object::{Object, ObjectError, ObjectId};
use super::page::{PageSpan, PageTable, ZEROS};
use super::range::{PAGE_SIZE, PageRange, page_number, page_offset, pieces, wide};
use super::recent::Recent;

/// @brief The memory of a program: its mappings, and the objects they point at.
///
/// Cloning it takes a snapshot. See the [module](super) for the whole picture.
#[derive(Clone)]
pub struct AddressSpace {
    /// @brief Which addresses exist.
    pub(super) bounds: Bounds,
    /// @brief What the sample can take from the host.
    limits: Limits,
    /// @brief The mappings by their first address. They do not overlap, and two
    /// that could be one are one.
    mappings: BTreeMap<u64, Mapping>,
    /// @brief The objects that are held or mapped.
    pub(super) objects: BTreeMap<ObjectId, Object>,
    /// @brief The pages that anonymous and private mappings have written, by
    /// the number of their page in the address space. Each one is inside such a
    /// mapping, and before the end of its object.
    pub(super) private: PageTable,
    /// @brief Where the pages that were just used are.
    pub(super) recent: Recent,
    /// @brief Counts the pages of this address space and its clones.
    pub(super) pool: Arc<Pool>,
    /// @brief Name of the next object.
    next_object: u64,
    /// @brief Number of the next private copy.
    pub(super) next_serial: u64,
    /// @brief Generation given by the last change of content.
    generation: u64,
}

impl fmt::Debug for AddressSpace {
    /// @brief Writes the mappings and the size of the rest, not the content.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AddressSpace")
            .field("mappings", &self.mappings.values())
            .field("objects", &self.objects.len())
            .field("pages_in_use", &self.pages_in_use())
            .finish_non_exhaustive()
    }
}

impl AddressSpace {
    /// @brief Makes an address space with nothing in it.
    ///
    /// @param bounds Which addresses exist.
    ///
    /// @param limits What the sample can take from the host.
    ///
    /// @return The address space.
    #[must_use]
    pub fn new(bounds: Bounds, limits: Limits) -> Self {
        Self {
            bounds,
            limits,
            mappings: BTreeMap::new(),
            objects: BTreeMap::new(),
            private: PageTable::default(),
            recent: Recent::default(),
            pool: Pool::new(limits.pages),
            next_object: 0,
            next_serial: 0,
            generation: 0,
        }
    }

    /// @brief Counts the accesses of instructions that had to search for their
    /// page, because it was not among those that were just used.
    ///
    /// @return The count. It says something about the speed and nothing about
    /// the memory.
    pub(crate) const fn searches(&self) -> u64 {
        self.recent.searches()
    }

    /// @brief Gives the bounds.
    ///
    /// @return The value given to [`AddressSpace::new`].
    #[must_use]
    pub const fn bounds(&self) -> Bounds {
        self.bounds
    }

    /// @brief Gives the limits.
    ///
    /// @return The value given to [`AddressSpace::new`].
    #[must_use]
    pub const fn limits(&self) -> Limits {
        self.limits
    }

    /// @brief Counts the pages of content that exist.
    ///
    /// @return The pages of this address space and of all its clones. One that
    /// several of them share counts once.
    #[must_use]
    pub fn pages_in_use(&self) -> usize {
        self.pool.used()
    }

    /// @brief Gives the generation of the last change of content.
    ///
    /// @return While it is the same, and the mappings are too, every page is as
    /// it was.
    pub(crate) const fn generation(&self) -> u64 {
        self.generation
    }

    /// @brief Starts a change of content.
    ///
    /// @return The generation for the pages that change.
    pub(super) const fn next_generation(&mut self) -> u64 {
        // At one write per nanosecond this wraps after five centuries.
        self.generation = self.generation.wrapping_add(1);
        self.generation
    }
}

/// @brief Mappings.
impl AddressSpace {
    /// @brief Lists the mappings in the order of their addresses.
    ///
    /// Two mappings that touch, with the same permissions and a backing that
    /// continues, are one.
    ///
    /// @return The mappings.
    pub fn mappings(&self) -> impl Iterator<Item = &Mapping> {
        self.mappings.values()
    }

    /// @brief Finds the mapping of an address.
    ///
    /// @param address The address.
    ///
    /// @return `None` if nothing is mapped there.
    #[must_use]
    pub fn mapping_at(&self, address: u64) -> Option<&Mapping> {
        let (_, mapping) = self.mappings.range(..=address).next_back()?;
        mapping.range.contains(address).then_some(mapping)
    }

    /// @brief Lists the mappings that end after an address.
    ///
    /// @param address The address.
    ///
    /// @return The mappings in order. The first one may contain the address.
    pub(super) fn mappings_from(&self, address: u64) -> impl Iterator<Item = &Mapping> {
        let first = self
            .mapping_at(address)
            .map_or(address, |mapping| mapping.range.start());
        self.mappings.range(first..).map(|(_, mapping)| mapping)
    }

    /// @brief Looks for a range where nothing is mapped.
    ///
    /// Where a program expects its mappings is a policy of the operating
    /// system. The caller expresses it with the range to look in.
    ///
    /// @param size Size in bytes. It is rounded up to whole pages.
    ///
    /// @param within Where to look. Only the usable addresses in it count.
    ///
    /// @param search Which end to start from.
    ///
    /// @return `None` if there is no such range, or if the size is zero.
    #[must_use]
    pub fn find_free(&self, size: u64, within: PageRange, search: Search) -> Option<PageRange> {
        let size = size
            .checked_next_multiple_of(PAGE_SIZE)
            .filter(|size| *size > 0)?;
        let window = within.intersection(&self.bounds.usable())?;
        let fits =
            |start: u64, end: u64| PageRange::between(start, end).filter(|gap| gap.size() >= size);
        match search {
            Search::BottomUp => {
                let mut floor = window.start();
                for mapping in self.mappings_from(window.start()) {
                    let top = mapping.range.start().min(window.end());
                    if top == window.end() || fits(floor, top).is_some() {
                        break;
                    }
                    floor = mapping.range.end();
                }
                let gap = fits(floor, window.end())?;
                PageRange::new(gap.start(), size).ok()
            }
            Search::TopDown => {
                let mut ceiling = window.end();
                for (_, mapping) in self.mappings.range(..window.end()).rev() {
                    let bottom = mapping.range.end().max(window.start());
                    if bottom == window.start() || fits(bottom, ceiling).is_some() {
                        break;
                    }
                    ceiling = mapping.range.start();
                }
                let gap = fits(window.start(), ceiling)?;
                PageRange::new(gap.end().checked_sub(size)?, size).ok()
            }
        }
    }

    /// @brief Maps a range of addresses.
    ///
    /// The mapping can go past the end of the object. The pages that are
    /// completely past it fault until the object grows.
    ///
    /// @param range Where.
    ///
    /// @param permissions What the program can do there.
    ///
    /// @param backing Where the bytes come from.
    ///
    /// @param overlap What to do with what is already there.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(MapError::OutOfBounds)` The range has addresses that are
    /// not usable.
    ///
    /// @retval `Err(MapError::UnalignedOffset)` The offset is not a multiple of
    /// the page size.
    ///
    /// @retval `Err(MapError::OffsetOverflow)` The offset plus the size does
    /// not fit in 64 bits.
    ///
    /// @retval `Err(MapError::UnknownObject)` The object does not exist.
    ///
    /// @retval `Err(MapError::Occupied)` There is something there and it was
    /// not to be replaced.
    ///
    /// @retval `Err(MapError::Limit)` The mapping is too large, or there are
    /// too many.
    pub fn map(
        &mut self,
        range: PageRange,
        permissions: Permissions,
        backing: Backing,
        overlap: Overlap,
    ) -> Result<(), MapError> {
        if self.bounds.usable().intersection(&range) != Some(range) {
            return Err(MapError::OutOfBounds);
        }
        if range.size() > self.limits.mapping_size {
            return Err(Limit::MappingSize.into());
        }
        if let Some((object, offset)) = backing.object() {
            if page_offset(offset) != 0 {
                return Err(MapError::UnalignedOffset);
            }
            if offset.checked_add(range.size()).is_none() {
                return Err(MapError::OffsetOverflow);
            }
            if !self.objects.contains_key(&object) {
                return Err(MapError::UnknownObject(object));
            }
        }
        if overlap == Overlap::Refuse
            && let Some(part) = self
                .mappings_from(range.start())
                .next()
                .and_then(|mapping| mapping.part(range.start(), range.end()))
        {
            let address = part.range.start();
            return Err(MapError::Occupied { address });
        }
        let mapping = Mapping {
            range,
            permissions,
            backing,
        };
        self.replace(range, &[mapping])?;
        self.private.remove(range.page_numbers());
        Ok(())
    }

    /// @brief Unmaps a range of addresses. It may have parts, or all of it,
    /// where nothing is mapped.
    ///
    /// @param range Where.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(Limit::Mappings)` The range is in the middle of a mapping,
    /// and there cannot be one more.
    pub fn unmap(&mut self, range: PageRange) -> Result<(), Limit> {
        self.replace(range, &[])?;
        self.private.remove(range.page_numbers());
        Ok(())
    }

    /// @brief Changes the permissions of a range of addresses.
    ///
    /// Linux changes the part before the first gap and then returns an error.
    /// The address in [`ProtectError::Unmapped`] is what a caller needs to do
    /// the same.
    ///
    /// @param range Where.
    ///
    /// @param permissions The new permissions.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(ProtectError::Unmapped)` A part of the range is not mapped.
    ///
    /// @retval `Err(ProtectError::Limit)` There would be too many mappings.
    pub fn protect(
        &mut self,
        range: PageRange,
        permissions: Permissions,
    ) -> Result<(), ProtectError> {
        let mut changed = Vec::new();
        let mut address = range.start();
        for mapping in self.mappings_from(range.start()) {
            let Some(part) = mapping.part(address, range.end()) else {
                break;
            };
            if part.range.start() != address {
                break;
            }
            address = part.range.end();
            changed.push(Mapping {
                permissions,
                ..part
            });
        }
        if address < range.end() {
            return Err(ProtectError::Unmapped { address });
        }
        self.replace(range, &changed)?;
        Ok(())
    }

    /// @brief Replaces the mappings of a range. It does not touch the pages.
    ///
    /// @param range Where.
    ///
    /// @param inside What there will be, in order.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(Limit::Mappings)` There would be too many.
    fn replace(&mut self, range: PageRange, inside: &[Mapping]) -> Result<(), Limit> {
        // Those that only touch the range are here because they may have to be
        // joined with what is inside.
        let first = self
            .mappings
            .range(..range.start())
            .next_back()
            .filter(|(_, mapping)| mapping.range.end() >= range.start())
            .map_or(range.start(), |(start, _)| *start);
        let old: Vec<Mapping> = self
            .mappings
            .range(first..=range.end())
            .map(|(_, mapping)| *mapping)
            .collect();

        let below = old
            .iter()
            .filter_map(|mapping| mapping.part(0, range.start()));
        let above = old
            .iter()
            .filter_map(|mapping| mapping.part(range.end(), u64::MAX));
        let mut new: Vec<Mapping> = Vec::new();
        for mapping in below.chain(inside.iter().copied()).chain(above) {
            if let Some(last) = new.last_mut()
                && let Some(joined) = last.joined(&mapping)
            {
                *last = joined;
            } else {
                new.push(mapping);
            }
        }

        let total = self
            .mappings
            .len()
            .saturating_sub(old.len())
            .saturating_add(new.len());
        if total > self.limits.mappings {
            return Err(Limit::Mappings);
        }
        self.recent.clear();

        // The new ones are counted first, so that an object that is in both
        // lists is never without mappings.
        for mapping in &new {
            if let Some(object) = self.object_behind(mapping) {
                object.mappings = object.mappings.saturating_add(1);
            }
        }
        for mapping in &old {
            self.mappings.remove(&mapping.range.start());
            if let Some(object) = self.object_behind(mapping) {
                object.mappings = object.mappings.saturating_sub(1);
            }
            if let Some((object, _)) = mapping.backing.object() {
                self.discard_if_unused(object);
            }
        }
        self.mappings
            .extend(new.iter().map(|mapping| (mapping.range.start(), *mapping)));
        Ok(())
    }

    /// @brief Finds the object behind a mapping.
    ///
    /// @param mapping The mapping.
    ///
    /// @return `None` if it is anonymous.
    fn object_behind(&mut self, mapping: &Mapping) -> Option<&mut Object> {
        let (object, _) = mapping.backing.object()?;
        self.objects.get_mut(&object)
    }
}

/// @brief Objects.
impl AddressSpace {
    /// @brief Creates an object. The caller holds it once.
    ///
    /// @param content Its first bytes, which can be none.
    ///
    /// @return The name of the object.
    ///
    /// @retval `Err(ObjectError::Limit)` There are too many objects, it is too
    /// large, or there are not enough pages.
    pub fn create_object(&mut self, content: &[u8]) -> Result<ObjectId, ObjectError> {
        if self.objects.len() >= self.limits.objects {
            return Err(Limit::Objects.into());
        }
        if wide(content.len()) > self.limits.object_size {
            return Err(Limit::ObjectSize.into());
        }
        let mut reservation = self.pool.reserve(pieces(0, content.len()).count())?;
        let id = ObjectId(self.next_object);
        let mut object = Object::new();
        let generation = self.next_generation();
        object.write(id, 0, content, generation, &mut reservation, |_| ())?;
        self.objects.insert(id, object);
        self.next_object = self.next_object.wrapping_add(1);
        Ok(id)
    }

    /// @brief Holds an object once more, for example for a duplicated
    /// descriptor.
    ///
    /// @param object The object. It can be one that is only mapped.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(ObjectError::Unknown)` The object does not exist.
    pub fn retain_object(&mut self, object: ObjectId) -> Result<(), ObjectError> {
        let state = self.object_mut(object)?;
        state.holds = state.holds.saturating_add(1);
        Ok(())
    }

    /// @brief Undoes one [`AddressSpace::create_object`] or
    /// [`AddressSpace::retain_object`].
    ///
    /// The object disappears when nobody holds it and nothing maps it.
    ///
    /// @param object The object.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(ObjectError::Unknown)` The object does not exist.
    ///
    /// @retval `Err(ObjectError::NotHeld)` It is mapped, and all the holds were
    /// released before.
    pub fn release_object(&mut self, object: ObjectId) -> Result<(), ObjectError> {
        let state = self.object_mut(object)?;
        state.holds = state
            .holds
            .checked_sub(1)
            .ok_or(ObjectError::NotHeld(object))?;
        self.discard_if_unused(object);
        Ok(())
    }

    /// @brief Gives the size of an object.
    ///
    /// @param object The object.
    ///
    /// @return The size in bytes.
    ///
    /// @retval `Err(ObjectError::Unknown)` The object does not exist.
    pub fn object_size(&self, object: ObjectId) -> Result<u64, ObjectError> {
        self.object(object).map(|state| state.size)
    }

    /// @brief Reads bytes of an object, mapped or not.
    ///
    /// @param object The object.
    ///
    /// @param offset Offset of the first byte.
    ///
    /// @param\[out\] buffer Receives the bytes.
    ///
    /// @return How many bytes were read. It is less than the buffer if the
    /// object ends before, and the rest of the buffer is not touched.
    ///
    /// @retval `Err(ObjectError::Unknown)` The object does not exist.
    pub fn read_object(
        &self,
        object: ObjectId,
        offset: u64,
        buffer: &mut [u8],
    ) -> Result<usize, ObjectError> {
        let state = self.object(object)?;
        let available = usize::try_from(state.size.saturating_sub(offset)).unwrap_or(usize::MAX);
        let length = buffer.len().min(available);
        for piece in pieces(offset, length) {
            let page = state.pages.get(page_number(piece.position));
            let source = page
                .map_or(&ZEROS, |page| page.bytes())
                .iter()
                .skip(page_offset(piece.position));
            let target = buffer.get_mut(piece.buffer).unwrap_or_default();
            target
                .iter_mut()
                .zip(source)
                .for_each(|(to, from)| *to = *from);
        }
        Ok(length)
    }

    /// @brief Writes bytes of an object, mapped or not. It grows if they go
    /// past its end, and what is between the old end and the first byte is zero.
    ///
    /// The bytes go to the pages [`PageId::Object`](super::PageId::Object) with
    /// the numbers that correspond to the offset.
    ///
    /// @param object The object.
    ///
    /// @param offset Offset of the first byte.
    ///
    /// @param bytes The bytes. If there are none, nothing happens.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(ObjectError::Unknown)` The object does not exist.
    ///
    /// @retval `Err(ObjectError::Limit)` It would be too large, or there are
    /// not enough pages.
    pub fn write_object(
        &mut self,
        object: ObjectId,
        offset: u64,
        bytes: &[u8],
    ) -> Result<(), ObjectError> {
        self.write_object_with(object, offset, bytes, |_| ())
    }

    /// @brief Writes bytes of an object, and tells which pages they went to.
    ///
    /// Whatever maps the object as shared leads to the same pages. What is
    /// zero because the object grew is not told: [`AddressSpace::object_size`]
    /// says whether it did.
    ///
    /// @param object The object.
    ///
    /// @param offset Offset of the first byte.
    ///
    /// @param bytes The bytes. If there are none, nothing happens.
    ///
    /// @param observe Receives each part of the write, in order. It is not
    /// called if the write is not done.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(ObjectError::Unknown)` The object does not exist.
    ///
    /// @retval `Err(ObjectError::Limit)` It would be too large, or there are
    /// not enough pages.
    pub fn write_object_with(
        &mut self,
        object: ObjectId,
        offset: u64,
        bytes: &[u8],
        observe: impl FnMut(PageSpan),
    ) -> Result<(), ObjectError> {
        let state = self.object(object)?;
        if bytes.is_empty() {
            return Ok(());
        }
        offset
            .checked_add(wide(bytes.len()))
            .filter(|end| *end <= self.limits.object_size)
            .ok_or(Limit::ObjectSize)?;
        let frames = state.frames_to_write(offset, bytes.len());
        let mut reservation = self.pool.reserve(frames)?;
        let generation = self.next_generation();
        self.object_mut(object)?.write(
            object,
            offset,
            bytes,
            generation,
            &mut reservation,
            observe,
        )?;
        Ok(())
    }

    /// @brief Changes the size of an object.
    ///
    /// If it grows, the new bytes are zero, also those that a shared mapping
    /// wrote in the last page after the end. If it shrinks, the pages that are
    /// completely past the new end disappear, also the copies that private
    /// mappings made of them, as on Linux.
    ///
    /// @param object The object.
    ///
    /// @param size The new size in bytes.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(ObjectError::Unknown)` The object does not exist.
    ///
    /// @retval `Err(ObjectError::Limit)` The size is too large. It can also be
    /// that there are no pages left, and the last page has to be cleared after
    /// the end and is shared with a snapshot.
    pub fn resize_object(&mut self, object: ObjectId, size: u64) -> Result<(), ObjectError> {
        let state = self.object(object)?;
        if size > self.limits.object_size {
            return Err(Limit::ObjectSize.into());
        }
        let mut reservation = self.pool.reserve(state.frames_to_resize(size))?;
        let generation = self.next_generation();
        self.recent.clear();
        let state = self.object_mut(object)?;
        state.resize(object, size, generation, &mut reservation)?;
        let pages = state.page_count();
        for mapping in self.mappings.values() {
            if let Backing::Private { object: behind, .. } = mapping.backing
                && behind == object
                && let Some(gone) =
                    PageRange::between(mapping.object_end(pages), mapping.range.end())
            {
                self.private.remove(gone.page_numbers());
            }
        }
        Ok(())
    }

    /// @brief Finds an object.
    ///
    /// @param object Its name.
    ///
    /// @return The object.
    ///
    /// @retval `Err(ObjectError::Unknown)` It does not exist.
    fn object(&self, object: ObjectId) -> Result<&Object, ObjectError> {
        self.objects
            .get(&object)
            .ok_or(ObjectError::Unknown(object))
    }

    /// @brief Finds an object to change it.
    ///
    /// @param object Its name.
    ///
    /// @return The object.
    ///
    /// @retval `Err(ObjectError::Unknown)` It does not exist.
    fn object_mut(&mut self, object: ObjectId) -> Result<&mut Object, ObjectError> {
        self.objects
            .get_mut(&object)
            .ok_or(ObjectError::Unknown(object))
    }

    /// @brief Removes an object that nobody holds and nothing maps.
    ///
    /// @param object Its name.
    fn discard_if_unused(&mut self, object: ObjectId) {
        let unused = |state: &Object| state.holds == 0 && state.mappings == 0;
        if self.objects.get(&object).is_some_and(unused) {
            self.objects.remove(&object);
        }
    }
}
