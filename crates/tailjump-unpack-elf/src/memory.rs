/*
 * @file memory.rs
 * @brief Reads the memory of a program, running or dumped.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Reads the memory of a program, running or dumped.

use alloc::vec::Vec;

use tailjump_core::mem::{AddressSpace, PageRange};
use tailjump_unpack::Dump;

/// @brief Memory that can be read whatever the permissions are.
pub(crate) trait Memory {
    /// @brief Copies bytes.
    ///
    /// @param address Address of the first one.
    ///
    /// @param\[out\] bytes Receives them.
    ///
    /// @return `None` if some of them does not exist.
    fn read(&self, address: u64, bytes: &mut [u8]) -> Option<()>;

    /// @brief Lists the mappings that start at an address or before it.
    ///
    /// @param address The address.
    ///
    /// @param most How many are wanted.
    ///
    /// @return The last ones, the nearest first.
    fn mappings_before(&self, address: u64, most: usize) -> Vec<PageRange>;

    /// @brief Reads a 64-bit number.
    ///
    /// @param address Its address.
    ///
    /// @return The number, or `None` if it does not exist.
    fn word(&self, address: u64) -> Option<u64> {
        let mut bytes = [0; 8];
        self.read(address, &mut bytes)?;
        Some(u64::from_le_bytes(bytes))
    }
}

/// @brief The nearest ranges, of those that start at an address or before it.
///
/// @param ranges The ranges, in order.
///
/// @param address The address.
///
/// @param most How many are wanted.
///
/// @return The last ones, the nearest first.
fn nearest(ranges: impl Iterator<Item = PageRange>, address: u64, most: usize) -> Vec<PageRange> {
    let mut found: Vec<PageRange> = ranges
        .take_while(|range| range.start() <= address)
        .collect();
    found.reverse();
    found.truncate(most);
    found
}

impl Memory for AddressSpace {
    /// @brief Copies bytes.
    ///
    /// @param address Address of the first one.
    ///
    /// @param\[out\] bytes Receives them.
    ///
    /// @return `None` if some of them does not exist.
    fn read(&self, address: u64, bytes: &mut [u8]) -> Option<()> {
        self.peek(address, bytes).ok()
    }

    /// @brief Lists the mappings that start at an address or before it.
    ///
    /// @param address The address.
    ///
    /// @param most How many are wanted.
    ///
    /// @return The last ones, the nearest first.
    fn mappings_before(&self, address: u64, most: usize) -> Vec<PageRange> {
        nearest(self.mappings().map(|mapping| mapping.range), address, most)
    }
}

impl Memory for Dump {
    /// @brief Copies bytes.
    ///
    /// @param address Address of the first one.
    ///
    /// @param\[out\] bytes Receives them.
    ///
    /// @return `None` if some of them does not exist.
    fn read(&self, address: u64, bytes: &mut [u8]) -> Option<()> {
        let found = Self::read(self, address, bytes.len())?;
        bytes.copy_from_slice(&found);
        Some(())
    }

    /// @brief Lists the mappings that start at an address or before it.
    ///
    /// @param address The address.
    ///
    /// @param most How many are wanted.
    ///
    /// @return The last ones, the nearest first.
    fn mappings_before(&self, address: u64, most: usize) -> Vec<PageRange> {
        nearest(
            self.regions.iter().map(|region| region.range),
            address,
            most,
        )
    }
}
