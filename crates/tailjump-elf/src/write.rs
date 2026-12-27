/*
 * @file write.rs
 * @brief Writes an ELF64 file from its headers and its contents.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Writes an ELF64 file from its headers and its contents.

use alloc::vec::Vec;
use core::error::Error;
use core::fmt;

use crate::header::Header;
use crate::segment::Segment;

/// @brief Bytes for a place in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Part<'a> {
    /// @brief File offset of the first one.
    pub offset: u64,
    /// @brief The bytes.
    pub bytes: &'a [u8],
}

/// @brief Why a file was not written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum WriteError {
    /// @brief `e_phnum` is not the number of program headers.
    SegmentCount {
        /// @brief Value of `e_phnum`.
        declared: u16,
        /// @brief Program headers given.
        given: usize,
    },
    /// @brief `e_phentsize` is not 56, so the table would be read differently.
    SegmentEntrySize {
        /// @brief Value of `e_phentsize`.
        value: u16,
    },
    /// @brief Two things that go to the same place are different.
    Conflict {
        /// @brief File offset of the first byte that is not the same.
        offset: u64,
    },
    /// @brief The file would be larger than the limit.
    TooLarge {
        /// @brief Size that it needs, or `u64::MAX` if it does not fit in 64
        /// bits.
        size: u64,
        /// @brief The limit.
        limit: u64,
    },
}

impl fmt::Display for WriteError {
    /// @brief Writes a sentence that explains the error.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SegmentCount { declared, given } => write!(
                f,
                "e_phnum is {declared} and there are {given} program headers"
            ),
            Self::SegmentEntrySize { value } => {
                write!(f, "e_phentsize is {value} and has to be 56")
            }
            Self::Conflict { offset } => {
                write!(f, "two different contents for the file offset {offset:#x}")
            }
            Self::TooLarge { size, limit } => {
                write!(f, "the file needs {size} bytes and the limit is {limit}")
            }
        }
    }
}

impl Error for WriteError {}

/// @brief The end of a part.
///
/// @param part The part.
///
/// @return The first offset after it, or `None` if it does not fit in 64 bits.
fn end(part: &Part<'_>) -> Option<u64> {
    part.offset
        .checked_add(u64::try_from(part.bytes.len()).ok()?)
}

/// @brief Writes a file.
///
/// The headers are written as they are, right or wrong: only what would make
/// [`parse`](crate::parse) read other headers than the ones given is an error.
/// Each part goes to its offset, and what nobody gives is zero. Parts can
/// overlap each other and the headers, as segments do in real files, if they
/// agree. The same input gives always the same file.
///
/// ```
/// use tailjump_elf::{Header, Part, Segment, parse, write};
///
/// let header = Header { e_entry: 0x40_1000, e_phnum: 1, ..Header::default() };
/// let code = Segment {
///     p_type: 1, p_flags: 5, p_offset: 0x1000, p_vaddr: 0x40_1000,
///     p_filesz: 1, p_memsz: 1, p_align: 4096, ..Segment::default()
/// };
/// let file = write(&header, &[code], &[Part { offset: 0x1000, bytes: &[0xc3] }], 1 << 20)?;
///
/// assert_eq!(file.len(), 0x1001);
/// let elf = parse(&file).expect("it was just written");
/// assert_eq!((elf.header(), elf.segments()), (&header, &[code][..]));
/// # Ok::<(), tailjump_elf::WriteError>(())
/// ```
///
/// @param header The file header.
///
/// @param segments The program headers. They go to `e_phoff`.
///
/// @param parts The contents.
///
/// @param limit Largest size of the file. Nothing is reserved before checking
/// it.
///
/// @return The file. It ends with the last part or with the headers.
///
/// @retval `Err(WriteError::SegmentCount)` `e_phnum` is another number.
///
/// @retval `Err(WriteError::SegmentEntrySize)` `e_phentsize` is not 56.
///
/// @retval `Err(WriteError::TooLarge)` The file does not fit in the limit.
///
/// @retval `Err(WriteError::Conflict)` Two things that overlap are different.
pub fn write(
    header: &Header,
    segments: &[Segment],
    parts: &[Part<'_>],
    limit: u64,
) -> Result<Vec<u8>, WriteError> {
    if usize::from(header.e_phnum) != segments.len() {
        return Err(WriteError::SegmentCount {
            declared: header.e_phnum,
            given: segments.len(),
        });
    }
    if header.e_phentsize != Segment::ENTRY_SIZE {
        return Err(WriteError::SegmentEntrySize {
            value: header.e_phentsize,
        });
    }
    let start = header.to_bytes();
    let table: Vec<u8> = segments.iter().flat_map(Segment::to_bytes).collect();
    let headers = [
        Part {
            offset: 0,
            bytes: &start,
        },
        Part {
            offset: header.e_phoff,
            bytes: &table,
        },
    ];
    let all = || headers.iter().chain(parts);
    let size = all()
        .map(|part| end(part).unwrap_or(u64::MAX))
        .max()
        .unwrap_or_default();
    let too_large = WriteError::TooLarge { size, limit };
    if size > limit || size == u64::MAX {
        return Err(too_large);
    }
    let mut file = alloc::vec![0; usize::try_from(size).map_err(|_| too_large)?];
    for part in all() {
        copy(&mut file, part).ok_or(too_large)?;
    }
    // Writing everything and looking again finds every conflict: the last of
    // two contents is there, so the other one is not.
    let conflict = all().filter_map(|part| difference(&file, part)).min();
    conflict.map_or(Ok(file), |offset| Err(WriteError::Conflict { offset }))
}

/// @brief Copies a part to its place.
///
/// @param\[in,out\] file The file.
///
/// @param part The part.
///
/// @return `None` if it does not fit. The caller has already checked that it
/// does.
fn copy(file: &mut [u8], part: &Part<'_>) -> Option<()> {
    let start = usize::try_from(part.offset).ok()?;
    let place = file.get_mut(start..)?.get_mut(..part.bytes.len())?;
    place.copy_from_slice(part.bytes);
    Some(())
}

/// @brief Compares a part with what is in its place.
///
/// @param file The file.
///
/// @param part The part.
///
/// @return The offset of the first byte that is different, if there is one.
fn difference(file: &[u8], part: &Part<'_>) -> Option<u64> {
    let start = usize::try_from(part.offset).ok()?;
    let place = file.get(start..)?;
    (part.offset..)
        .zip(place.iter().zip(part.bytes))
        .find(|(_, (found, wanted))| found != wanted)
        .map(|(offset, _)| offset)
}
