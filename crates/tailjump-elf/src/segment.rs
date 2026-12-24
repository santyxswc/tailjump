/*
 * @file segment.rs
 * @brief Decodes and encodes ELF64 program headers.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Decodes and encodes ELF64 program headers.

use core::fmt;
use core::ops::BitOr;

use crate::bytes::{Reader, zero_padded};

/// @brief What a program header describes, from `p_type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SegmentKind {
    /// @brief `PT_NULL`: an unused entry.
    Null,
    /// @brief `PT_LOAD`: a part of the file that is mapped into memory.
    Load,
    /// @brief `PT_DYNAMIC`: data for the dynamic linker.
    Dynamic,
    /// @brief `PT_INTERP`: path of the program interpreter.
    Interp,
    /// @brief `PT_NOTE`: auxiliary information.
    Note,
    /// @brief `PT_PHDR`: the program header table itself.
    Phdr,
    /// @brief `PT_TLS`: template of the thread-local storage.
    Tls,
    /// @brief `PT_GNU_EH_FRAME`: index of the unwinding tables.
    GnuEhFrame,
    /// @brief `PT_GNU_STACK`: permissions of the stack.
    GnuStack,
    /// @brief `PT_GNU_RELRO`: data that is read-only after relocation.
    GnuRelro,
    /// @brief `PT_GNU_PROPERTY`: properties of the program.
    GnuProperty,
    /// @brief Any other value.
    Other(u32),
}

impl SegmentKind {
    /// @brief Interprets a `p_type` value.
    ///
    /// @param raw Value of the field.
    ///
    /// @return The kind of segment.
    #[must_use]
    pub const fn from_raw(raw: u32) -> Self {
        match raw {
            0 => Self::Null,
            1 => Self::Load,
            2 => Self::Dynamic,
            3 => Self::Interp,
            4 => Self::Note,
            6 => Self::Phdr,
            7 => Self::Tls,
            0x6474_e550 => Self::GnuEhFrame,
            0x6474_e551 => Self::GnuStack,
            0x6474_e552 => Self::GnuRelro,
            0x6474_e553 => Self::GnuProperty,
            other => Self::Other(other),
        }
    }

    /// @brief Gives the `p_type` value of a kind.
    ///
    /// @return The value to store in the field.
    #[must_use]
    pub const fn to_raw(self) -> u32 {
        match self {
            Self::Null => 0,
            Self::Load => 1,
            Self::Dynamic => 2,
            Self::Interp => 3,
            Self::Note => 4,
            Self::Phdr => 6,
            Self::Tls => 7,
            Self::GnuEhFrame => 0x6474_e550,
            Self::GnuStack => 0x6474_e551,
            Self::GnuRelro => 0x6474_e552,
            Self::GnuProperty => 0x6474_e553,
            Self::Other(raw) => raw,
        }
    }
}

/// @brief Permissions of a segment, from `p_flags`.
///
/// Bits without a meaning are kept, and the kernel ignores them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct SegmentFlags(u32);

impl SegmentFlags {
    /// @brief `PF_X`: the segment can be executed.
    pub const EXECUTE: Self = Self(1);
    /// @brief `PF_W`: the segment can be written.
    pub const WRITE: Self = Self(2);
    /// @brief `PF_R`: the segment can be read.
    pub const READ: Self = Self(4);

    /// @brief Wraps a `p_flags` value.
    ///
    /// @param bits Value of the field.
    ///
    /// @return The flags.
    #[must_use]
    pub const fn from_bits(bits: u32) -> Self {
        Self(bits)
    }

    /// @brief Gives the `p_flags` value.
    ///
    /// @return The value to store in the field.
    #[must_use]
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// @brief Tells whether every bit of another value is set.
    ///
    /// @param other Bits to look for.
    ///
    /// @return `true` if all of them are set.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

impl BitOr for SegmentFlags {
    type Output = Self;

    /// @brief Joins two sets of flags.
    ///
    /// @param other The other set.
    ///
    /// @return The bits set in either.
    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl fmt::Display for SegmentFlags {
    /// @brief Writes the permissions as `rwx`, with `-` for the missing ones.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (flag, name) in [(Self::READ, "r"), (Self::WRITE, "w"), (Self::EXECUTE, "x")] {
            f.write_str(if self.contains(flag) { name } else { "-" })?;
        }
        Ok(())
    }
}

/// @brief An ELF64 program header, with every field as it is in the file.
///
/// The names are those of the ELF specification. Any value can be stored,
/// valid or not. The default is all zeros, which is a `PT_NULL` entry.
///
/// ```
/// use tailjump_elf::{Segment, SegmentKind};
///
/// let segment = Segment { p_type: 1, p_vaddr: 0x40_0000, ..Segment::default() };
/// assert_eq!(segment.kind(), SegmentKind::Load);
/// assert_eq!(Segment::from_bytes(&segment.to_bytes()), segment);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[allow(clippy::struct_field_names, reason = "names of the ELF specification")]
pub struct Segment {
    /// @brief Kind of segment. See [`Segment::kind`].
    pub p_type: u32,
    /// @brief Permissions. See [`Segment::flags`].
    pub p_flags: u32,
    /// @brief File offset of the first byte.
    pub p_offset: u64,
    /// @brief Address of the first byte in memory.
    pub p_vaddr: u64,
    /// @brief Physical address. The kernel ignores it.
    pub p_paddr: u64,
    /// @brief Number of bytes taken from the file.
    pub p_filesz: u64,
    /// @brief Number of bytes in memory. Those past `p_filesz` are zero.
    pub p_memsz: u64,
    /// @brief Alignment in memory and in the file.
    pub p_align: u64,
}

impl Segment {
    /// @brief Size of a program header in the file.
    pub const SIZE: usize = 56;
    /// @brief The same size, with the type of `e_phentsize`.
    pub const ENTRY_SIZE: u16 = 56;

    /// @brief Decodes a program header without validating anything.
    ///
    /// @param bytes The 56 bytes of the entry.
    ///
    /// @return The decoded program header.
    #[must_use]
    pub fn from_bytes(bytes: &[u8; Self::SIZE]) -> Self {
        let mut reader = Reader::new(bytes);
        // Evaluated in the order written, which is the order in the file.
        Self {
            p_type: reader.u32(),
            p_flags: reader.u32(),
            p_offset: reader.u64(),
            p_vaddr: reader.u64(),
            p_paddr: reader.u64(),
            p_filesz: reader.u64(),
            p_memsz: reader.u64(),
            p_align: reader.u64(),
        }
    }

    /// @brief Encodes the program header as it is stored in a file.
    ///
    /// @return The 56 bytes. [`Segment::from_bytes`] is the inverse.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::SIZE] {
        zero_padded(
            self.p_type
                .to_le_bytes()
                .into_iter()
                .chain(self.p_flags.to_le_bytes())
                .chain(self.p_offset.to_le_bytes())
                .chain(self.p_vaddr.to_le_bytes())
                .chain(self.p_paddr.to_le_bytes())
                .chain(self.p_filesz.to_le_bytes())
                .chain(self.p_memsz.to_le_bytes())
                .chain(self.p_align.to_le_bytes()),
        )
    }

    /// @brief Interprets `p_type`.
    ///
    /// @return The kind of segment.
    #[must_use]
    pub const fn kind(&self) -> SegmentKind {
        SegmentKind::from_raw(self.p_type)
    }

    /// @brief Interprets `p_flags`.
    ///
    /// @return The permissions.
    #[must_use]
    pub const fn flags(&self) -> SegmentFlags {
        SegmentFlags::from_bits(self.p_flags)
    }

    /// @brief Tells whether the segment is a `PT_LOAD`.
    ///
    /// @return `true` if the kernel maps it.
    pub(crate) fn is_load(&self) -> bool {
        self.kind() == SegmentKind::Load
    }

    /// @brief Tells whether an address is inside the segment in memory.
    ///
    /// @param address Address to look for, before relocation.
    ///
    /// @return `true` if it is one of the `p_memsz` bytes.
    #[must_use]
    pub const fn contains_address(&self, address: u64) -> bool {
        match address.checked_sub(self.p_vaddr) {
            Some(distance) => distance < self.p_memsz,
            None => false,
        }
    }
}
