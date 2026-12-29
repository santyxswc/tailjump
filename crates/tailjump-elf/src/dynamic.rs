/*
 * @file dynamic.rs
 * @brief Reads the dynamic section, which is for the dynamic linker.
 * @author Santiago Caicedo
 * @date 2026-12-29
 * @since 1.1.0
 * @copyright Apache-2.0
 */

//! @brief Reads the dynamic section, which is for the dynamic linker.
//!
//! The kernel never looks at it. It is the only thing that says that a file is a
//! library and where its initialization is.

use alloc::vec::Vec;

use crate::elf::Elf;
use crate::header::FileType;
use crate::segment::{Segment, SegmentKind};

/// @brief The dynamic section of a file.
///
/// ```
/// use tailjump_elf::{Dynamic, Header, Segment, parse};
///
/// // A library of one segment, with DT_SONAME and DT_INIT.
/// let header = Header { e_type: Header::ET_DYN, e_phnum: 2, ..Header::default() };
/// let all = Segment { p_type: 1, p_flags: 5, p_filesz: 224, p_memsz: 224, ..Segment::default() };
/// let table = Segment { p_type: 2, p_offset: 176, p_vaddr: 176, p_filesz: 48, ..all };
/// let words: [u64; 6] = [14, 1, 12, 0xd0, 0, 0];
/// let mut file = [&header.to_bytes()[..], &all.to_bytes(), &table.to_bytes()].concat();
/// file.extend(words.iter().flat_map(|word| word.to_le_bytes()));
///
/// let elf = parse(&file)?;
/// let dynamic = Dynamic::read(&file, &elf).ok_or("it has one")?;
/// assert_eq!(dynamic.value(Dynamic::INIT), Some(0xd0));
/// assert!(dynamic.is_library(&elf));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dynamic {
    /// @brief The tag and the value of each entry, before the one that ends it.
    entries: Vec<(u64, u64)>,
}

impl Dynamic {
    /// @brief `DT_NEEDED`: the name of another library.
    pub const NEEDED: u64 = 1;
    /// @brief `DT_INIT`: the address of the function that initializes it.
    pub const INIT: u64 = 12;
    /// @brief `DT_SONAME`: the name of this library.
    pub const SONAME: u64 = 14;
    /// @brief `DT_FLAGS_1`.
    pub const FLAGS_1: u64 = 0x6fff_fffb;
    /// @brief `DF_1_PIE`, in `DT_FLAGS_1`: it is a program.
    pub const PIE: u64 = 0x0800_0000;
    /// @brief Size of an entry in bytes.
    pub const ENTRY_SIZE: usize = 16;

    /// @brief Reads the dynamic section of a file.
    ///
    /// The dynamic linker finds it by its address in memory, and so does this:
    /// the offset in `PT_DYNAMIC` is not used, and can be a lie.
    ///
    /// @param file Contents of the whole file.
    ///
    /// @param elf The headers of the same file.
    ///
    /// @return The section, or `None` if there is no `PT_DYNAMIC`, or if it is not
    /// in the contents of a loaded segment.
    #[must_use]
    pub fn read(file: &[u8], elf: &Elf<'_>) -> Option<Self> {
        let of = |kind| {
            let mut segments = elf.segments().iter().rev();
            segments.find(move |segment: &&Segment| segment.kind() == kind)
        };
        let address = of(SegmentKind::Dynamic)?.p_vaddr;
        // Of two segments with the address, the one that is mapped later stays.
        let (load, distance) = elf.segments().iter().rev().find_map(|segment| {
            let distance = address.checked_sub(segment.p_vaddr)?;
            let inside = segment.kind() == SegmentKind::Load && distance < segment.p_filesz;
            inside.then_some((segment, distance))
        })?;
        let start = usize::try_from(load.p_offset.checked_add(distance)?).ok()?;
        let length = usize::try_from(load.p_filesz.checked_sub(distance)?).ok()?;
        let rest = file.get(start..)?;
        Some(Self::from_bytes(rest.get(..length).unwrap_or(rest)))
    }

    /// @brief Reads the entries.
    ///
    /// @param bytes The section, and whatever is after it.
    ///
    /// @return The entries up to `DT_NULL`, or to the last whole one.
    #[must_use]
    pub fn from_bytes(bytes: &[u8]) -> Self {
        let (entries, _) = bytes.as_chunks::<{ Self::ENTRY_SIZE }>();
        let entries = entries.iter().map(|entry| {
            let (words, _) = entry.as_chunks::<8>();
            let mut words = words.iter().map(|word| u64::from_le_bytes(*word));
            let mut next = || words.next().unwrap_or_default();
            (next(), next())
        });
        Self {
            entries: entries.take_while(|(tag, _)| *tag != 0).collect(),
        }
    }

    /// @brief Finds an entry.
    ///
    /// @param tag Its tag.
    ///
    /// @return Its position. If there are several it is the last one, which is
    /// the one that the dynamic linkers of glibc and musl use.
    #[must_use]
    pub fn position(&self, tag: u64) -> Option<usize> {
        self.entries.iter().rposition(|(found, _)| *found == tag)
    }

    /// @brief Gives the value of an entry.
    ///
    /// @param tag Its tag.
    ///
    /// @return The value, or `None` if there is no such entry.
    #[must_use]
    pub fn value(&self, tag: u64) -> Option<u64> {
        let entry = self.entries.get(self.position(tag)?)?;
        Some(entry.1)
    }

    /// @brief Tells whether the file can only be a library that somebody else
    /// loads and initializes.
    ///
    /// A static program that is position independent is `ET_DYN` too, and can have
    /// a dynamic section with `DT_INIT`. What it does not have is a name as a
    /// library or a need of others: without an interpreter nobody would load
    /// them. The entry point has to be zero, or the same as `DT_INIT`, so that
    /// there is no other place where the file could start.
    ///
    /// @param elf The headers of the same file.
    ///
    /// @return `true` if it is one. `false` says nothing: a file can be a library
    /// and a program at once.
    #[must_use]
    pub fn is_library(&self, elf: &Elf<'_>) -> bool {
        let entry = elf.header().e_entry;
        let has = |tag| self.position(tag).is_some();
        let program = self.value(Self::FLAGS_1).unwrap_or_default() & Self::PIE != 0;
        elf.header().file_type() == FileType::Dynamic
            && elf.interpreter().is_none()
            && !program
            && (has(Self::NEEDED) || has(Self::SONAME))
            && self
                .value(Self::INIT)
                .is_some_and(|init| entry == 0 || entry == init)
    }
}
