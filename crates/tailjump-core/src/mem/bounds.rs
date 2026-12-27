/*
 * @file bounds.rs
 * @brief Which addresses are canonical and which can be mapped.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Which addresses are canonical and which can be mapped.

use core::error::Error;
use core::fmt;

use super::fault::{Fault, FaultKind};
use super::range::PageRange;

/// @brief Number of levels of the page tables, which decides the canonical
/// addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Paging {
    /// @brief Four levels: 48-bit addresses, of which a program has 47 bits.
    FourLevel,
    /// @brief Five levels: 57-bit addresses, of which a program has 56 bits.
    FiveLevel,
}

impl Paging {
    /// @brief Gives the end of the lower half, where programs live.
    ///
    /// @return The first address that is not canonical.
    #[must_use]
    pub const fn lower_half_end(self) -> u64 {
        match self {
            Self::FourLevel => 1 << 47,
            Self::FiveLevel => 1 << 56,
        }
    }
}

/// @brief The limits of an address space, given by whoever creates it.
///
/// ```
/// use tailjump_core::mem::{Bounds, BoundsError, PageRange, Paging};
///
/// let usable = PageRange::new(0x1_0000, 0x7fff_fffe_f000)?;
/// assert_eq!(Bounds::new(Paging::FourLevel, usable)?.usable(), usable);
///
/// let too_high = PageRange::new(0x7fff_ffff_f000, 0x2000)?;
/// assert_eq!(Bounds::new(Paging::FourLevel, too_high), Err(BoundsError));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Bounds {
    /// @brief Decides which addresses are canonical.
    paging: Paging,
    /// @brief Where mappings can be.
    usable: PageRange,
}

impl Bounds {
    /// @brief Describes an address space.
    ///
    /// @param paging Decides which addresses are canonical.
    ///
    /// @param usable The addresses that can be mapped.
    ///
    /// @return The bounds.
    ///
    /// @retval `Err(BoundsError)` The usable range is not inside the lower half
    /// of the canonical addresses.
    pub fn new(paging: Paging, usable: PageRange) -> Result<Self, BoundsError> {
        if usable.end() > paging.lower_half_end() {
            return Err(BoundsError);
        }
        Ok(Self { paging, usable })
    }

    /// @brief Gives the number of levels of the page tables.
    ///
    /// @return The value given to [`Bounds::new`].
    #[must_use]
    pub const fn paging(&self) -> Paging {
        self.paging
    }

    /// @brief Gives the addresses that can be mapped.
    ///
    /// @return The value given to [`Bounds::new`].
    #[must_use]
    pub const fn usable(&self) -> PageRange {
        self.usable
    }

    /// @brief Tells whether the processor accepts an address.
    ///
    /// @param address The address.
    ///
    /// @return Whether it is canonical. It can be, and be impossible to map.
    #[must_use]
    pub fn is_canonical(&self, address: u64) -> bool {
        self.check_canonical(address, address).is_ok()
    }

    /// @brief Looks for an address that is not canonical.
    ///
    /// @param first Address of the first byte of an access.
    ///
    /// @param last Address of its last byte.
    ///
    /// @return Nothing, if every address is canonical.
    ///
    /// @retval `Err(Fault)` The first address that is not.
    pub(super) fn check_canonical(&self, first: u64, last: u64) -> Result<(), Fault> {
        let hole = self.paging.lower_half_end();
        let upper_half = hole.wrapping_neg();
        let address = first.max(hole);
        if first < upper_half && address <= last {
            return Err(Fault {
                address,
                kind: FaultKind::NonCanonical,
            });
        }
        Ok(())
    }
}

/// @brief The usable range is not inside the lower half of the canonical
/// addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BoundsError;

impl fmt::Display for BoundsError {
    /// @brief Writes a sentence that explains the error.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the usable range is not inside the lower half of the canonical addresses")
    }
}

impl Error for BoundsError {}
