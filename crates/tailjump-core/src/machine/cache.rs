/*
 * @file cache.rs
 * @brief The instructions that were already decoded.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The instructions that were already decoded.

use alloc::vec::Vec;

use crate::inst::Inst;
use crate::mem::{AddressSpace, PAGE_SIZE};

/// @brief A decoded instruction and what it was decoded from.
#[derive(Clone)]
struct Entry {
    /// @brief When it was stored.
    epoch: u64,
    /// @brief Its address. A decoded instruction is valid only there.
    address: u64,
    /// @brief The generations of the pages of its first and its last byte.
    generations: [u64; 2],
    /// @brief The instruction.
    inst: Inst,
}

/// @brief The page where the last instruction was.
///
/// Between two writes it is still the same, and most instructions are in the
/// page of the one before.
#[derive(Clone, Copy)]
struct Current {
    /// @brief Its address divided by its size.
    number: u64,
    /// @brief The generation of the memory when it was looked for.
    memory: u64,
    /// @brief The generation of the page.
    page: u64,
}

impl Current {
    /// @brief Finds the generation of the page of an address.
    ///
    /// @param\[in,out\] last The last page that was looked for.
    ///
    /// @param address The address.
    ///
    /// @param space The memory.
    ///
    /// @return The generation, or `None` if the address cannot be executed.
    fn find(last: &mut Option<Self>, address: u64, space: &mut AddressSpace) -> Option<u64> {
        let number = address.wrapping_div(PAGE_SIZE);
        let memory = space.generation();
        if let Some(current) = last
            && current.number == number
            && current.memory == memory
        {
            return Some(current.page);
        }
        let page = space.executable_page(address)?.generation;
        *last = Some(Self {
            number,
            memory,
            page,
        });
        Some(page)
    }

    /// @brief Finds the generations of the pages that an instruction is in.
    ///
    /// @param\[in,out\] last The last page that was looked for.
    ///
    /// @param address Address of the instruction.
    ///
    /// @param inst The instruction.
    ///
    /// @param space The memory.
    ///
    /// @return Those of the pages of its first and its last byte, which are
    /// almost always the same one. `None` if either cannot be executed.
    fn both(
        last: &mut Option<Self>,
        address: u64,
        inst: &Inst,
        space: &mut AddressSpace,
    ) -> Option<[u64; 2]> {
        let first = Self::find(last, address, space)?;
        let end = address.wrapping_add(u64::from(inst.length()).wrapping_sub(1));
        if end.wrapping_div(PAGE_SIZE) == address.wrapping_div(PAGE_SIZE) {
            return Some([first, first]);
        }
        Some([first, Self::find(last, end, space)?])
    }
}

/// @brief Decoded instructions, each one in the place that its address chooses.
///
/// An entry is used only if the pages at its address have, at that moment, the
/// same content, and can be executed. A write to memory is noticed without being
/// told: it gives its page a generation that no page had before, also when the
/// page is a new copy. So between two calls to [`Cache::clear`] the address and
/// the generation say which page it is and what it has. A change of the
/// mappings, or another memory in the place of this one, is not noticed.
pub(super) struct Cache {
    /// @brief The places. None until the first instruction is stored.
    entries: Vec<Option<Entry>>,
    /// @brief How many places there can be: zero or a power of two.
    size: usize,
    /// @brief The entries of other epochs are not valid.
    epoch: u64,
    /// @brief The last page that was looked for.
    current: Option<Current>,
}

impl Clone for Cache {
    /// @brief Makes an empty cache of the same size.
    ///
    /// A clone of the machine is a snapshot, and most snapshots are never run.
    ///
    /// @return The cache.
    fn clone(&self) -> Self {
        Self::new(self.size)
    }
}

impl Cache {
    /// @brief Largest number of places.
    const MAX_SIZE: usize = 1 << 16;

    /// @brief Makes an empty cache. It takes no memory yet.
    ///
    /// @param size How many instructions to hold. It is rounded up to a power of
    /// two, or down to [`Cache::MAX_SIZE`]. Zero turns the cache off.
    ///
    /// @return The cache.
    pub fn new(size: usize) -> Self {
        let size = match size {
            0 => 0,
            _ => size.min(Self::MAX_SIZE).next_power_of_two(),
        };
        Self {
            entries: Vec::new(),
            size,
            epoch: 0,
            current: None,
        }
    }

    /// @brief Forgets everything.
    ///
    /// It has to be called whenever something other than an instruction could
    /// have changed the memory. The mappings may be others. The memory itself
    /// may be the one of a snapshot, and two histories can give the same version
    /// to different content.
    pub const fn clear(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.current = None;
    }

    /// @brief Chooses the place of an address.
    ///
    /// @param address The address.
    ///
    /// @return The position. There is nothing there if the cache is off.
    fn place(&self, address: u64) -> usize {
        // The same offset in two pages goes to different places.
        let mixed = address ^ address.wrapping_div(PAGE_SIZE);
        let mask = self.size.wrapping_sub(1);
        usize::try_from(mixed & u64::try_from(mask).unwrap_or_default()).unwrap_or_default()
    }

    /// @brief Looks for the instruction at an address.
    ///
    /// @param address The address.
    ///
    /// @param space The memory.
    ///
    /// @return The instruction, or `None` if it has to be decoded.
    pub fn find(&mut self, address: u64, space: &mut AddressSpace) -> Option<&Inst> {
        let entry = self.entries.get(self.place(address))?.as_ref()?;
        if entry.address != address || entry.epoch != self.epoch {
            return None;
        }
        let now = Current::both(&mut self.current, address, &entry.inst, space)?;
        (now == entry.generations).then_some(&entry.inst)
    }

    /// @brief Stores an instruction that was just decoded.
    ///
    /// @param address Its address.
    ///
    /// @param space The memory it was read from.
    ///
    /// @param inst The instruction.
    pub fn store(&mut self, address: u64, space: &mut AddressSpace, inst: Inst) {
        if self.size == 0 {
            return;
        }
        let Some(generations) = Current::both(&mut self.current, address, &inst, space) else {
            return;
        };
        if self.entries.is_empty() {
            self.entries.resize(self.size, None);
        }
        let place = self.place(address);
        if let Some(slot) = self.entries.get_mut(place) {
            *slot = Some(Entry {
                epoch: self.epoch,
                address,
                generations,
                inst,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Cache, Entry};

    #[test]
    fn an_entry_is_as_small_as_the_documentation_says() {
        assert!(size_of::<Option<Entry>>() < 200);
    }

    #[test]
    fn the_size_is_a_power_of_two_and_has_a_maximum() {
        let sizes = [0, 1, 3, 4096, 65_537, usize::MAX].map(|size| Cache::new(size).size);
        assert_eq!(sizes, [0, 1, 4, 4096, 65_536, 65_536]);
    }
}
