/*
 * @file layout.rs
 * @brief The numbers that decide where the kernel puts an image.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief The numbers that decide where the kernel puts an image.

use tailjump_core::mem::{Bounds, PAGE_SIZE, PageRange, Paging};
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
