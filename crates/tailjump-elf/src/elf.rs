/*
 * @file elf.rs
 * @brief Parses a file with the checks that execve makes before the point of no return.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Parses a file with the checks that `execve` makes before the point of
//! no return.

use alloc::vec::Vec;

use crate::anomaly::{self, Anomaly};
use crate::bytes::{length, range, zero_padded};
use crate::header::{FileType, Header};
use crate::load::{self, LoadFailure, LoadLimits};
use crate::refusal::Refusal;
use crate::segment::{Segment, SegmentKind};

/// @brief Largest program header table that the kernel reads, in bytes.
///
/// `load_elf_phdrs` (v6.18) compares against 65536, which leaves room for 1170
/// entries of 56 bytes.
const MAX_TABLE_SIZE: u64 = 65536;

/// @brief `PATH_MAX`, the longest interpreter path with its NUL.
const MAX_INTERPRETER_SIZE: u64 = 4096;

/// @brief An ELF file that the kernel does not refuse.
///
/// It borrows the file for the interpreter path only. What the segments contain
/// stays in the file.
///
/// @see [`parse`]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Elf<'a> {
    /// @brief The file header.
    header: Header,
    /// @brief The program headers, in the order of the table.
    segments: Vec<Segment>,
    /// @brief Contents of the first `PT_INTERP`, with the final NUL.
    interpreter: Option<&'a [u8]>,
    /// @brief What is malformed and does not stop the kernel.
    anomalies: Vec<Anomaly>,
    /// @brief Size of the file in bytes.
    file_size: u64,
}

/// @brief Parses an ELF64 file for x86-64 as the Linux kernel does.
///
/// The checks are those of `load_elf_binary` and `load_elf_phdrs` in
/// `fs/binfmt_elf.c` (v6.18), in the same order, up to `begin_new_exec`.
/// Everything the kernel ignores ends up in [`Elf::anomalies`] and does not
/// stop the parser.
///
/// @param file Contents of the whole file.
///
/// @return The parsed headers.
///
/// @retval `Err(Refusal::BadMagic)` The first four bytes are not the ELF magic.
///
/// @retval `Err(Refusal::UnsupportedType)` `e_type` is not `ET_EXEC` or `ET_DYN`.
///
/// @retval `Err(Refusal::UnsupportedMachine)` `e_machine` is not x86-64.
///
/// @retval `Err(Refusal::SegmentEntrySize)` `e_phentsize` is not 56.
///
/// @retval `Err(Refusal::SegmentCount)` `e_phnum` is not in 1..=1170.
///
/// @retval `Err(Refusal::SegmentTableOutsideFile)` The program header table is
/// not completely inside the file.
///
/// @retval `Err(Refusal::InterpreterSize)` The path in the first `PT_INTERP`
/// does not have between 2 and 4096 bytes.
///
/// @retval `Err(Refusal::InterpreterOffset)` That path ends beyond the largest
/// file offset.
///
/// @retval `Err(Refusal::InterpreterOutsideFile)` That path extends past the end
/// of the file.
///
/// @retval `Err(Refusal::InterpreterNotTerminated)` That path does not end with
/// NUL.
///
/// @post On success there are `e_phnum` segments, between 1 and 1170.
///
/// @note The file that `PT_INTERP` names is not looked at. The kernel can still
/// refuse the program because of it.
///
/// ```
/// use tailjump_elf::{Errno, Refusal, parse};
///
/// let refusal = parse(b"#!/bin/sh\n").unwrap_err();
/// assert_eq!(refusal, Refusal::BadMagic { found: *b"#!/b" });
/// assert_eq!(refusal.errno(), Errno::Enoexec);
/// ```
pub fn parse(file: &[u8]) -> Result<Elf<'_>, Refusal> {
    // prepare_binprm() clears its 256-byte buffer before reading into it, so
    // the missing part of a short header reads as zero.
    let header = Header::from_bytes(&zero_padded(file.iter().copied()));

    let found = header.magic();
    if found != Header::MAGIC {
        return Err(Refusal::BadMagic { found });
    }
    if let FileType::Other(value) = header.file_type() {
        return Err(Refusal::UnsupportedType { value });
    }
    if header.e_machine != Header::EM_X86_64 {
        return Err(Refusal::UnsupportedMachine {
            value: header.e_machine,
        });
    }

    let segments = read_segments(file, &header)?;
    let interpreter = read_interpreter(file, &segments)?;
    let file_size = length(file);
    let anomalies = anomaly::find(&header, &segments, interpreter, file_size);
    Ok(Elf {
        header,
        segments,
        interpreter,
        anomalies,
        file_size,
    })
}

/// @brief Reads the program header table, as `load_elf_phdrs` does.
///
/// @param file Contents of the whole file.
///
/// @param header The file header.
///
/// @return The program headers in the order of the table.
///
/// @retval `Err(Refusal::SegmentEntrySize)` `e_phentsize` is not 56.
///
/// @retval `Err(Refusal::SegmentCount)` `e_phnum` is not in 1..=1170.
///
/// @retval `Err(Refusal::SegmentTableOutsideFile)` The table is not in the file.
fn read_segments(file: &[u8], header: &Header) -> Result<Vec<Segment>, Refusal> {
    if header.e_phentsize != Segment::ENTRY_SIZE {
        return Err(Refusal::SegmentEntrySize {
            value: header.e_phentsize,
        });
    }
    let size = header.segment_table_size();
    if size == 0 || size > MAX_TABLE_SIZE {
        return Err(Refusal::SegmentCount {
            value: header.e_phnum,
        });
    }
    // An offset of 2^63 or more is negative for the kernel, which fails with
    // EINVAL inside elf_read() and reports ENOEXEC. No slice is that long, so
    // the range check covers it with the same result.
    let table = range(file, header.e_phoff, size).ok_or(Refusal::SegmentTableOutsideFile {
        offset: header.e_phoff,
        size,
        file_size: length(file),
    })?;
    // The table is in memory already and has at most 64 KiB, so the vector is
    // bounded whatever the file declares.
    let (entries, _) = table.as_chunks::<{ Segment::SIZE }>();
    Ok(entries.iter().map(Segment::from_bytes).collect())
}

/// @brief Reads the path in the first `PT_INTERP`, as `load_elf_binary` does.
///
/// @param file Contents of the whole file.
///
/// @param segments The program headers.
///
/// @return The path with its final NUL, or `None` without a `PT_INTERP`.
///
/// @retval `Err(Refusal::InterpreterSize)` The size is not in 2..=4096.
///
/// @retval `Err(Refusal::InterpreterOffset)` The end does not fit a file offset.
///
/// @retval `Err(Refusal::InterpreterOutsideFile)` The path is not in the file.
///
/// @retval `Err(Refusal::InterpreterNotTerminated)` The last byte is not NUL.
fn read_interpreter<'a>(file: &'a [u8], segments: &[Segment]) -> Result<Option<&'a [u8]>, Refusal> {
    // The loop of the kernel ends at the first PT_INTERP. Later ones are never
    // examined, however broken they are.
    let Some((segment, entry)) = segments
        .iter()
        .enumerate()
        .find(|(_, entry)| entry.kind() == SegmentKind::Interp)
    else {
        return Ok(None);
    };
    let (offset, size) = (entry.p_offset, entry.p_filesz);
    if !(2..=MAX_INTERPRETER_SIZE).contains(&size) {
        return Err(Refusal::InterpreterSize { segment, size });
    }
    // rw_verify_area() (fs/read_write.c, v6.18) returns EINVAL if the start or
    // the end of the read is negative as a signed 64-bit offset.
    if offset
        .checked_add(size)
        .is_none_or(|end| i64::try_from(end).is_err())
    {
        return Err(Refusal::InterpreterOffset {
            segment,
            offset,
            size,
        });
    }
    let path = range(file, offset, size).ok_or(Refusal::InterpreterOutsideFile {
        segment,
        offset,
        size,
        file_size: length(file),
    })?;
    match path.last() {
        Some(0) => Ok(Some(path)),
        // The path has at least two bytes, so there is always a last one.
        last => Err(Refusal::InterpreterNotTerminated {
            segment,
            last: last.copied().unwrap_or_default(),
        }),
    }
}

impl<'a> Elf<'a> {
    /// @brief The file header.
    ///
    /// @return The header, with the missing bytes of a short file as zero.
    #[must_use]
    pub const fn header(&self) -> &Header {
        &self.header
    }

    /// @brief The program headers.
    ///
    /// @return All entries of the table, in order and including unused ones.
    #[must_use]
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// @brief The interpreter path that the kernel opens.
    ///
    /// The kernel handles it as a C string, so it ends before the first NUL
    /// even if the segment goes on.
    ///
    /// @return The path without its NUL, or `None` without a `PT_INTERP`.
    ///
    /// @note The bytes come from the file and are hostile. They can be empty, a
    /// relative path, invalid UTF-8 or terminal control sequences.
    #[must_use]
    pub fn interpreter(&self) -> Option<&'a [u8]> {
        self.interpreter
            .and_then(|path| path.split(|byte| *byte == 0).next())
    }

    /// @brief Fields that are malformed and that the kernel ignores.
    ///
    /// @return The anomalies: first those of the file header, then those of the
    /// program headers.
    #[must_use]
    pub fn anomalies(&self) -> &[Anomaly] {
        &self.anomalies
    }

    /// @brief Checks whether the kernel would kill the process while loading.
    ///
    /// It follows the mapping loop of `load_elf_binary` (v6.18) as far as the
    /// headers and the size of the file decide the result.
    ///
    /// @param limits Address space of the machine that would run the file.
    ///
    /// @return Nothing if no failure can be predicted.
    ///
    /// @retval `Err(LoadFailure::EmptyImage)` The segments of an `ET_DYN` file
    /// span zero bytes.
    ///
    /// @retval `Err(LoadFailure::ImageTooLarge)` The segments of an `ET_DYN` file
    /// span more than the address space.
    ///
    /// @retval `Err(LoadFailure::Misaligned)` The offset and the address of a
    /// segment differ within the page.
    ///
    /// @retval `Err(LoadFailure::OffsetTooLarge)` A segment ends beyond the
    /// largest file offset.
    ///
    /// @retval `Err(LoadFailure::BelowMinimumAddress)` A segment starts on a page
    /// that programs may not map.
    ///
    /// @retval `Err(LoadFailure::AddressAboveTaskSize)` A segment starts beyond
    /// the address space.
    ///
    /// @retval `Err(LoadFailure::EndAboveTaskSize)` A segment ends beyond the
    /// address space.
    ///
    /// @retval `Err(LoadFailure::ZeroFillOutsideFile)` The kernel has to clear
    /// the rest of a page that the file does not have.
    ///
    /// @retval `Err(LoadFailure::FileSizeAboveMemorySize)` `p_filesz` is larger
    /// than `p_memsz`.
    ///
    /// @retval `Err(LoadFailure::EntryAboveTaskSize)` There is no interpreter and
    /// the entry point is beyond the address space.
    ///
    /// @note `Ok` does not promise that the program runs. The interpreter, the
    /// memory limits of the host and collisions with the stack are not visible
    /// here, and the entry point may be anywhere.
    ///
    /// @see [`LoadFailure`]
    ///
    /// ```
    /// use tailjump_elf::{Header, LoadFailure, LoadLimits, Segment, parse};
    ///
    /// // Offset 0 cannot be mapped at an address that ends in 001.
    /// let header = Header { e_phnum: 1, ..Header::default() };
    /// let load = Segment {
    ///     p_type: 1,
    ///     p_vaddr: 0x40_0001,
    ///     p_filesz: 120,
    ///     p_memsz: 120,
    ///     ..Segment::default()
    /// };
    /// let file = [&header.to_bytes()[..], &load.to_bytes()].concat();
    ///
    /// let elf = parse(&file)?;
    /// assert_eq!(
    ///     elf.load_check(&LoadLimits::default()),
    ///     Err(LoadFailure::Misaligned { segment: 0, offset: 0, address: 0x40_0001 })
    /// );
    /// # Ok::<(), tailjump_elf::Refusal>(())
    /// ```
    pub fn load_check(&self, limits: &LoadLimits) -> Result<(), LoadFailure> {
        load::check(
            &self.header,
            &self.segments,
            self.interpreter.is_some(),
            self.file_size,
            limits,
        )
    }
}
