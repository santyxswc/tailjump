/*
 * @file recent.rs
 * @brief Remembers where the pages that were just used are.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 0.7.0
 * @copyright Apache-2.0
 */

//! @brief Remembers where the pages that were just used are.
//!
//! It is what the translation cache of a processor is for. An access asks for
//! the mapping, for its permissions and for the page behind it, and almost
//! always the answers are those of an access just before.
//!
//! What is remembered of a page is what a search gives, and nothing here decides
//! an access that a search would refuse:
//!
//! - It is remembered only after a search found it, with the permissions of its
//!   mapping. A write that has to copy the page first is not among them.
//! - Every change of the mappings, and every resize, forgets everything.
//! - A page that is copied or made is remembered again, in the place of the one
//!   that was read there.

use alloc::vec::Vec;

use super::mapping::Permissions;
use super::object::ObjectId;

/// @brief How many pages are remembered. It is a power of two.
const PLACES: usize = 256;

/// @brief The table that has a page, and its position there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Slot {
    /// @brief The pages of the address space itself.
    Private(usize),
    /// @brief The pages of an object.
    Object(ObjectId, usize),
}

/// @brief One page.
#[derive(Debug, Clone, Copy)]
struct Entry {
    /// @brief Its number in the address space.
    number: u64,
    /// @brief What can be done with it without a search.
    permissions: Permissions,
    /// @brief Where it is.
    slot: Slot,
}

/// @brief The pages that were just used, each one in the place that its number
/// chooses.
#[derive(Debug, Clone, Default)]
pub(super) struct Recent {
    /// @brief The places. None if nothing is remembered.
    entries: Vec<Entry>,
    /// @brief How many times something was remembered.
    searches: u64,
}

impl Recent {
    /// @brief Chooses the place of a page.
    ///
    /// @param number Number of the page.
    ///
    /// @return The position.
    #[inline]
    fn place(number: u64) -> usize {
        let [low, ..] = number.to_le_bytes();
        usize::from(low)
    }

    /// @brief Looks for a page.
    ///
    /// @param number Number of the page in the address space.
    ///
    /// @param needed What will be done with it.
    ///
    /// @return Where it is, or `None` if it has to be searched for. That says
    /// nothing about whether it exists.
    #[inline]
    pub fn find(&self, number: u64, needed: Permissions) -> Option<Slot> {
        let entry = self.entries.get(Self::place(number))?;
        (entry.number == number && entry.permissions.contain(needed)).then_some(entry.slot)
    }

    /// @brief Remembers a page.
    ///
    /// @param number Number of the page in the address space.
    ///
    /// @param permissions What can be done with it without a search.
    ///
    /// @param slot Where it is.
    pub fn remember(&mut self, number: u64, permissions: Permissions, slot: Slot) {
        let entry = Entry {
            number,
            permissions,
            slot,
        };
        if self.entries.is_empty() {
            // No address has this number.
            let nothing = Entry {
                number: u64::MAX,
                ..entry
            };
            self.entries.resize(PLACES, nothing);
        }
        if let Some(place) = self.entries.get_mut(Self::place(number)) {
            *place = entry;
        }
    }

    /// @brief Counts a search.
    pub const fn searched(&mut self) {
        self.searches = self.searches.wrapping_add(1);
    }

    /// @brief Tells how many searches there were.
    ///
    /// @return The count.
    pub const fn searches(&self) -> u64 {
        self.searches
    }

    /// @brief Forgets everything.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}
