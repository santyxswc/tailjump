/*
 * @file image.rs
 * @brief Finds the headers of a program in its own memory.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Finds the headers of a program in its own memory.

use alloc::vec::Vec;

use tailjump_elf::{FileType, Header, Segment, SegmentKind};

use crate::memory::Memory;

/// @brief Mappings that are looked at. The first segment of a program is not
/// far from its code.
const NEAR: usize = 16;

/// @brief Most program headers that Linux accepts.
pub(crate) const MOST_SEGMENTS: u16 = 1170;

/// @brief The headers of a program that is in memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Image {
    /// @brief The file header.
    pub header: Header,
    /// @brief The program headers.
    pub segments: Vec<Segment>,
    /// @brief What was added to every address of the file. It wraps.
    pub bias: u64,
}

impl Image {
    /// @brief Reads the headers at an address.
    ///
    /// @param memory The memory.
    ///
    /// @param address Where the file header would be.
    ///
    /// @return The headers, or `None` if there are none that Linux would load
    /// there.
    pub fn read(memory: &impl Memory, address: u64) -> Option<Self> {
        let mut bytes = [0; Header::SIZE];
        memory.read(address, &mut bytes)?;
        let header = Header::from_bytes(&bytes);
        if header.magic() != Header::MAGIC
            || matches!(header.file_type(), FileType::Other(_))
            || header.e_machine != Header::EM_X86_64
            || header.e_phentsize != Segment::ENTRY_SIZE
            || header.e_phnum > MOST_SEGMENTS
        {
            return None;
        }
        let table = address.checked_add(header.e_phoff)?;
        let mut segments = Vec::new();
        for index in 0..header.e_phnum {
            let offset = u64::from(index).checked_mul(Segment::ENTRY_SIZE.into())?;
            let mut bytes = [0; Segment::SIZE];
            memory.read(table.checked_add(offset)?, &mut bytes)?;
            segments.push(Segment::from_bytes(&bytes));
        }
        // The segment that has the file header says what its address was.
        let first = segments
            .iter()
            .find(|segment| segment.kind() == SegmentKind::Load && segment.p_offset < 4096)?;
        let start = first.p_vaddr.wrapping_sub(first.p_offset);
        let bias = address.wrapping_sub(start);
        if header.file_type() == FileType::Executable && bias != 0 {
            return None;
        }
        Some(Self {
            header,
            segments,
            bias,
        })
    }

    /// @brief Looks for the headers of the program that has an address.
    ///
    /// @param memory The memory.
    ///
    /// @param address The address.
    ///
    /// @return The nearest headers before it that have a segment there.
    pub fn around(memory: &impl Memory, address: u64) -> Option<Self> {
        memory
            .mappings_before(address, NEAR)
            .into_iter()
            .filter_map(|range| Self::read(memory, range.start()))
            .find(|image| image.contains(address))
    }

    /// @brief Tells whether a loaded segment has an address.
    ///
    /// @param address The address.
    ///
    /// @return `true` if one does.
    fn contains(&self, address: u64) -> bool {
        self.segments.iter().any(|segment| {
            segment.kind() == SegmentKind::Load
                && segment.contains_address(address.wrapping_sub(self.bias))
        })
    }

    /// @brief Gives the address where the program starts.
    ///
    /// @return The address.
    pub const fn entry(&self) -> u64 {
        self.header.e_entry.wrapping_add(self.bias)
    }
}
