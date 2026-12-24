/*
 * @file header.rs
 * @brief Decodes and encodes the ELF64 file header.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Decodes and encodes the ELF64 file header.

use crate::bytes::{Reader, zero_padded};
use crate::segment::Segment;

/// @brief What `e_type` says the file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FileType {
    /// @brief `ET_EXEC`: a program linked at fixed addresses.
    Executable,
    /// @brief `ET_DYN`: a position-independent program or a shared library.
    Dynamic,
    /// @brief Any other value. The kernel refuses it.
    Other(u16),
}

/// @brief The ELF64 file header, with every field as it is in the file.
///
/// The names are those of the ELF specification. Any value can be stored,
/// valid or not. [`Header::default`] is a header that the kernel accepts once
/// `e_phnum` matches the table that follows it.
///
/// ```
/// use tailjump_elf::Header;
///
/// let header = Header { e_entry: 0x40_1000, ..Header::default() };
/// assert_eq!(Header::from_bytes(&header.to_bytes()), header);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(clippy::struct_field_names, reason = "names of the ELF specification")]
pub struct Header {
    /// @brief Identification bytes: magic number, class, byte order, version
    /// and operating system interface. The kernel reads the first four only.
    pub e_ident: [u8; 16],
    /// @brief Kind of file. See [`Header::file_type`].
    pub e_type: u16,
    /// @brief Processor the file is for.
    pub e_machine: u16,
    /// @brief Format version. The kernel ignores it.
    pub e_version: u32,
    /// @brief Address of the first instruction.
    pub e_entry: u64,
    /// @brief File offset of the program header table.
    pub e_phoff: u64,
    /// @brief File offset of the section header table. The kernel ignores it.
    pub e_shoff: u64,
    /// @brief Processor-specific flags. The kernel does not validate them.
    pub e_flags: u32,
    /// @brief Size of this header. The kernel ignores it.
    pub e_ehsize: u16,
    /// @brief Size of one program header.
    pub e_phentsize: u16,
    /// @brief Number of program headers.
    pub e_phnum: u16,
    /// @brief Size of one section header. The kernel ignores it.
    pub e_shentsize: u16,
    /// @brief Number of section headers. The kernel ignores it.
    pub e_shnum: u16,
    /// @brief Index of the section that holds the section names. The kernel
    /// ignores it.
    pub e_shstrndx: u16,
}

impl Header {
    /// @brief Size of the header in the file.
    pub const SIZE: usize = 64;
    /// @brief The four bytes every ELF file starts with.
    pub const MAGIC: [u8; 4] = *b"\x7fELF";
    /// @brief `ET_EXEC`, the `e_type` of a program linked at fixed addresses.
    pub const ET_EXEC: u16 = 2;
    /// @brief `ET_DYN`, the `e_type` of a position-independent file.
    pub const ET_DYN: u16 = 3;
    /// @brief `EM_X86_64`, the only `e_machine` this crate accepts.
    pub const EM_X86_64: u16 = 62;

    /// @brief Decodes a header without validating anything.
    ///
    /// Fields are little-endian whatever `e_ident` says, because the kernel
    /// overlays its own structure on the bytes and never reads `EI_DATA`.
    ///
    /// @param bytes The 64 bytes of the header.
    ///
    /// @return The decoded header.
    #[must_use]
    pub fn from_bytes(bytes: &[u8; Self::SIZE]) -> Self {
        let mut reader = Reader::new(bytes);
        // Fields of a struct literal are evaluated in the order written, which
        // here is the order in the file.
        Self {
            e_ident: reader.array(),
            e_type: reader.u16(),
            e_machine: reader.u16(),
            e_version: reader.u32(),
            e_entry: reader.u64(),
            e_phoff: reader.u64(),
            e_shoff: reader.u64(),
            e_flags: reader.u32(),
            e_ehsize: reader.u16(),
            e_phentsize: reader.u16(),
            e_phnum: reader.u16(),
            e_shentsize: reader.u16(),
            e_shnum: reader.u16(),
            e_shstrndx: reader.u16(),
        }
    }

    /// @brief Encodes the header as it is stored in a file.
    ///
    /// @return The 64 bytes. [`Header::from_bytes`] is the inverse.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::SIZE] {
        zero_padded(
            self.e_ident
                .into_iter()
                .chain(self.e_type.to_le_bytes())
                .chain(self.e_machine.to_le_bytes())
                .chain(self.e_version.to_le_bytes())
                .chain(self.e_entry.to_le_bytes())
                .chain(self.e_phoff.to_le_bytes())
                .chain(self.e_shoff.to_le_bytes())
                .chain(self.e_flags.to_le_bytes())
                .chain(self.e_ehsize.to_le_bytes())
                .chain(self.e_phentsize.to_le_bytes())
                .chain(self.e_phnum.to_le_bytes())
                .chain(self.e_shentsize.to_le_bytes())
                .chain(self.e_shnum.to_le_bytes())
                .chain(self.e_shstrndx.to_le_bytes()),
        )
    }

    /// @brief The first four bytes, which should be [`Header::MAGIC`].
    ///
    /// @return The bytes found.
    #[must_use]
    pub fn magic(&self) -> [u8; 4] {
        Reader::new(&self.e_ident).array()
    }

    /// @brief `EI_CLASS`, the word size. It is 2 in a well-formed ELF64 file.
    ///
    /// @return The raw byte.
    #[must_use]
    pub const fn ident_class(&self) -> u8 {
        let [_, _, _, _, class, ..] = self.e_ident;
        class
    }

    /// @brief `EI_DATA`, the byte order. It is 1 in a little-endian file.
    ///
    /// @return The raw byte.
    #[must_use]
    pub const fn ident_data(&self) -> u8 {
        let [_, _, _, _, _, data, ..] = self.e_ident;
        data
    }

    /// @brief `EI_VERSION`. It is 1 in a well-formed file.
    ///
    /// @return The raw byte.
    #[must_use]
    pub const fn ident_version(&self) -> u8 {
        let [_, _, _, _, _, _, version, ..] = self.e_ident;
        version
    }

    /// @brief Interprets `e_type`.
    ///
    /// @return The kind of file.
    #[must_use]
    pub const fn file_type(&self) -> FileType {
        match self.e_type {
            Self::ET_EXEC => FileType::Executable,
            Self::ET_DYN => FileType::Dynamic,
            other => FileType::Other(other),
        }
    }

    /// @brief Size of the program header table that the header declares.
    ///
    /// @return `e_phnum` times the size of one entry, in bytes.
    #[must_use]
    pub fn segment_table_size(&self) -> u64 {
        // At most 65535 * 56, so it cannot saturate.
        u64::from(self.e_phnum).saturating_mul(u64::from(Segment::ENTRY_SIZE))
    }
}

impl Default for Header {
    /// @brief A well-formed `ET_EXEC` header with an empty program header table
    /// right after it and no sections.
    ///
    /// @return The header.
    fn default() -> Self {
        Self {
            e_ident: *b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0",
            e_type: Self::ET_EXEC,
            e_machine: Self::EM_X86_64,
            e_version: 1,
            e_entry: 0,
            e_phoff: 64,
            e_shoff: 0,
            e_flags: 0,
            e_ehsize: 64,
            e_phentsize: Segment::ENTRY_SIZE,
            e_phnum: 0,
            e_shentsize: 64,
            e_shnum: 0,
            e_shstrndx: 0,
        }
    }
}
