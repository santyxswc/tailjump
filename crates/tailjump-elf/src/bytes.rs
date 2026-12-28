/*
 * @file bytes.rs
 * @brief Reads and writes little-endian fields without indexing.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Reads and writes little-endian fields without indexing.

#[cfg(kani)]
mod proofs;

/// @brief Reads consecutive little-endian fields from a slice.
///
/// Bytes past the end read as zero. The callers pass arrays of the exact size,
/// so this only gives the reader a total definition that cannot panic.
pub(crate) struct Reader<'a> {
    /// @brief Bytes not read yet.
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    /// @brief Starts reading at the first byte.
    ///
    /// @param bytes Bytes to read.
    ///
    /// @return A reader positioned at the start.
    pub(crate) const fn new(bytes: &'a [u8]) -> Self {
        Self { rest: bytes }
    }

    /// @brief Takes the next `N` bytes.
    ///
    /// @return The bytes, or zeros if fewer than `N` are left.
    pub(crate) fn array<const N: usize>(&mut self) -> [u8; N] {
        if let Some((head, tail)) = self.rest.split_first_chunk::<N>() {
            self.rest = tail;
            *head
        } else {
            self.rest = &[];
            [0; N]
        }
    }

    /// @brief Takes a 16-bit field.
    ///
    /// @return The value.
    pub(crate) fn u16(&mut self) -> u16 {
        u16::from_le_bytes(self.array())
    }

    /// @brief Takes a 32-bit field.
    ///
    /// @return The value.
    pub(crate) fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.array())
    }

    /// @brief Takes a 64-bit field.
    ///
    /// @return The value.
    pub(crate) fn u64(&mut self) -> u64 {
        u64::from_le_bytes(self.array())
    }
}

/// @brief Collects bytes into an array, padding with zeros.
///
/// @param bytes Bytes to copy. Those past `N` are ignored.
///
/// @return The array.
pub(crate) fn zero_padded<const N: usize>(bytes: impl IntoIterator<Item = u8>) -> [u8; N] {
    let mut out = [0; N];
    for (slot, byte) in out.iter_mut().zip(bytes) {
        *slot = byte;
    }
    out
}

/// @brief Borrows a range of a file given by two values of the file.
///
/// @param file The whole file.
///
/// @param offset First byte of the range.
///
/// @param size Length of the range in bytes.
///
/// @return The bytes, or `None` if any part of the range is outside the file.
pub(crate) fn range(file: &[u8], offset: u64, size: u64) -> Option<&[u8]> {
    let end = offset.checked_add(size)?;
    file.get(usize::try_from(offset).ok()?..usize::try_from(end).ok()?)
}

/// @brief Length of a slice as a 64-bit value.
///
/// @param bytes The slice.
///
/// @return Its length.
pub(crate) fn length(bytes: &[u8]) -> u64 {
    // No supported target has a usize wider than 64 bits.
    u64::try_from(bytes.len()).unwrap_or(u64::MAX)
}
