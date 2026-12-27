/*
 * @file layout.rs
 * @brief The numbers that decide where the kernel puts an image.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief The numbers that decide where the kernel puts an image.

use tailjump_core::mem::{AddressSpace, Bounds, PAGE_SIZE, PageRange, Paging, Search};
use tailjump_elf::LoadLimits;

/// @brief `DEFAULT_MAP_WINDOW` of x86-64, whatever the paging is.
const MAP_WINDOW: u64 = 0x7fff_ffff_f000;

/// @brief The address space policy of an x86-64 process without address
/// randomization.
///
/// The default is [`Layout::FOUR_LEVEL`]. Every field can be changed, for
/// example to repeat the addresses of a real process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Layout {
    /// @brief Levels of the page tables. They decide [`Layout::task_size`].
    pub paging: Paging,
    /// @brief `DEFAULT_MAP_WINDOW`, the end of the range in which the kernel
    /// chooses addresses unless a hint above it asks for more.
    pub map_window: u64,
    /// @brief `vm.mmap_min_addr`, the lowest address that can be mapped.
    pub minimum_address: u64,
    /// @brief `mm->mmap_base`: mappings without a fixed address go below it,
    /// the first one just below.
    pub mmap_base: u64,
    /// @brief `ELF_ET_DYN_BASE`: a position-independent program with an
    /// interpreter goes here, and so does the program break of one without. It
    /// is not a multiple of the page size.
    pub dynamic_base: u64,
    /// @brief Size of `[vvar]` and `[vdso]`, which the kernel maps before the
    /// program starts. The emulator does not have them, and leaves the place
    /// without access, so that what comes later has the same addresses. It
    /// depends on the version of the kernel. Zero reserves nothing.
    pub vdso_size: u64,
}

impl Layout {
    /// @brief Four-level page tables, a stack limit below 127 MiB (it is
    /// usually 8) and the usual minimum address.
    ///
    /// `mmap_base` (`arch/x86/mm/mmap.c`, v6.18) leaves a gap for the stack
    /// that is never less than 128 MiB. `ELF_ET_DYN_BASE` is two thirds of the
    /// map window.
    pub const FOUR_LEVEL: Self = Self {
        paging: Paging::FourLevel,
        map_window: MAP_WINDOW,
        minimum_address: 65536,
        mmap_base: 0x7fff_f7ff_f000,
        dynamic_base: 0x5555_5555_4aaa,
        vdso_size: 8 * PAGE_SIZE,
    };

    /// @brief The same with five-level page tables. Only the task size is
    /// different.
    pub const FIVE_LEVEL: Self = Self {
        paging: Paging::FiveLevel,
        ..Self::FOUR_LEVEL
    };

    /// @brief `TASK_SIZE`, the first address that a program cannot use.
    ///
    /// @return The end of the lower half less one page.
    #[must_use]
    pub const fn task_size(&self) -> u64 {
        self.paging.lower_half_end().saturating_sub(PAGE_SIZE)
    }

    /// @brief Where the heap of a position-independent program starts.
    ///
    /// @return `ELF_ET_DYN_BASE`, rounded up to a page.
    pub(crate) const fn default_break(&self) -> u64 {
        let rounded = self.dynamic_base.saturating_add(PAGE_SIZE - 1);
        rounded & !(PAGE_SIZE - 1)
    }

    /// @brief Looks for a free range as `mmap` without an address does
    /// (`arch_get_unmapped_area_topdown`, `arch/x86/kernel/sys_x86_64.c`).
    ///
    /// @param space The memory.
    ///
    /// @param size Size in whole pages.
    ///
    /// @param high Whether the hint is above the map window.
    ///
    /// @return Its first address, or `None` if there is no such range.
    pub(crate) fn find_range(&self, space: &AddressSpace, size: u64, high: bool) -> Option<u64> {
        let search = |start: u64, end: u64, order| {
            let start = start.max(space.bounds().usable().start());
            let window = PageRange::new(start, end.checked_sub(start)?).ok()?;
            let range = space.find_free(size, window, order)?;
            Some(range.start())
        };
        let (above, end) = if high {
            let task_size = self.task_size();
            (task_size.saturating_sub(self.map_window), task_size)
        } else {
            (0, self.map_window)
        };
        let top = self.mmap_base.saturating_add(above);
        // The second search only finds something if there is no room below the
        // mmap base. It starts at TASK_UNMAPPED_BASE.
        search(0, top, Search::TopDown).or_else(|| {
            let third = self.map_window.div_euclid(3);
            let bottom = third.checked_next_multiple_of(PAGE_SIZE)?;
            search(bottom, end, Search::BottomUp)
        })
    }

    /// @brief The same limits for [`tailjump_elf::Elf::load_check`].
    ///
    /// @return The limits.
    #[must_use]
    pub const fn load_limits(&self) -> LoadLimits {
        LoadLimits {
            page_size: PAGE_SIZE,
            task_size: self.task_size(),
            map_window: self.map_window,
            minimum_address: self.minimum_address,
        }
    }

    /// @brief The bounds of an address space for this layout.
    ///
    /// @return From the minimum address, rounded up to a page, to the task
    /// size. `None` if there is nothing between them.
    #[must_use]
    pub fn bounds(&self) -> Option<Bounds> {
        let start = self.minimum_address.checked_next_multiple_of(PAGE_SIZE)?;
        let size = self.task_size().checked_sub(start)?;
        Bounds::new(self.paging, PageRange::new(start, size).ok()?).ok()
    }
}

impl Default for Layout {
    /// @brief The layout of most machines.
    ///
    /// @return [`Layout::FOUR_LEVEL`].
    fn default() -> Self {
        Self::FOUR_LEVEL
    }
}
