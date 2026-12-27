/*
 * @file mmap.rs
 * @brief The system call mmap.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief The system call mmap.

use tailjump_core::mem::{
    Access, AddressSpace, Backing, MapError, ObjectId, Overlap, PAGE_SIZE, PageRange, Permissions,
    Search,
};

use super::write::LARGEST_FILE;
use super::{Answer, Context, Failure, SystemCall};
use crate::binfmt::Layout;
use crate::descriptors::{Descriptor, Mode};
use crate::effects::Effect;
use crate::errno::Errno;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 9,
    support: "anonymous memory, files and memfds; without huge pages, and a mapping with \
              MAP_GROWSDOWN does not grow",
    run,
};

/// @brief Memory of the machine that the program sees, 8 GiB. As in Linux with
/// its default configuration, one request for more writable memory than this
/// fails, and several that add up to more do not.
pub(super) const TOTAL_MEMORY: u64 = 8 << 30;

/// @brief The flags of `mmap`.
mod flag {
    /// @brief The bits that say how changes are shared.
    pub const TYPE: u64 = 0xf;
    /// @brief `MAP_FIXED`.
    pub const FIXED: u64 = 0x10;
    /// @brief `MAP_ANONYMOUS`.
    pub const ANONYMOUS: u64 = 0x20;
    /// @brief `MAP_32BIT`.
    pub const LOW: u64 = 0x40;
    /// @brief `MAP_GROWSDOWN`.
    pub const GROWS_DOWN: u64 = 0x100;
    /// @brief `MAP_NORESERVE`.
    pub const NO_RESERVE: u64 = 0x4000;
    /// @brief `MAP_HUGETLB`.
    pub const HUGE: u64 = 0x4_0000;
    /// @brief `MAP_FIXED_NOREPLACE`.
    pub const NO_REPLACE: u64 = 0x10_0000;
    /// @brief `LEGACY_MAP_MASK`: what `MAP_SHARED_VALIDATE` accepts.
    pub const LEGACY: u64 = 0x7c07_f9f3;
}

/// @brief Size of a huge page.
const HUGE_PAGE: u64 = 2 << 20;

/// @brief How the changes to a mapping are shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sharing {
    /// @brief `MAP_PRIVATE`, and `MAP_DROPPABLE`, which has no file.
    Private,
    /// @brief `MAP_SHARED`.
    Shared,
    /// @brief `MAP_SHARED_VALIDATE`: the same, but unknown flags are errors.
    Validated,
}

/// @brief Turns the protection of `mmap` and `mprotect` into permissions.
///
/// What can be written or executed can be read too, as on a processor without
/// protection keys.
///
/// @param protection The bits `PROT_READ`, `PROT_WRITE` and `PROT_EXEC`.
///
/// @return The permissions.
pub(super) fn permissions(protection: u64) -> Permissions {
    let bits = [
        (1, Permissions::READ),
        (2, Permissions::READ.union(Permissions::WRITE)),
        (4, Permissions::READ.union(Permissions::EXECUTE)),
    ];
    let set = bits.into_iter().filter(|(bit, _)| protection & bit != 0);
    set.fold(Permissions::NONE, |all, (_, one)| all.union(one))
}

/// @brief `mmap(addr, len, prot, flags, fd, off)`.
///
/// The checks are in the order of `ksys_mmap_pgoff` and `do_mmap`
/// (`mm/mmap.c`, v6.18).
///
/// @param context What a system call receives.
///
/// @param arguments The address, the size, the protection, the flags, the
/// descriptor and the offset.
///
/// @return The address, or why nothing was mapped.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [hint, size, protection, flags, number, offset] = *arguments;
    let has = |flag| flags & flag != 0;
    if !offset.is_multiple_of(PAGE_SIZE) {
        return Err(Errno::Einval.into());
    }
    let anonymous = has(flag::ANONYMOUS);
    let file = if anonymous {
        None
    } else {
        Some(context.process.descriptors.get(number)?.clone())
    };
    if size == 0 || (has(flag::HUGE) && !anonymous) {
        return Err(Errno::Einval.into());
    }
    let size = size.checked_next_multiple_of(PAGE_SIZE);
    let size = size.ok_or(Errno::Enomem)?;
    let sharing = match flags & flag::TYPE {
        1 => Some(Sharing::Shared),
        2 => Some(Sharing::Private),
        3 if !anonymous => Some(Sharing::Validated),
        8 if anonymous => Some(Sharing::Private),
        _ => None,
    };
    let request = Request {
        hint,
        size,
        flags,
        offset,
        aligned: anonymous && sharing != Some(Sharing::Shared),
    };
    let layout = context.process.addresses.layout;
    let range = request.place(context.space, &layout)?;
    let sharing = sharing.ok_or(Errno::Einval)?;
    let access = permissions(protection);

    let writes = access.allow(Access::Write);
    let counted = writes && (anonymous || sharing == Sharing::Private);
    let too_large = counted && !has(flag::NO_RESERVE) && size > TOTAL_MEMORY;
    let object = match file {
        Some(file) => Some(request.check_file(&file, sharing, writes)?),
        None => None,
    };
    if too_large || has(flag::HUGE) {
        return Err(Errno::Enomem.into());
    }
    let space = &mut *context.space;
    let backing = match (object, sharing) {
        (None, Sharing::Private) => Backing::Anonymous,
        // Anonymous memory that is shared is a file without a name.
        (None, _) => Backing::Shared {
            object: space.create_object(&[])?,
            offset: 0,
        },
        (Some(object), Sharing::Private) => Backing::Private { object, offset },
        (Some(object), _) => Backing::Shared { object, offset },
    };
    let result = match (object, backing.object()) {
        (None, Some((object, _))) => {
            let result = space.resize_object(object, size).map_err(Failure::from);
            let result = result.and_then(|()| map(space, range, access, backing));
            // The mapping keeps it.
            space.release_object(object)?;
            result
        }
        _ => map(space, range, access, backing),
    };
    result?;
    context.effects.tell(Effect::Map {
        range,
        permissions: access,
        backing,
    });
    Ok(range.start())
}

/// @brief Maps a range over whatever is there.
///
/// @param space The memory.
///
/// @param range Where.
///
/// @param access What the program can do there.
///
/// @param backing Where the bytes come from.
///
/// @return Nothing.
///
/// @retval `Err(Failure)` It was not mapped.
fn map(
    space: &mut AddressSpace,
    range: PageRange,
    access: Permissions,
    backing: Backing,
) -> Result<(), Failure> {
    space
        .map(range, access, backing, Overlap::Replace)
        .map_err(|error| match error {
            MapError::Limit(limit) => limit.into(),
            MapError::OffsetOverflow => Errno::Eoverflow.into(),
            _ => Errno::Enomem.into(),
        })
}

/// @brief What decides the place of a mapping.
struct Request {
    /// @brief The address that the program gave.
    hint: u64,
    /// @brief The size in whole pages, not zero.
    size: u64,
    /// @brief The flags.
    flags: u64,
    /// @brief The offset in the file.
    offset: u64,
    /// @brief Whether it is private and anonymous memory, which the kernel
    /// aligns to huge pages if it fills them.
    aligned: bool,
}

/// @brief Decides where a mapping that has to move goes.
///
/// @param space The memory.
///
/// @param layout Where the kernel puts things.
///
/// @param size Its new size in whole pages, not zero.
///
/// @param address Where it is.
///
/// @param backing What is behind it.
///
/// @return The range.
///
/// @retval `Err(Errno)` There is no place.
pub(super) fn find_place(
    space: &AddressSpace,
    layout: &Layout,
    size: u64,
    address: u64,
    backing: Backing,
) -> Result<PageRange, Errno> {
    let request = Request {
        hint: 0,
        size,
        flags: 0,
        // The kernel numbers the pages of anonymous memory by their address.
        offset: backing.object().map_or(address, |(_, offset)| offset),
        aligned: backing == Backing::Anonymous,
    };
    request.place(space, layout)
}

impl Request {
    /// @brief Checks that a file can be mapped as the program wants.
    ///
    /// @param file What the descriptor is.
    ///
    /// @param sharing How the changes are shared.
    ///
    /// @param writes Whether the program wants to write.
    ///
    /// @return The object of the file.
    ///
    /// @retval `Err(Errno)` It cannot be mapped.
    fn check_file(
        &self,
        file: &Descriptor,
        sharing: Sharing,
        writes: bool,
    ) -> Result<ObjectId, Errno> {
        let Descriptor::File(file) = file else {
            return Err(Errno::Enodev);
        };
        let end = self.offset.checked_add(self.size);
        if end.is_none_or(|end| end > LARGEST_FILE) {
            return Err(Errno::Eoverflow);
        }
        if sharing == Sharing::Validated && self.flags & !flag::LEGACY != 0 {
            return Err(Errno::Eopnotsupp);
        }
        if sharing != Sharing::Private && writes && file.mode != Mode::ReadWrite {
            return Err(Errno::Eacces);
        }
        if self.flags & flag::GROWS_DOWN != 0 {
            return Err(Errno::Einval);
        }
        Ok(file.object)
    }

    /// @brief Decides where the mapping goes (`__get_unmapped_area`).
    ///
    /// @param space The memory.
    ///
    /// @param layout Where the kernel puts things.
    ///
    /// @return The range.
    ///
    /// @retval `Err(Errno)` There is no place, or the one that the program wants
    /// is not valid.
    fn place(&self, space: &AddressSpace, layout: &Layout) -> Result<PageRange, Errno> {
        let last = layout.task_size().checked_sub(self.size);
        let last = last.ok_or(Errno::Enomem)?;
        let fixed = self.flags & (flag::FIXED | flag::NO_REPLACE) != 0;
        let start = if fixed {
            if self.hint > last {
                return Err(Errno::Enomem);
            }
            if !self.hint.is_multiple_of(PAGE_SIZE) {
                return Err(Errno::Einval);
            }
            if self.hint < layout.minimum_address {
                return Err(Errno::Eperm);
            }
            self.hint
        } else {
            self.search(space, layout, last).ok_or(Errno::Enomem)?
        };
        let range = PageRange::new(start, self.size).map_err(|_| Errno::Enomem)?;
        if self.flags & flag::NO_REPLACE != 0 && !is_free(space, range) {
            return Err(Errno::Eexist);
        }
        Ok(range)
    }

    /// @brief Tells whether a whole huge page fits after the offset is rounded
    /// up to one.
    ///
    /// @return Whether it does. If not, the kernel does not align the mapping.
    fn fills_huge_page(&self) -> bool {
        let start = self.offset.checked_next_multiple_of(HUGE_PAGE);
        let end = self.offset.checked_add(self.size);
        let whole = end
            .zip(start)
            .and_then(|(end, start)| end.checked_sub(start));
        whole.is_some_and(|size| size >= HUGE_PAGE)
    }

    /// @brief Looks for a free range (`arch_get_unmapped_area_topdown` and
    /// `thp_get_unmapped_area`).
    ///
    /// @param space The memory.
    ///
    /// @param layout Where the kernel puts things.
    ///
    /// @param last The last address where the mapping fits.
    ///
    /// @return Its first address, or `None` if there is none.
    fn search(&self, space: &AddressSpace, layout: &Layout, last: u64) -> Option<u64> {
        let mut hint = self.hint & !(PAGE_SIZE - 1);
        if hint != 0 {
            let lowest = layout.minimum_address;
            hint = hint.max(lowest.checked_next_multiple_of(PAGE_SIZE)?);
        }
        let low = self.flags & flag::LOW != 0;
        let window = layout.map_window;
        let same_side = |end| (hint > window) == (end > window);
        let end = hint.saturating_add(self.size);
        let valid = if low {
            end <= LOW_END
        } else {
            hint <= last && same_side(end)
        };
        if hint != 0
            && valid
            && let Ok(range) = PageRange::new(hint, self.size)
            && is_free(space, range)
        {
            return Some(hint);
        }
        if low {
            let range = PageRange::new(LOW_START, LOW_END - LOW_START).ok()?;
            let found = space.find_free(self.size, range, Search::BottomUp)?;
            return Some(found.start());
        }
        let find = |size| layout.find_range(space, size, hint > window);
        if self.aligned
            && hint == 0
            && self.size.is_multiple_of(HUGE_PAGE)
            && self.fills_huge_page()
            && let Some(start) = find(self.size.saturating_add(HUGE_PAGE))
        {
            // The room is one huge page too large, and the end of it is used.
            let distance = self.offset.wrapping_sub(start) % HUGE_PAGE;
            let distance = if distance == 0 { HUGE_PAGE } else { distance };
            return Some(start.saturating_add(distance));
        }
        find(self.size)
    }
}

/// @brief Where `MAP_32BIT` starts to look.
const LOW_START: u64 = 0x4000_0000;

/// @brief Where `MAP_32BIT` stops.
const LOW_END: u64 = 0x8000_0000;

/// @brief Tells whether nothing is mapped in a range.
///
/// @param space The memory.
///
/// @param range The range.
///
/// @return Whether it is free.
fn is_free(space: &AddressSpace, range: PageRange) -> bool {
    let found = space.find_free(range.size(), range, Search::BottomUp);
    found == Some(range)
}
