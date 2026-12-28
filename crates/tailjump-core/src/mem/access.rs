/*
 * @file access.rs
 * @brief Reads, writes and fetches through the mappings.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Reads, writes and fetches through the mappings.

use super::fault::{Access, Fault, FaultKind, WriteError};
use super::mapping::{Backing, Permissions};
use super::object::{Object, ObjectId};
use super::page::{Bytes, Page, PageId, PageSpan, PageVersion, Patch, ZEROS};
use super::range::{PAGE_BYTES, PAGE_SIZE, PageRange, page_number, page_offset, pieces, wide};
use super::recent::Slot;
use super::space::AddressSpace;

/// @brief The page behind an address.
struct Resolved<'a> {
    /// @brief Its identity and generation.
    version: PageVersion,
    /// @brief Its content.
    bytes: &'a Bytes,
    /// @brief Where a write to the address goes.
    target: Target,
}

/// @brief The page that a write changes.
#[derive(Clone, Copy)]
enum Target {
    /// @brief A page of the mapping itself, which may not exist yet.
    Private {
        /// @brief Number of the page in the address space.
        number: u64,
    },
    /// @brief A page of an object.
    Object {
        /// @brief The object.
        object: ObjectId,
        /// @brief Number of the page in the object.
        index: u64,
    },
}

/// @brief Accesses.
///
/// An access can cross pages and mappings. One of zero bytes always succeeds.
/// When several bytes cannot be accessed the fault is about the first one,
/// except that an address that is not canonical goes before anything else, as
/// in the processor.
impl AddressSpace {
    /// @brief Reads bytes as data.
    ///
    /// @param address Address of the first byte.
    ///
    /// @param\[out\] buffer Receives the bytes. A fault leaves it as it was.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(Fault)` Some byte cannot be read.
    pub fn read(&self, address: u64, buffer: &mut [u8]) -> Result<(), Fault> {
        self.load(address, buffer, Some(Access::Read), |_| ())
    }

    /// @brief Fetches bytes to execute them.
    ///
    /// The length of an instruction is not known before decoding it. To fetch
    /// as many bytes as there are, up to a maximum, ask
    /// [`AddressSpace::accessible_prefix`] first.
    ///
    /// @param address Address of the first byte.
    ///
    /// @param\[out\] buffer Receives the bytes. A fault leaves it as it was.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(Fault)` Some byte cannot be executed.
    pub fn fetch(&self, address: u64, buffer: &mut [u8]) -> Result<(), Fault> {
        self.fetch_with(address, buffer, |_| ())
    }

    /// @brief Fetches bytes to execute them, and tells which pages they are in.
    ///
    /// @param address Address of the first byte.
    ///
    /// @param\[out\] buffer Receives the bytes. A fault leaves it as it was.
    ///
    /// @param observe Receives each part of the access, in order. It is not
    /// called if there is a fault.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(Fault)` Some byte cannot be executed.
    pub fn fetch_with(
        &self,
        address: u64,
        buffer: &mut [u8],
        observe: impl FnMut(PageSpan),
    ) -> Result<(), Fault> {
        self.load(address, buffer, Some(Access::Execute), observe)
    }

    /// @brief Reads bytes whatever the permissions are. It is for the embedder,
    /// to dump memory for example, and not for anything the sample asks for.
    ///
    /// @param address Address of the first byte.
    ///
    /// @param\[out\] buffer Receives the bytes. A fault leaves it as it was.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(Fault)` Some byte does not exist.
    pub fn peek(&self, address: u64, buffer: &mut [u8]) -> Result<(), Fault> {
        self.load(address, buffer, None, |_| ())
    }

    /// @brief Writes bytes.
    ///
    /// @param address Address of the first byte.
    ///
    /// @param bytes The bytes.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(WriteError::Fault)` Some byte cannot be written. None was.
    ///
    /// @retval `Err(WriteError::Limit)` There are not enough pages for the
    /// copies that the write needs. No byte was written.
    pub fn write(&mut self, address: u64, bytes: &[u8]) -> Result<(), WriteError> {
        self.write_with(address, bytes, |_| ())
    }

    /// @brief Writes bytes, and tells which pages they went to.
    ///
    /// @param address Address of the first byte.
    ///
    /// @param bytes The bytes.
    ///
    /// @param observe Receives each part of the access, in order. It is not
    /// called if the write is not done.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(WriteError::Fault)` Some byte cannot be written. None was.
    ///
    /// @retval `Err(WriteError::Limit)` There are not enough pages for the
    /// copies that the write needs. No byte was written.
    pub fn write_with(
        &mut self,
        address: u64,
        bytes: &[u8],
        mut observe: impl FnMut(PageSpan),
    ) -> Result<(), WriteError> {
        if let Some(span) = self.write_recent(address, bytes) {
            observe(span);
            return Ok(());
        }
        self.check(address, wide(bytes.len()), Access::Write)?;
        // If two mappings in a row lead to one page, it is counted twice. What
        // is left goes back to the pool.
        let frames = pieces(address, bytes.len())
            .filter(|piece| self.needs_frame(piece.position))
            .count();
        let mut reservation = self.pool.reserve(frames)?;
        let generation = self.next_generation();
        for piece in pieces(address, bytes.len()) {
            // The check above rules this out. It is an error all the same, so
            // that a write can never be lost in silence.
            let missing = Fault {
                address: piece.position,
                kind: FaultKind::Unmapped,
            };
            let page = self.resolve(piece.position).ok_or(missing)?;
            let (target, origin) = (page.target, page.version.page);
            let offset = page_offset(piece.position);
            let length = piece.buffer.len();
            let patch = Patch {
                offset,
                bytes: bytes.get(piece.buffer).unwrap_or_default(),
                generation,
            };
            let version = match target {
                Target::Private { number } => {
                    let copy = PageId::Private {
                        serial: self.next_serial,
                    };
                    let base = match origin {
                        PageId::Object { object, index } => self
                            .objects
                            .get(&object)
                            .and_then(|object| object.pages.get(index)),
                        PageId::Zero | PageId::Private { .. } => None,
                    };
                    let base = base.map_or(&ZEROS, Page::bytes);
                    self.private
                        .write(number, copy, base, &patch, &mut reservation)?
                }
                Target::Object { object, index } => {
                    let id = PageId::Object { object, index };
                    let state = self.objects.get_mut(&object).ok_or(missing)?;
                    state
                        .pages
                        .write(index, id, &ZEROS, &patch, &mut reservation)?
                }
            };
            let copied = version.page != origin;
            if copied {
                self.next_serial = self.next_serial.wrapping_add(1);
            }
            // What was remembered of the page can be the one that was copied.
            self.remember(piece.position);
            observe(PageSpan {
                version,
                offset,
                length,
                copied_from: copied.then_some(origin),
            });
        }
        Ok(())
    }

    /// @brief Tells whether an access would succeed, without doing it.
    ///
    /// The cost depends on the mappings in the range and not on its length.
    ///
    /// @param address Address of the first byte.
    ///
    /// @param length Number of bytes.
    ///
    /// @param access The access.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(Fault)` The fault that the access would give. A write that
    /// passes can still exhaust the pages.
    pub fn check(&self, address: u64, length: u64, access: Access) -> Result<(), Fault> {
        let room = wide(PAGE_BYTES.saturating_sub(page_offset(address)));
        if (1..=room).contains(&length)
            && self
                .recent
                .find(page_number(address), Permissions::of(access))
                .is_some()
        {
            return Ok(());
        }
        self.check_range(address, length, Some(access))
    }

    /// @brief Counts the bytes that can be accessed before the first one that
    /// cannot.
    ///
    /// It is what a kernel needs to copy a part of a buffer, and a decoder to
    /// fetch an instruction near the end of a mapping.
    ///
    /// @param address Address of the first byte.
    ///
    /// @param length Number of bytes wanted.
    ///
    /// @param access The access.
    ///
    /// @return A number of bytes, at most the length. That many can be accessed.
    #[must_use]
    pub fn accessible_prefix(&self, address: u64, length: u64, access: Access) -> u64 {
        let mut length = length;
        // An address that is not canonical is reported before other faults that
        // come earlier in the range, so one check may not be enough.
        while let Err(fault) = self.check(address, length, access) {
            length = fault.address.saturating_sub(address);
        }
        length
    }

    /// @brief Tells which page an address leads to, whatever the permissions
    /// are.
    ///
    /// @param address The address.
    ///
    /// @return The page and its generation.
    ///
    /// @retval `Err(Fault)` There is no page.
    pub fn page_at(&self, address: u64) -> Result<PageVersion, Fault> {
        self.check_range(address, 1, None)?;
        self.resolve(address).map(|page| page.version).ok_or(Fault {
            address,
            kind: FaultKind::Unmapped,
        })
    }

    /// @brief Tells which page an instruction at an address is in.
    ///
    /// @param address The address.
    ///
    /// @return The page and its generation, or `None` if the address cannot be
    /// executed. The answer is the same for all the addresses of the page.
    pub(crate) fn executable_page(&mut self, address: u64) -> Option<PageVersion> {
        if let Some(page) = self.recent_page(address, Permissions::EXECUTE) {
            return Some(page.version);
        }
        self.check(address, 1, Access::Execute).ok()?;
        self.remember(address);
        self.resolve(address).map(|page| page.version)
    }

    /// @brief Reads a few bytes as data, as [`AddressSpace::read`] does, and
    /// remembers their page.
    ///
    /// @param address Address of the first byte.
    ///
    /// @return The bytes.
    ///
    /// @retval `Err(Fault)` Some byte cannot be read.
    #[inline]
    pub(crate) fn read_array<const N: usize>(&mut self, address: u64) -> Result<[u8; N], Fault> {
        if let Some(page) = self.recent_page(address, Permissions::READ)
            && let Some(bytes) = page.bytes().get(page_offset(address)..)
            && let Some(bytes) = bytes.first_chunk()
        {
            return Ok(*bytes);
        }
        self.search_array(address)
    }

    /// @brief The part of [`AddressSpace::read_array`] that is seldom needed.
    ///
    /// @param address Address of the first byte.
    ///
    /// @return The bytes.
    ///
    /// @retval `Err(Fault)` Some byte cannot be read.
    #[cold]
    fn search_array<const N: usize>(&mut self, address: u64) -> Result<[u8; N], Fault> {
        let mut bytes = [0; N];
        self.read(address, &mut bytes)?;
        self.remember(address);
        Ok(bytes)
    }

    /// @brief Finds a page that was just used.
    ///
    /// @param address An address in it.
    ///
    /// @param needed What will be done with it.
    ///
    /// @return The page, or `None` if it has to be searched for.
    #[inline]
    fn recent_page(&self, address: u64, needed: Permissions) -> Option<&Page> {
        match self.recent.find(page_number(address), needed)? {
            Slot::Private(position) => self.private.at(position),
            Slot::Object(object, position) => self.objects.get(&object)?.pages.at(position),
        }
    }

    /// @brief Writes inside a page that was just used.
    ///
    /// @param address Address of the first byte.
    ///
    /// @param bytes The bytes.
    ///
    /// @return Where they went, or `None` if nothing was written and a search is
    /// needed.
    #[inline]
    fn write_recent(&mut self, address: u64, bytes: &[u8]) -> Option<PageSpan> {
        if bytes.is_empty() {
            return None;
        }
        let slot = self.recent.find(page_number(address), Permissions::WRITE)?;
        let offset = page_offset(address);
        let patch = Patch {
            offset,
            bytes,
            generation: self.generation().wrapping_add(1),
        };
        let version = match slot {
            Slot::Private(position) => self.private.write_at(position, &patch),
            Slot::Object(object, position) => {
                let state = self.objects.get_mut(&object)?;
                state.pages.write_at(position, &patch)
            }
        }?;
        self.next_generation();
        Some(PageSpan {
            version,
            offset,
            length: bytes.len(),
            copied_from: None,
        })
    }

    /// @brief Remembers the page of an address, if it exists.
    ///
    /// A page that was never written is not remembered. It has no place, and the
    /// first write gives it one.
    ///
    /// @param address The address.
    fn remember(&mut self, address: u64) {
        self.recent.searched();
        let Some(mapping) = self.mapping_at(address) else {
            return;
        };
        let number = page_number(address);
        let shared = matches!(mapping.backing, Backing::Shared { .. });
        let copied = (!shared).then(|| self.private.position(number)).flatten();
        let (slot, permissions) = if let Some(position) = copied {
            (Slot::Private(position), mapping.permissions)
        } else {
            let Some((object, offset)) = mapping.backing.object() else {
                return;
            };
            let distance = address.saturating_sub(mapping.range.start());
            let index = page_number(offset.saturating_add(distance));
            let pages = self.objects.get(&object).map(|state| &state.pages);
            let Some(position) = pages.and_then(|pages| pages.position(index)) else {
                return;
            };
            // A write to a private mapping copies the page first.
            let permissions = if shared {
                mapping.permissions
            } else {
                mapping.permissions.without(Permissions::WRITE)
            };
            (Slot::Object(object, position), permissions)
        };
        self.recent.remember(number, permissions, slot);
    }

    /// @brief Finds the first page of a range that takes memory of the host.
    ///
    /// The mapped pages before it were never written and read as zeros, or are
    /// past the end of their object. A caller that looks for contents can jump
    /// over them: the cost depends on the mappings in the range and not on its
    /// size.
    ///
    /// @param range Where to look. It may have parts where nothing is mapped.
    ///
    /// @return Address of the page, or `None`. Its content can still be zeros.
    #[must_use]
    pub fn first_stored(&self, range: PageRange) -> Option<u64> {
        self.mappings_from(range.start())
            .map_while(|mapping| mapping.part(range.start(), range.end()))
            .find_map(|part| {
                let start = part.range.start();
                let shared = matches!(part.backing, Backing::Shared { .. });
                let copied = (!shared)
                    .then(|| self.private.first(part.range.page_numbers()))
                    .flatten()
                    .map(|number| number.saturating_mul(PAGE_SIZE));
                let behind = part.backing.object().and_then(|(object, offset)| {
                    let first = page_number(offset);
                    let count = page_number(part.range.size());
                    let pages = &self.objects.get(&object)?.pages;
                    let index = pages.first(first..first.saturating_add(count))?;
                    let distance = index.saturating_sub(first).saturating_mul(PAGE_SIZE);
                    Some(start.saturating_add(distance))
                });
                copied.into_iter().chain(behind).min()
            })
    }

    /// @brief Reads bytes.
    ///
    /// @param address Address of the first byte.
    ///
    /// @param\[out\] buffer Receives the bytes. A fault leaves it as it was.
    ///
    /// @param access The permission to check, if any.
    ///
    /// @param observe Receives each part of the access.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(Fault)` Some byte cannot be accessed.
    fn load(
        &self,
        address: u64,
        buffer: &mut [u8],
        access: Option<Access>,
        mut observe: impl FnMut(PageSpan),
    ) -> Result<(), Fault> {
        self.check_range(address, wide(buffer.len()), access)?;
        for piece in pieces(address, buffer.len()) {
            let offset = page_offset(piece.position);
            let length = piece.buffer.len();
            if let Some(page) = self.resolve(piece.position)
                && let Some(target) = buffer.get_mut(piece.buffer)
                && let Some(source) = page.bytes.get(offset..).and_then(|rest| rest.get(..length))
            {
                target.copy_from_slice(source);
                observe(PageSpan {
                    version: page.version,
                    offset,
                    length,
                    copied_from: None,
                });
            }
        }
        Ok(())
    }

    /// @brief Looks for the first byte that cannot be accessed.
    ///
    /// @param address Address of the first byte.
    ///
    /// @param length Number of bytes.
    ///
    /// @param access The permission to check, if any.
    ///
    /// @return Nothing, if all of them can be.
    ///
    /// @retval `Err(Fault)` The first one that cannot.
    fn check_range(&self, address: u64, length: u64, access: Option<Access>) -> Result<(), Fault> {
        let Some(distance) = length.checked_sub(1) else {
            return Ok(());
        };
        // A range that wraps around starts in the upper half, where nothing is
        // mapped, so its first byte already faults.
        let last = address.saturating_add(distance);
        self.bounds.check_canonical(address, last)?;
        let mut address = address;
        for mapping in self.mappings_from(address) {
            if !mapping.range.contains(address) {
                break;
            }
            if let Some(access) = access
                && !mapping.permissions.allow(access)
            {
                let kind = FaultKind::Protection { access };
                return Err(Fault { address, kind });
            }
            if let Some((object, _)) = mapping.backing.object() {
                let pages = self.objects.get(&object).map_or(0, Object::page_count);
                let end = mapping.object_end(pages);
                if end <= last && end < mapping.range.end() {
                    return Err(Fault {
                        address: address.max(end),
                        kind: FaultKind::BeyondObject,
                    });
                }
            }
            if last < mapping.range.end() {
                return Ok(());
            }
            address = mapping.range.end();
        }
        let kind = FaultKind::Unmapped;
        Err(Fault { address, kind })
    }

    /// @brief Finds the page behind an address that has already been checked.
    ///
    /// @param address The address.
    ///
    /// @return `None` if nothing is mapped there.
    fn resolve(&self, address: u64) -> Option<Resolved<'_>> {
        let mapping = self.mapping_at(address)?;
        let number = page_number(address);
        let shared = matches!(mapping.backing, Backing::Shared { .. });
        if !shared && let Some(page) = self.private.get(number) {
            return Some(Resolved {
                version: page.version,
                bytes: page.bytes(),
                target: Target::Private { number },
            });
        }
        let Some((object, offset)) = mapping.backing.object() else {
            return Some(Resolved {
                version: PageVersion {
                    page: PageId::Zero,
                    generation: 0,
                },
                bytes: &ZEROS,
                target: Target::Private { number },
            });
        };
        let distance = address.saturating_sub(mapping.range.start());
        let index = page_number(offset.saturating_add(distance));
        let state = self.objects.get(&object)?;
        Some(Resolved {
            version: state.version(object, index),
            bytes: state.pages.get(index).map_or(&ZEROS, Page::bytes),
            target: if shared {
                Target::Object { object, index }
            } else {
                Target::Private { number }
            },
        })
    }

    /// @brief Tells whether a write to an address needs new memory.
    ///
    /// @param address The address, already checked.
    ///
    /// @return `true` if the page has to be made or separated from a snapshot.
    fn needs_frame(&self, address: u64) -> bool {
        self.resolve(address).is_some_and(|page| match page.target {
            Target::Private { number } => self.private.needs_frame(number),
            Target::Object { object, index } => self
                .objects
                .get(&object)
                .is_some_and(|object| object.pages.needs_frame(index)),
        })
    }
}
