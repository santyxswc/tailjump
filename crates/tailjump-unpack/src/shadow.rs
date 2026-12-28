/*
 * @file shadow.rs
 * @brief What is known about each byte that was written, by physical page.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief What is known about each byte that was written, by physical page.
//!
//! A byte of the shadow has the layer of the byte of memory in its six lower
//! bits, and two marks above them. Zero is a byte that was in the image of the
//! file. Pages where every byte is zero are not stored.

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use alloc::vec::Vec;

use tailjump_core::mem::{AddressSpace, ObjectId, PAGE_SIZE, PageId, PageRange, PageSpan};

/// @brief Size of a page, for the arrays.
pub(crate) const PAGE_BYTES: usize = 4096;

/// @brief The byte was executed since it was written.
pub(crate) const EXECUTED: u8 = 0x80;

/// @brief The byte was written after the last frame of its layer started. It
/// only counts if that was not after [`Shadow::frame`].
pub(crate) const FRESH: u8 = 0x40;

/// @brief The bits of the layer.
pub(crate) const LAYER: u8 = 0x3f;

/// @brief How many values [`LAYER`] can have.
pub(crate) const LAYERS: usize = 64;

/// @brief Places of the table that remembers recent pages. It is indexed with
/// the lowest byte of the number of the page.
const RECENT: usize = 256;

/// @brief What the marks of a page take, with the rest of [`Shadow`] rounded up.
const MARKS_COST: usize = PAGE_BYTES + 256;

/// @brief What the epochs of a page take.
const EPOCHS_COST: usize = 2 * PAGE_BYTES;

/// @brief The frames so far. A frame of a layer starts when something that was
/// written after the one before is executed.
#[derive(Clone)]
pub(crate) struct Frames {
    /// @brief How many started, of all the layers.
    now: u32,
    /// @brief The value of that count when the last one of each layer started.
    last: [u32; LAYERS],
}

impl Frames {
    /// @brief No frame yet.
    ///
    /// @return The frames.
    pub const fn new() -> Self {
        Self {
            now: 0,
            last: [0; LAYERS],
        }
    }

    /// @brief Starts a frame.
    ///
    /// @param layer Its layer.
    pub fn start(&mut self, layer: u8) {
        self.now = self.now.saturating_add(1);
        if let Some(last) = self.last.get_mut(usize::from(layer & LAYER)) {
            *last = self.now;
        }
    }

    /// @brief Tells whether a frame of a layer started after a moment.
    ///
    /// @param layer The layer.
    ///
    /// @param moment The moment, a value of [`Shadow::frame`].
    ///
    /// @return `true` if one did.
    pub fn started_after(&self, layer: u8, moment: u32) -> bool {
        self.last
            .get(usize::from(layer & LAYER))
            .is_some_and(|last| *last > moment)
    }
}

/// @brief The budget of shadow memory is exhausted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Full;

/// @brief The last instruction that wrote bytes of a layer in a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Writer {
    /// @brief The layer of the bytes.
    layer: u8,
    /// @brief Address of the instruction.
    pub instruction: u64,
    /// @brief The epoch in which it wrote them.
    pub epoch: u16,
}

/// @brief What is known about the bytes of a page.
#[derive(Clone)]
pub(crate) struct Shadow {
    /// @brief The layer and the marks of each byte.
    pub bytes: [u8; PAGE_BYTES],
    /// @brief When each executed byte was executed for the first time. It exists
    /// once something in the page was executed.
    epochs: Option<Box<[u16; PAGE_BYTES]>>,
    /// @brief The last address where the page was seen.
    pub address: Option<u64>,
    /// @brief The value of [`Frames::now`] when the marks [`FRESH`] were looked
    /// at for the last time.
    pub frame: u32,
    /// @brief Who wrote here, by the lowest bits of the layer.
    writers: [Option<Writer>; 4],
}

impl Shadow {
    /// @brief A page whose bytes have all the same layer.
    ///
    /// @param layer The layer.
    ///
    /// @return The page.
    const fn new(layer: u8) -> Self {
        Self {
            bytes: [layer; PAGE_BYTES],
            epochs: None,
            address: None,
            frame: 0,
            writers: [None; 4],
        }
    }

    /// @brief Forgets the marks [`FRESH`] of the layers that started a frame
    /// since the last time.
    ///
    /// @param frames The frames.
    fn refresh(&mut self, frames: &Frames) {
        if self.frame != frames.now {
            for byte in &mut self.bytes {
                if *byte & FRESH != 0 && frames.started_after(*byte, self.frame) {
                    *byte &= !FRESH;
                }
            }
            self.frame = frames.now;
        }
    }

    /// @brief Records a write.
    ///
    /// @param place Position of the first byte, and number of bytes.
    ///
    /// @param layer The layer that they have now.
    ///
    /// @param writer Address of who wrote them, and the current epoch.
    ///
    /// @param frames The frames.
    ///
    /// @return The layer of the executed code that was there, or 0 if there was
    /// none.
    #[inline]
    pub fn write(
        &mut self,
        (offset, length): (usize, usize),
        layer: u8,
        (instruction, epoch): (u64, u16),
        frames: &Frames,
    ) -> u8 {
        self.refresh(frames);
        let mut lost = 0;
        let end = offset.saturating_add(length);
        for byte in self.bytes.get_mut(offset..end).unwrap_or_default() {
            if *byte & EXECUTED != 0 {
                lost = *byte & LAYER;
            }
            *byte = layer | FRESH;
        }
        if let Some(writer) = self.writers.get_mut(usize::from(layer & 3)) {
            *writer = Some(Writer {
                layer,
                instruction,
                epoch,
            });
        }
        lost
    }

    /// @brief Gives the last instruction that wrote bytes of a layer here.
    ///
    /// @param layer The layer.
    ///
    /// @return The instruction, or `None` if it is not known.
    pub fn writer(&self, layer: u8) -> Option<Writer> {
        self.writers
            .iter()
            .flatten()
            .find(|writer| writer.layer == layer)
            .copied()
    }

    /// @brief Gives the epoch in which a byte was executed for the first time.
    ///
    /// @param offset Position of the byte.
    ///
    /// @return The epoch, 0 if it was never executed.
    #[inline]
    pub fn epoch(&self, offset: usize) -> u16 {
        self.epochs
            .as_ref()
            .and_then(|epochs| epochs.get(offset))
            .copied()
            .unwrap_or_default()
    }

    /// @brief Marks the generated bytes of an instruction as executed.
    ///
    /// @param offset Position of the first byte.
    ///
    /// @param length Number of bytes.
    ///
    /// @param epoch The current epoch.
    ///
    /// @return How many were not marked before.
    fn execute(&mut self, offset: usize, length: usize, epoch: u16) -> u64 {
        let epochs = self.epochs.get_or_insert_with(|| Box::new([0; PAGE_BYTES]));
        let bytes = self.bytes.iter_mut().zip(epochs.iter_mut());
        let mut count: u64 = 0;
        for (byte, first) in bytes.skip(offset).take(length) {
            if *byte & LAYER != 0 && *byte & EXECUTED == 0 {
                *byte = (*byte | EXECUTED) & !FRESH;
                *first = epoch;
                count = count.saturating_add(1);
            }
        }
        count
    }
}

/// @brief Where the shadow of an address is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// @brief It has to be looked for with the memory at hand.
    Unknown,
    /// @brief The page has none: all of it comes from the image.
    Untracked,
    /// @brief The slot.
    Tracked(usize),
}

/// @brief A page that was used recently.
#[derive(Debug, Clone, Copy)]
struct Recent {
    /// @brief Its address divided by the page size.
    number: u64,
    /// @brief The page that is there.
    page: PageId,
    /// @brief What was found.
    place: Place,
    /// @brief The entry is valid if this is [`Shadows::generation`].
    generation: u64,
}

/// @brief The shadow of every page that has generated bytes.
///
/// A clone shares the pages until one of the two changes them.
#[derive(Clone)]
pub(crate) struct Shadows {
    /// @brief The slot of each page.
    index: BTreeMap<PageId, usize>,
    /// @brief The pages.
    slots: Vec<Option<Arc<Shadow>>>,
    /// @brief The slots that are empty.
    free: Vec<usize>,
    /// @brief The objects that the sample mapped, and the layer of what they
    /// have that nobody was seen writing.
    objects: BTreeMap<ObjectId, u8>,
    /// @brief The objects of the image. They are never in the other table.
    image: BTreeSet<ObjectId>,
    /// @brief Pages by their address, to avoid most searches.
    recent: Vec<Recent>,
    /// @brief Grows when the table of recent pages has to be forgotten.
    generation: u64,
    /// @brief Bytes in use.
    used: usize,
    /// @brief Most bytes in use.
    limit: usize,
}

impl Shadows {
    /// @brief Makes an empty shadow.
    ///
    /// @param limit Most bytes that it can take.
    ///
    /// @param image The objects of the image.
    ///
    /// @return The shadow.
    pub fn new(limit: usize, image: BTreeSet<ObjectId>) -> Self {
        let nothing = Recent {
            number: 0,
            page: PageId::Zero,
            place: Place::Unknown,
            generation: 0,
        };
        Self {
            index: BTreeMap::new(),
            slots: Vec::new(),
            free: Vec::new(),
            objects: BTreeMap::new(),
            image,
            recent: alloc::vec![nothing; RECENT],
            generation: 1,
            used: 0,
            limit,
        }
    }

    /// @brief Forgets which page is at each address. It is needed after anything
    /// that can change the mappings.
    pub fn forget(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }

    /// @brief Looks for the shadow of an address among the recent ones.
    ///
    /// @param number The address divided by the page size.
    ///
    /// @return Where it is.
    #[inline]
    pub fn find(&self, number: u64) -> Place {
        let [low, ..] = number.to_le_bytes();
        match self.recent.get(usize::from(low)) {
            Some(recent) if recent.number == number && recent.generation == self.generation => {
                recent.place
            }
            _ => Place::Unknown,
        }
    }

    /// @brief Remembers which page is at an address.
    ///
    /// @param number The address divided by the page size.
    ///
    /// @param page The page.
    ///
    /// @param place Its shadow.
    fn remember(&mut self, number: u64, page: PageId, place: Place) {
        let [low, ..] = number.to_le_bytes();
        if let Some(recent) = self.recent.get_mut(usize::from(low)) {
            *recent = Recent {
                number,
                page,
                place,
                generation: self.generation,
            };
        }
    }

    /// @brief Looks for the shadow of an address in the memory, and remembers it.
    ///
    /// @param number The address divided by the page size.
    ///
    /// @param page The page that is there.
    ///
    /// @return Nothing. The next search finds it.
    ///
    /// @retval `Err(Full)` The page needs a shadow and there is no room.
    pub fn resolve(&mut self, number: u64, page: PageId) -> Result<(), Full> {
        let place = if let Some(slot) = self.index.get(&page) {
            Place::Tracked(*slot)
        } else if self.base(page) == 0 {
            Place::Untracked
        } else {
            Place::Tracked(self.create(page, None)?)
        };
        self.remember(number, page, place);
        Ok(())
    }

    /// @brief The layer of the bytes of a page that nobody was seen writing.
    ///
    /// @param page The page.
    ///
    /// @return The layer.
    fn base(&self, page: PageId) -> u8 {
        match page {
            PageId::Object { object, .. } => self.objects.get(&object).copied().unwrap_or_default(),
            PageId::Zero | PageId::Private { .. } => 0,
        }
    }

    /// @brief Records that the sample mapped an object, such as a file.
    ///
    /// @param object The object.
    ///
    /// @param layer The layer of its content, if it was not known yet.
    pub fn adopt(&mut self, object: ObjectId, layer: u8) {
        if !self.image.contains(&object) {
            self.objects.entry(object).or_insert(layer);
        }
    }

    /// @brief Forgets what was written in an object from a position on. It is
    /// for objects that were made empty, and not for files that had something.
    ///
    /// @param object The object.
    ///
    /// @param from The position.
    pub fn cut(&mut self, object: ObjectId, from: u64) {
        let (first, offset) = split(from);
        let pages = PageId::Object {
            object,
            index: first,
        }..=PageId::Object {
            object,
            index: u64::MAX,
        };
        let found: Vec<(PageId, usize)> = self
            .index
            .range(pages)
            .map(|(page, slot)| (*page, *slot))
            .collect();
        for (page, slot) in found {
            let partial = matches!(page, PageId::Object { index, .. } if index == first);
            if partial && offset > 0 {
                if let Some(shadow) = self.get_mut(slot) {
                    for byte in shadow.bytes.iter_mut().skip(offset) {
                        *byte = 0;
                    }
                }
                continue;
            }
            self.index.remove(&page);
            self.discard(slot);
        }
        self.forget();
    }

    /// @brief Empties a slot. Nothing leads to it any more.
    ///
    /// @param slot The slot.
    fn discard(&mut self, slot: usize) {
        let shadow = self.slots.get_mut(slot).and_then(Option::take);
        let freed = shadow.map_or(0, |shadow| cost(&shadow));
        self.used = self.used.saturating_sub(freed);
        self.free.push(slot);
    }

    /// @brief Gives the shadow of a page that is written, and makes it if there
    /// is none.
    ///
    /// @param number The address divided by the page size, if it was written
    /// through one.
    ///
    /// @param span The page, and the one that it was copied from.
    ///
    /// @return The slot.
    ///
    /// @retval `Err(Full)` There is no room.
    #[inline]
    pub fn written(&mut self, number: Option<u64>, span: &PageSpan) -> Result<usize, Full> {
        let page = span.version.page;
        if let Some(number) = number {
            let [low, ..] = number.to_le_bytes();
            if let Some(recent) = self.recent.get(usize::from(low))
                && recent.number == number
                && recent.generation == self.generation
                && recent.page == page
                && let Place::Tracked(slot) = recent.place
            {
                return Ok(slot);
            }
        }
        let slot = match self.index.get(&page) {
            Some(slot) => *slot,
            None => self.create(page, span.copied_from)?,
        };
        if let Some(number) = number {
            self.remember(number, page, Place::Tracked(slot));
        }
        Ok(slot)
    }

    /// @brief Makes the shadow of a page.
    ///
    /// @param page The page.
    ///
    /// @param from The page that it was copied from.
    ///
    /// @return The slot.
    ///
    /// @retval `Err(Full)` There is no room.
    fn create(&mut self, page: PageId, from: Option<PageId>) -> Result<usize, Full> {
        let origin = from.and_then(|from| self.index.get(&from));
        let shadow = match origin.and_then(|slot| self.slots.get(*slot)?.clone()) {
            Some(shadow) => shadow,
            None => Arc::new(Shadow::new(self.base(from.unwrap_or(page)))),
        };
        self.charge(cost(&shadow))?;
        // An address that led to an untracked page can lead to this one now.
        self.forget();
        let slot = if let Some(slot) = self.free.pop() {
            slot
        } else {
            self.slots.push(None);
            self.slots.len().saturating_sub(1)
        };
        if let Some(place) = self.slots.get_mut(slot) {
            *place = Some(shadow);
        }
        self.index.insert(page, slot);
        Ok(slot)
    }

    /// @brief Takes bytes from the budget.
    ///
    /// @param bytes How many.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(Full)` There are not so many left.
    fn charge(&mut self, bytes: usize) -> Result<(), Full> {
        let used = self.used.saturating_add(bytes);
        if used > self.limit {
            return Err(Full);
        }
        self.used = used;
        Ok(())
    }

    /// @brief Gives a page.
    ///
    /// @param slot Where it is.
    ///
    /// @return The page, or `None` if the slot is empty. It does not happen.
    #[inline]
    pub fn get(&self, slot: usize) -> Option<&Shadow> {
        self.slots.get(slot)?.as_deref()
    }

    /// @brief Gives a page to change it.
    ///
    /// @param slot Where it is.
    ///
    /// @return The page, or `None` if the slot is empty. It does not happen.
    #[inline]
    pub fn get_mut(&mut self, slot: usize) -> Option<&mut Shadow> {
        self.slots.get_mut(slot)?.as_mut().map(Arc::make_mut)
    }

    /// @brief Gives the shadow of a page.
    ///
    /// @param page The page.
    ///
    /// @return The shadow, or `None` if it has none.
    pub fn of(&self, page: PageId) -> Option<&Shadow> {
        self.get(*self.index.get(&page)?)
    }

    /// @brief Marks the generated bytes of an instruction as executed.
    ///
    /// @param slot Where its page is.
    ///
    /// @param offset Position of the first byte.
    ///
    /// @param length Number of bytes in the page.
    ///
    /// @param epoch The current epoch.
    ///
    /// @return How many were not marked before.
    ///
    /// @retval `Err(Full)` There is no room to say when.
    pub fn execute(
        &mut self,
        slot: usize,
        offset: usize,
        length: usize,
        epoch: u16,
    ) -> Result<u64, Full> {
        if self.get(slot).is_some_and(|shadow| shadow.epochs.is_none()) {
            self.charge(EPOCHS_COST)?;
        }
        let shadow = self.get_mut(slot);
        Ok(shadow.map_or(0, |shadow| shadow.execute(offset, length, epoch)))
    }

    /// @brief Lists the pages.
    ///
    /// @return The pages, in no order that means something.
    pub fn iter(&self) -> impl Iterator<Item = &Shadow> {
        self.slots.iter().flatten().map(|shadow| &**shadow)
    }

    /// @brief Counts the bytes in use.
    ///
    /// @return The bytes.
    #[cfg(test)]
    pub const fn used(&self) -> usize {
        self.used
    }

    /// @brief Drops the shadow of the pages that do not exist any more.
    ///
    /// @param space The memory.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(Full)` Less than a quarter of the budget is free, or less
    /// than what one page can take. Continuing would mean doing this again and
    /// again.
    pub fn collect(&mut self, space: &AddressSpace) -> Result<(), Full> {
        let live = stored_pages(space);
        let slots = &mut self.slots;
        let free = &mut self.free;
        let used = &mut self.used;
        self.index.retain(|page, slot| {
            let alive = match page {
                PageId::Object { object, .. } => space.object_size(*object).is_ok(),
                PageId::Zero | PageId::Private { .. } => live.contains(page),
            };
            if !alive && let Some(place) = slots.get_mut(*slot) {
                let freed = place.take().map_or(0, |shadow| cost(&shadow));
                *used = used.saturating_sub(freed);
                free.push(*slot);
            }
            alive
        });
        self.objects
            .retain(|object, _| space.object_size(*object).is_ok());
        self.forget();
        let needed = (self.limit >> 2).max(MARKS_COST.saturating_add(EPOCHS_COST));
        if self.limit.saturating_sub(self.used) < needed {
            return Err(Full);
        }
        Ok(())
    }
}

/// @brief Splits an address, or a position in an object.
///
/// @param address The address.
///
/// @return The number of its page, and its position there.
#[inline]
pub(crate) fn split(address: u64) -> (u64, usize) {
    // The remainder is below 4096.
    let offset = usize::try_from(address & 0xfff).unwrap_or_default();
    (address >> 12, offset)
}

/// @brief What a page takes from the budget. A page that is shared with a
/// snapshot counts in both.
///
/// @param shadow The page.
///
/// @return The bytes.
const fn cost(shadow: &Shadow) -> usize {
    if shadow.epochs.is_some() {
        MARKS_COST.saturating_add(EPOCHS_COST)
    } else {
        MARKS_COST
    }
}

/// @brief Lists the pages that take memory and that some address leads to.
///
/// @param space The memory.
///
/// @return The pages.
fn stored_pages(space: &AddressSpace) -> BTreeSet<PageId> {
    let mut pages = BTreeSet::new();
    for mapping in space.mappings() {
        for address in stored(space, mapping.range) {
            if let Ok(version) = space.page_at(address) {
                pages.insert(version.page);
            }
        }
    }
    pages
}

/// @brief Lists the addresses of the pages of a range that take memory.
///
/// @param space The memory.
///
/// @param range The range.
///
/// @return The addresses, in order.
pub(crate) fn stored(space: &AddressSpace, range: PageRange) -> impl Iterator<Item = u64> {
    let mut rest = Some(range);
    core::iter::from_fn(move || {
        let address = space.first_stored(rest?)?;
        let next = address.saturating_add(PAGE_SIZE);
        rest = PageRange::new(next, range.end().saturating_sub(next)).ok();
        Some(address)
    })
}
