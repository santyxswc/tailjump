/*
 * @file rebuild.rs
 * @brief Turns the dump of a program into an ELF file.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Turns the dump of a program into an ELF file.

use alloc::vec::Vec;
use core::error::Error;
use core::fmt;
use core::ops::Range;

use tailjump_core::inst::Gpr;
use tailjump_core::mem::{Access, PAGE_SIZE, Permissions};
use tailjump_elf::{Header, Part, Segment, SegmentFlags, SegmentKind, WriteError, write};
use tailjump_unpack::{Dump, Rebuilder, Region};

use crate::image::{Image, MOST_SEGMENTS};
use crate::stack::{AT_ENTRY, AT_PHDR, StartStack};

/// @brief Why a file was not rebuilt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum RebuildError {
    /// @brief The memory has no ELF header for this program.
    NoHeader,
    /// @brief The packer of a library has several headers for it, and nothing
    /// says which ones are the original ones.
    SeveralHeaders,
    /// @brief The dynamic section of a library has no `DT_INIT`, or it leads to a
    /// place where nothing started.
    Initialization,
    /// @brief A segment of the header is not mapped, or not completely.
    NotMapped {
        /// @brief Index of the program header.
        segment: usize,
    },
    /// @brief The program cannot do with a segment what the header says.
    Permissions {
        /// @brief Index of the program header.
        segment: usize,
    },
    /// @brief The part of a segment that has to be zero when the program starts
    /// is not.
    NotZero {
        /// @brief Index of the program header.
        segment: usize,
        /// @brief Address of the first byte that is not zero.
        address: u64,
    },
    /// @brief There are more mappings than program headers in a file.
    TooManyMappings,
    /// @brief The file cannot be written.
    Write(WriteError),
}

impl fmt::Display for RebuildError {
    /// @brief Writes a sentence that explains the error.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoHeader => f.write_str("the memory has no ELF header of the program"),
            Self::SeveralHeaders => {
                f.write_str("the packer has several different ELF headers of the library")
            }
            Self::Initialization => {
                f.write_str("DT_INIT in memory is not where the library started")
            }
            Self::NotMapped { segment } => {
                write!(f, "segment {segment} of the header is not mapped")
            }
            Self::Permissions { segment } => write!(
                f,
                "segment {segment} of the header has permissions that the memory does not"
            ),
            Self::NotZero { segment, address } => write!(
                f,
                "segment {segment} has something at {address:#x}, where the header says zeros"
            ),
            Self::TooManyMappings => f.write_str("there are too many mappings for a file"),
            Self::Write(error) => error.fmt(f),
        }
    }
}

impl Error for RebuildError {}

impl From<WriteError> for RebuildError {
    /// @brief Wraps an error of the writer.
    ///
    /// @param error The error.
    ///
    /// @return The reason.
    fn from(error: WriteError) -> Self {
        Self::Write(error)
    }
}

/// @brief Writes zeros over the bytes of the trampoline.
///
/// @param dump The dump that says where it is.
///
/// @param address Address of the bytes.
///
/// @param\[in,out\] bytes The bytes.
fn erase_trampoline(dump: &Dump, address: u64, bytes: &mut [u8]) {
    if let Some(trampoline) = &dump.trampoline {
        for (address, byte) in (address..).zip(bytes) {
            if trampoline.contains(&address) {
                *byte = 0;
            }
        }
    }
}

/// @brief Rebuilds the file with the ELF header that the program has in memory.
///
/// The headers are written as they are, so each loaded segment of the file is
/// what was in memory, byte by byte, except for the trampoline of the packer.
/// Nothing outside the segments can be recovered: the section table is not in
/// memory, although the header may still say where it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReuseHeader {
    /// @brief Largest size of the file.
    pub limit: u64,
}

/// @brief What a loaded segment has in the file.
pub(crate) struct Content {
    /// @brief Where it goes in the file.
    pub offset: u64,
    /// @brief Where it was in memory.
    pub address: u64,
    /// @brief The bytes, without the trampoline.
    pub bytes: Vec<u8>,
}

/// @brief Takes the loaded segments of a program from the memory.
///
/// @param dump The dump.
///
/// @param image The headers.
///
/// @param limit Most bytes of all of them.
///
/// @return The contents, in the order of the headers.
///
/// @retval `Err(RebuildError)` The headers do not describe the memory, or there
/// are too many bytes.
pub(crate) fn segments(
    dump: &Dump,
    image: &Image,
    limit: u64,
) -> Result<Vec<Content>, RebuildError> {
    let mut contents = Vec::new();
    let mut rest = limit;
    for (index, segment) in image.segments.iter().enumerate() {
        if segment.kind() != SegmentKind::Load {
            continue;
        }
        let start = segment.p_vaddr.wrapping_add(image.bias);
        check(dump, index, segment, start)?;
        // Before reading them, because the header can say any size.
        rest = rest
            .checked_sub(segment.p_filesz)
            .ok_or(WriteError::TooLarge {
                size: segment.p_offset.saturating_add(segment.p_filesz),
                limit,
            })?;
        let length = usize::try_from(segment.p_filesz).unwrap_or(usize::MAX);
        let mut bytes =
            Dump::read(dump, start, length).ok_or(RebuildError::NotMapped { segment: index })?;
        erase_trampoline(dump, start, &mut bytes);
        contents.push(Content {
            offset: segment.p_offset,
            address: start,
            bytes,
        });
    }
    Ok(contents)
}

/// @brief Writes the file of a program.
///
/// @param image The headers.
///
/// @param contents What the loaded segments have.
///
/// @param limit Most bytes of the file.
///
/// @return The file.
///
/// @retval `Err(RebuildError::Write)` It cannot be written.
pub(crate) fn write_image(
    image: &Image,
    contents: &[Content],
    limit: u64,
) -> Result<Vec<u8>, RebuildError> {
    let parts: Vec<Part<'_>> = contents
        .iter()
        .map(|content| Part {
            offset: content.offset,
            bytes: &content.bytes,
        })
        .collect();
    Ok(write(&image.header, &image.segments, &parts, limit)?)
}

/// @brief Checks that a segment is in memory as the header says.
///
/// @param dump The dump.
///
/// @param index Index of the program header.
///
/// @param segment The program header.
///
/// @param start Address of the segment.
///
/// @return Nothing.
///
/// @retval `Err(RebuildError)` It is not.
fn check(dump: &Dump, index: usize, segment: &Segment, start: u64) -> Result<(), RebuildError> {
    let missing = RebuildError::NotMapped { segment: index };
    let end = start.checked_add(segment.p_memsz).ok_or(missing)?;
    let contents = start.checked_add(segment.p_filesz).ok_or(missing)?;
    if contents > end {
        return Err(missing);
    }
    let mut address = start;
    while address < end {
        let region = dump.region(address).ok_or(missing)?;
        let flags = segment_flags(region.permissions);
        if !flags.contains(SegmentFlags::from_bits(segment.p_flags & 7)) {
            return Err(RebuildError::Permissions { segment: index });
        }
        address = region.range.end();
    }
    let trampoline = dump.trampoline.clone().unwrap_or_default();
    for piece in dump.regions.iter().flat_map(|region| &region.pieces) {
        for (address, byte) in (piece.address..).zip(&piece.bytes) {
            if *byte != 0 && (contents..end).contains(&address) && !trampoline.contains(&address) {
                return Err(RebuildError::NotZero {
                    segment: index,
                    address,
                });
            }
        }
    }
    Ok(())
}

impl ReuseHeader {
    /// @brief Finds the headers of the program.
    ///
    /// They are where `AT_PHDR` says, or before the first instruction. In a
    /// dynamic program that instruction is of the dynamic linker, and
    /// `AT_ENTRY` is the entry point of the program.
    ///
    /// @param dump The dump.
    ///
    /// @return The headers, or `None` if there are none whose entry point is
    /// one of the two addresses. The ones of the packed file are not of the
    /// program, and a packer that leaves the vector as it was points to them.
    fn find(dump: &Dump) -> Option<Image> {
        let start = dump.cpu.rip();
        let stack = StartStack::read(dump, dump.cpu.gpr(Gpr::Rsp));
        let entry = stack.as_ref().and_then(|stack| stack.value(AT_ENTRY));
        let declared = stack
            .and_then(|stack| stack.value(AT_PHDR))
            .and_then(|table| Image::read(dump, table & !0xfff));
        declared
            .into_iter()
            .chain(Image::around(dump, start))
            .filter(|image| image.entry() != dump.start)
            .find(|image| image.entry() == start || Some(image.entry()) == entry)
    }
}

impl Rebuilder for ReuseHeader {
    type Output = Vec<u8>;
    type Error = RebuildError;

    /// @brief Rebuilds the program.
    ///
    /// @param dump The program when it starts.
    ///
    /// @return The file.
    ///
    /// @retval `Err(RebuildError)` There is no header, or it does not describe
    /// the memory.
    fn rebuild(&self, dump: &Dump) -> Result<Vec<u8>, RebuildError> {
        let image = Self::find(dump).ok_or(RebuildError::NoHeader)?;
        let contents = segments(dump, &image, self.limit)?;
        write_image(&image, &contents, self.limit)
    }
}

/// @brief Rebuilds the file with a header made for it: a loaded segment for each
/// mapping, with the permissions that it has when the program starts.
///
/// It needs nothing of the original header. The file has everything that was in
/// memory except the stack, so also what is left of the packer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SynthesizeHeader {
    /// @brief Largest size of the file.
    pub limit: u64,
}

/// @brief The part of a mapping that goes to the file.
struct Load {
    /// @brief The addresses.
    range: Range<u64>,
    /// @brief The permissions.
    permissions: Permissions,
    /// @brief The content from the start to the last page that is not zero.
    bytes: Vec<u8>,
}

impl SynthesizeHeader {
    /// @brief Takes the content of a mapping, without the trampoline.
    ///
    /// @param dump The dump.
    ///
    /// @param region The mapping.
    ///
    /// @param\[in,out\] rest Bytes that the file can still have.
    ///
    /// @return The content, or `None` if there was nothing but the page of the
    /// trampoline.
    ///
    /// @retval `Err(WriteError::TooLarge)` It does not fit.
    fn load(
        self,
        dump: &Dump,
        region: &Region,
        rest: &mut u64,
    ) -> Result<Option<Load>, WriteError> {
        let mut range = region.range.start()..region.range.end();
        let trampoline = dump.trampoline.clone().unwrap_or_default();
        let is_zero = |page: u64| {
            let bytes = Dump::read(dump, page, 4096);
            bytes.is_none_or(|mut bytes| {
                erase_trampoline(dump, page, &mut bytes);
                bytes.iter().all(|byte| *byte == 0)
            })
        };
        // A page that only had the trampoline, at an end of the mapping.
        let only_trampoline = |page: u64| {
            page < trampoline.end
                && trampoline.start < page.saturating_add(PAGE_SIZE)
                && is_zero(page)
        };
        while !range.is_empty() && only_trampoline(range.end.saturating_sub(PAGE_SIZE)) {
            range.end = range.end.saturating_sub(PAGE_SIZE);
        }
        while !range.is_empty() && only_trampoline(range.start) {
            range.start = range.start.saturating_add(PAGE_SIZE);
        }
        if range.is_empty() {
            return Ok(None);
        }
        let mut end = range.start;
        for piece in region.pieces.iter().rev() {
            let length = u64::try_from(piece.bytes.len()).unwrap_or(u64::MAX);
            let mut last = piece.address.saturating_add(length).min(range.end);
            while last > piece.address && is_zero(last.saturating_sub(PAGE_SIZE)) {
                last = last.saturating_sub(PAGE_SIZE);
            }
            if last > piece.address {
                end = end.max(last);
                break;
            }
        }
        let size = end.saturating_sub(range.start);
        *rest = rest.checked_sub(size).ok_or(WriteError::TooLarge {
            size,
            limit: self.limit,
        })?;
        let length = usize::try_from(size).unwrap_or(usize::MAX);
        let mut bytes = Dump::read(dump, range.start, length).unwrap_or_default();
        erase_trampoline(dump, range.start, &mut bytes);
        Ok(Some(Load {
            range,
            permissions: region.permissions,
            bytes,
        }))
    }
}

/// @brief The flags of a segment with some permissions.
///
/// @param permissions The permissions.
///
/// @return The flags.
fn segment_flags(permissions: Permissions) -> SegmentFlags {
    [
        (Access::Read, SegmentFlags::READ),
        (Access::Write, SegmentFlags::WRITE),
        (Access::Execute, SegmentFlags::EXECUTE),
    ]
    .into_iter()
    .filter(|(access, _)| permissions.allow(*access))
    .fold(SegmentFlags::default(), |flags, (_, flag)| flags | flag)
}

impl Rebuilder for SynthesizeHeader {
    type Output = Vec<u8>;
    type Error = RebuildError;

    /// @brief Rebuilds the program.
    ///
    /// @param dump The program when it starts.
    ///
    /// @return The file.
    ///
    /// @retval `Err(RebuildError)` It has too many mappings or is too large.
    fn rebuild(&self, dump: &Dump) -> Result<Vec<u8>, RebuildError> {
        let stack = dump.cpu.gpr(Gpr::Rsp);
        let mut rest = self.limit;
        let mut loads = Vec::new();
        let mut stack_flags = SegmentFlags::READ | SegmentFlags::WRITE;
        for region in &dump.regions {
            if region.range.contains(stack) {
                stack_flags = segment_flags(region.permissions);
            } else if let Some(load) = self.load(dump, region, &mut rest)? {
                loads.push(load);
            }
        }
        let count = u16::try_from(loads.len())
            .ok()
            .and_then(|count| count.checked_add(1))
            .filter(|count| *count <= MOST_SEGMENTS)
            .ok_or(RebuildError::TooManyMappings)?;
        let header = Header {
            e_entry: dump.cpu.rip(),
            e_phnum: count,
            ..Header::default()
        };
        // The contents go after the headers, each one at the start of a page.
        let size = u64::from(count).saturating_mul(Segment::ENTRY_SIZE.into());
        let mut offset = header
            .e_phoff
            .saturating_add(size)
            .next_multiple_of(PAGE_SIZE);
        let mut segments = Vec::new();
        let mut parts = Vec::new();
        for load in &loads {
            let size = u64::try_from(load.bytes.len()).unwrap_or(u64::MAX);
            segments.push(Segment {
                p_type: SegmentKind::Load.to_raw(),
                p_flags: segment_flags(load.permissions).bits(),
                p_offset: offset,
                p_vaddr: load.range.start,
                p_paddr: load.range.start,
                p_filesz: size,
                p_memsz: load.range.end.saturating_sub(load.range.start),
                p_align: PAGE_SIZE,
            });
            if size != 0 {
                parts.push(Part {
                    offset,
                    bytes: &load.bytes,
                });
            }
            offset = offset.saturating_add(size);
        }
        segments.push(Segment {
            p_type: SegmentKind::GnuStack.to_raw(),
            p_flags: stack_flags.bits(),
            p_align: 16,
            ..Segment::default()
        });
        Ok(write(&header, &segments, &parts, self.limit)?)
    }
}
