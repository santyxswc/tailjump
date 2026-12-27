/*
 * @file dump.rs
 * @brief The memory of a program at the moment in which it starts.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief The memory of a program at the moment in which it starts.

use alloc::vec::Vec;
use core::error::Error;
use core::fmt;
use core::ops::Range;

use tailjump_core::cpu::Cpu;
use tailjump_core::mem::{AddressSpace, PAGE_SIZE, PageRange, Permissions};

use crate::shadow::{PAGE_BYTES, stored};

/// @brief Bytes in a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    /// @brief Address of the first one.
    pub address: u64,
    /// @brief The bytes, a whole number of pages.
    pub bytes: Vec<u8>,
}

/// @brief A mapping and its content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    /// @brief Where it is.
    pub range: PageRange,
    /// @brief What the program can do with it.
    pub permissions: Permissions,
    /// @brief The content, in order. What is between two pieces was never
    /// written and reads as zeros.
    pub pieces: Vec<Piece>,
}

/// @brief The registers and the memory of a program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dump {
    /// @brief The registers. RIP is where the program starts.
    pub cpu: Cpu,
    /// @brief Where the analysis started: the entry point of the packed file.
    /// What says that a program starts there is about the packer.
    pub start: u64,
    /// @brief The mappings, in order.
    pub regions: Vec<Region>,
    /// @brief The code that jumped to the program, if it was generated: the
    /// executed bytes around the branch, without a gap. It is of the packer, and
    /// it can be next to the program.
    pub trampoline: Option<Range<u64>>,
}

/// @brief The dump has more bytes than the limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DumpTooLarge {
    /// @brief The limit.
    pub limit: u64,
}

impl fmt::Display for DumpTooLarge {
    /// @brief Writes a sentence that explains it.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the memory of the program has more than {} bytes",
            self.limit
        )
    }
}

impl Error for DumpTooLarge {}

impl Dump {
    /// @brief Copies the memory of a program.
    ///
    /// @param cpu The registers.
    ///
    /// @param space The memory.
    ///
    /// @param start See [`Dump::start`].
    ///
    /// @param trampoline See [`Dump::trampoline`].
    ///
    /// @param limit Most bytes that are copied.
    ///
    /// @return The copy.
    ///
    /// @retval `Err(DumpTooLarge)` There are more.
    pub(crate) fn new(
        cpu: &Cpu,
        space: &AddressSpace,
        start: u64,
        trampoline: Option<Range<u64>>,
        limit: u64,
    ) -> Result<Self, DumpTooLarge> {
        let mut rest = limit;
        let mut regions = Vec::new();
        for mapping in space.mappings() {
            let mut pieces: Vec<Piece> = Vec::new();
            for address in stored(space, mapping.range) {
                rest = rest.checked_sub(PAGE_SIZE).ok_or(DumpTooLarge { limit })?;
                let mut page = [0; PAGE_BYTES];
                if space.peek(address, &mut page).is_err() {
                    // Past the end of the object, where there is nothing.
                    continue;
                }
                match pieces.last_mut() {
                    Some(piece) if end(piece) == address => piece.bytes.extend_from_slice(&page),
                    _ => pieces.push(Piece {
                        address,
                        bytes: page.to_vec(),
                    }),
                }
            }
            regions.push(Region {
                range: mapping.range,
                permissions: mapping.permissions,
                pieces,
            });
        }
        Ok(Self {
            cpu: cpu.clone(),
            start,
            regions,
            trampoline,
        })
    }

    /// @brief Gives the mapping of an address.
    ///
    /// @param address The address.
    ///
    /// @return The region, or `None` if nothing is mapped there.
    #[must_use]
    pub fn region(&self, address: u64) -> Option<&Region> {
        self.regions
            .iter()
            .find(|region| region.range.contains(address))
    }

    /// @brief Copies bytes out of the dump. They can be in several mappings.
    ///
    /// @param address Address of the first one.
    ///
    /// @param length How many. Nothing is reserved for them until it is known
    /// that all of them are mapped.
    ///
    /// @return The bytes, or `None` if some of them is not mapped.
    #[must_use]
    pub fn read(&self, address: u64, length: usize) -> Option<Vec<u8>> {
        let stop = address.checked_add(u64::try_from(length).ok()?)?;
        let mut mapped = address;
        while mapped < stop {
            mapped = self.region(mapped)?.range.end();
        }
        let mut bytes = alloc::vec![0; length];
        for piece in self.regions.iter().flat_map(|region| &region.pieces) {
            let from = piece.address.max(address);
            let to = end(piece).min(stop);
            if from >= to {
                continue;
            }
            let target = position(from, address)?..position(to, address)?;
            let source = position(from, piece.address)?..position(to, piece.address)?;
            bytes
                .get_mut(target)?
                .copy_from_slice(piece.bytes.get(source)?);
        }
        Some(bytes)
    }
}

/// @brief The distance between two addresses, as a position in a buffer.
///
/// @param address The address.
///
/// @param start The first address of the buffer.
///
/// @return The position, or `None` if the address is before it.
fn position(address: u64, start: u64) -> Option<usize> {
    usize::try_from(address.checked_sub(start)?).ok()
}

/// @brief The address after a piece.
///
/// @param piece The piece.
///
/// @return The address.
fn end(piece: &Piece) -> u64 {
    let length = u64::try_from(piece.bytes.len()).unwrap_or(u64::MAX);
    piece.address.saturating_add(length)
}

/// @brief Turns a dump into a file, or into anything else.
pub trait Rebuilder {
    /// @brief What it makes.
    type Output;
    /// @brief Why it could not.
    type Error;

    /// @brief Rebuilds the program.
    ///
    /// @param dump The program when it starts.
    ///
    /// @return The result. The same dump gives always the same one.
    ///
    /// @retval `Err(_)` The dump does not have what is needed.
    fn rebuild(&self, dump: &Dump) -> Result<Self::Output, Self::Error>;
}
