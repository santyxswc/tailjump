/*
 * @file lib.rs
 * @brief Packs a static ELF program in nested layers, and lies about it if asked.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

//! @brief Packs a static ELF program in nested layers, and lies about it if asked.
//!
//! It is an instrument to test an unpacker with something that is not UPX and
//! whose answers are known. `docs/toypack.md` describes the format. The stubs
//! are in `stub/`, in assembler; `samples/build.sh` builds them.
//!
//! A packed program does what the program did and nothing else. It has no
//! protection against anybody: the keys are in the file.

mod format;

use std::fmt;

use format::{Layer, Loader, Record};
use tailjump_elf::{Elf, FileType, Header, Segment, SegmentFlags, SegmentKind, parse};

/// @brief Size of a page.
const PAGE: u64 = 4096;

/// @brief Address of a packed program that has one. It is far from those that
/// linkers use, because the program needs its own.
const BASE: u64 = 0x1000_0000;

/// @brief Bytes before the first layer: the file header and a program header.
const HEADERS: usize = Header::SIZE + Segment::SIZE;

/// @brief Where a layer that has a page of its own starts in it. It is not the
/// first byte, because many programs do start there.
const IN_PAGE: usize = 64;

/// @brief The most layers.
pub const MOST_LAYERS: usize = 3;

/// @brief The stubs, already assembled.
#[derive(Debug, Clone)]
pub struct Stubs {
    /// @brief `stub/layer.asm`.
    pub layer: Vec<u8>,
    /// @brief `stub/loader.asm`.
    pub loader: Vec<u8>,
}

/// @brief What a step of the packer pretends, so that it looks like the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each one is an option that can be combined with all the others"
)]
pub struct Lies {
    /// @brief An ELF header in memory says that the program starts there.
    pub header: bool,
    /// @brief `AT_ENTRY` says so.
    pub auxv: bool,
    /// @brief The stack is the one of a program that starts, and at the other
    /// layers it is not.
    pub stack: bool,
    /// @brief The first instruction is the one of a program in C.
    pub code: bool,
}

impl Lies {
    /// @brief Tells whether there is any.
    ///
    /// @return `true` if there is.
    #[must_use]
    pub const fn any(self) -> bool {
        self.header || self.auxv || self.stack || self.code
    }
}

/// @brief How to pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each one is an option that can be combined with the others"
)]
pub struct Options {
    /// @brief How many layers are encrypted, one inside another: from one to
    /// [`MOST_LAYERS`].
    pub layers: usize,
    /// @brief Each layer starts in a page of its own, and not right after the
    /// stub that decrypts it.
    pub separate: bool,
    /// @brief The first layer generates a function and calls it.
    pub decoy: bool,
    /// @brief What a step pretends. It is the last layer, which needs two, or
    /// the farewell if there is one.
    pub lies: Lies,
    /// @brief More generated code runs when the program is complete, just before
    /// it.
    pub farewell: bool,
    /// @brief The program is started without its file header in memory.
    pub wipe_header: bool,
    /// @brief `AT_ENTRY` is not corrected for the program.
    pub keep_auxv: bool,
    /// @brief `AT_PAGESZ` is erased before the program starts. Few programs
    /// miss it, and the stack is not that of a program that starts any more.
    pub no_page_size: bool,
    /// @brief The program starts with a copy of its stack, at a lower address
    /// than the one that the kernel gave.
    pub move_stack: bool,
    /// @brief The program is written by two layers, a block each.
    pub split: bool,
}

impl Default for Options {
    /// @brief One layer, and nothing that is not needed.
    ///
    /// @return The options.
    fn default() -> Self {
        Self {
            layers: 1,
            separate: false,
            decoy: false,
            lies: Lies::default(),
            farewell: false,
            wipe_header: false,
            keep_auxv: false,
            no_page_size: false,
            move_stack: false,
            split: false,
        }
    }
}

/// @brief Why a program is not packed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PackError {
    /// @brief It is not an ELF program that Linux runs.
    NotElf(String),
    /// @brief It needs a dynamic linker.
    Dynamic,
    /// @brief Its headers are not in its memory, and the C library reads them.
    HeadersNotLoaded,
    /// @brief It would be where the packed one is.
    AddressTaken,
    /// @brief The number of layers is not valid, or there is no layer to lie
    /// about.
    Layers,
    /// @brief A stub is not one of those of this crate.
    Stub,
}

impl fmt::Display for PackError {
    /// @brief Writes a sentence that explains it.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotElf(reason) => write!(f, "not a program that Linux runs: {reason}"),
            Self::Dynamic => {
                f.write_str("it needs a dynamic linker, and only static programs are packed")
            }
            Self::HeadersNotLoaded => f.write_str("its headers are not in its memory"),
            Self::AddressTaken => write!(f, "it uses the addresses after {BASE:#x}"),
            Self::Layers => write!(
                f,
                "there have to be from 1 to {MOST_LAYERS} layers, and at least 2 for a lie without a farewell"
            ),
            Self::Stub => f.write_str("the stubs are not those of toypack"),
        }
    }
}

impl std::error::Error for PackError {}

/// @brief Turns a size into the number of a file.
///
/// @param size The size.
///
/// @return The number.
fn wide(size: usize) -> u64 {
    u64::try_from(size).unwrap_or(u64::MAX)
}

/// @brief Writes the parameters at the end of a stub.
///
/// @param stub The stub.
///
/// @param parameters The parameters.
///
/// @return The stub with them.
///
/// @retval `Err(PackError::Stub)` It has something else there.
fn fill(stub: &[u8], parameters: &[u8]) -> Result<Vec<u8>, PackError> {
    let (code, room) = stub
        .len()
        .checked_sub(parameters.len())
        .and_then(|start| stub.split_at_checked(start))
        .ok_or(PackError::Stub)?;
    if room.iter().any(|byte| *byte != 0) {
        return Err(PackError::Stub);
    }
    Ok([code, parameters].concat())
}

/// @brief Makes the loader, with the program after it.
///
/// @param stub The stub.
///
/// @param elf The program.
///
/// @param file Its file.
///
/// @param options How to pack it.
///
/// @return The bytes.
///
/// @retval `Err(PackError)` It cannot be packed.
fn load(stub: &[u8], elf: &Elf<'_>, file: &[u8], options: &Options) -> Result<Vec<u8>, PackError> {
    let segments: Vec<&Segment> = elf
        .segments()
        .iter()
        .filter(|segment| segment.kind() == SegmentKind::Load)
        .collect();
    let header = elf.header();
    let table = segments
        .iter()
        .find(|segment| {
            let end = header.e_phoff.saturating_add(header.segment_table_size());
            segment.p_offset == 0 && end <= segment.p_filesz
        })
        .ok_or(PackError::HeadersNotLoaded)?;
    let starts = segments.iter().map(|segment| segment.p_vaddr & !(PAGE - 1));
    let ends = segments
        .iter()
        .map(|segment| segment.p_vaddr.saturating_add(segment.p_memsz));
    let start = starts.min().unwrap_or_default();
    let end = ends.max().unwrap_or_default();
    let fixed = header.file_type() == FileType::Executable;
    if fixed && end > BASE {
        return Err(PackError::AddressTaken);
    }
    let flag = |set: bool, flag: u32| if set { flag } else { 0 };
    let late = |set: bool, value: u32| flag(options.farewell && set, value);
    let lies = options.lies;
    let parameters = Loader {
        flags: flag(options.keep_auxv, format::loader::KEEP_AUXV)
            | flag(options.wipe_header, format::loader::WIPE_HEADER)
            | flag(options.split, format::loader::SPLIT)
            | flag(options.no_page_size, format::loader::NO_PAGE_SIZE)
            | flag(options.farewell, format::loader::FAREWELL)
            | flag(options.move_stack, format::loader::MOVE_STACK)
            | late(lies.header, format::loader::LATE_HEADER)
            | late(lies.auxv, format::loader::LATE_AUXV)
            | late(!lies.stack, format::loader::LATE_HIDE)
            | late(lies.code, format::loader::LATE_CODE),
        segments: u32::try_from(segments.len()).unwrap_or(u32::MAX),
        span: start,
        span_size: end - start,
        entry: header.e_entry,
        own_entry: wide(HEADERS),
        headers: table.p_vaddr,
        table: table.p_vaddr.wrapping_add(header.e_phoff),
        base: if fixed { BASE } else { 0 },
        table_count: header.e_phnum.into(),
    };
    let mut records = Vec::new();
    let mut contents = Vec::new();
    for segment in &segments {
        let first = usize::try_from(segment.p_offset).unwrap_or(usize::MAX);
        let size = usize::try_from(segment.p_filesz).unwrap_or(usize::MAX);
        let bytes = first.checked_add(size).and_then(|end| file.get(first..end));
        let mut bytes = bytes
            .ok_or_else(|| PackError::NotElf("a segment is not in the file".to_owned()))?
            .to_vec();
        if options.split {
            format::split(&mut bytes);
        }
        let access = segment.flags();
        let record = Record {
            address: segment.p_vaddr,
            size: segment.p_filesz,
            memory: segment.p_memsz,
            offset: wide(segments.len() * Record::SIZE + contents.len()),
            // PROT_READ, PROT_WRITE and PROT_EXEC.
            protection: flag(access.contains(SegmentFlags::READ), 1)
                | flag(access.contains(SegmentFlags::WRITE), 2)
                | flag(access.contains(SegmentFlags::EXECUTE), 4),
        };
        records.extend(record.to_bytes());
        contents.extend(bytes);
    }
    let mut loader = fill(stub, &parameters.to_bytes())?;
    loader.extend(records);
    loader.extend(contents);
    Ok(loader)
}

/// @brief Decides what a layer does.
///
/// @param index The layer, from zero.
///
/// @param options How to pack.
///
/// @return The flags.
fn flags(index: usize, options: &Options) -> u32 {
    let lies = options.lies;
    let flag = |set: bool, flag: u32| if set { flag } else { 0 };
    // The last layer is the one that pretends, and the one before prepares it.
    let prepares = index + 2 == options.layers && !options.farewell;
    let shown = prepares && lies.stack;
    flag(options.decoy && index == 0, format::layer::CALL_DECOY)
        | flag(prepares && lies.header, format::layer::CLAIM_HEADER)
        | flag(prepares && lies.auxv, format::layer::CLAIM_AUXV)
        | flag(lies.any() && !shown, format::layer::HIDE_STACK)
}

/// @brief Places the layers.
///
/// @param stubs The stubs.
///
/// @param options How to pack.
///
/// @return For each layer, its position in the file and how far the next one is
/// from its end. Last, the position of the loader.
fn places(stubs: &Stubs, options: &Options) -> (Vec<(usize, usize)>, usize) {
    let mut places = Vec::new();
    let mut offset = HEADERS;
    for _ in 0..options.layers {
        let end = offset + stubs.layer.len();
        let next = if options.separate {
            end.next_multiple_of(4096) + IN_PAGE
        } else {
            end
        };
        places.push((offset, next - end));
        offset = next;
    }
    (places, offset)
}

/// @brief Tells where execution arrives at code of the packer that was
/// encrypted.
///
/// @param stubs The stubs.
///
/// @param options How a program was packed.
///
/// @return The positions of the layers after the first one, and of the loader,
/// from the start of the packed file.
#[must_use]
pub fn steps(stubs: &Stubs, options: &Options) -> Vec<u64> {
    let (places, loader) = places(stubs, options);
    let layers = places.iter().skip(1).map(|(offset, _)| wide(*offset));
    layers.chain([wide(loader)]).collect()
}

/// @brief Packs a program.
///
/// @param stubs The stubs.
///
/// @param file The program. It is static, with a fixed address or without one.
///
/// @param options How to pack it.
///
/// @return The file. The same program and options always give the same one.
///
/// @retval `Err(PackError)` It cannot be packed.
pub fn pack(stubs: &Stubs, file: &[u8], options: &Options) -> Result<Vec<u8>, PackError> {
    let least = if options.lies.any() && !options.farewell {
        2
    } else {
        1
    };
    if !(least..=MOST_LAYERS).contains(&options.layers) {
        return Err(PackError::Layers);
    }
    let elf = parse(file).map_err(|error| PackError::NotElf(error.to_string()))?;
    if elf.interpreter().is_some() {
        return Err(PackError::Dynamic);
    }
    let fixed = elf.header().file_type() == FileType::Executable;
    let base = if fixed { BASE } else { 0 };

    let (places, _) = places(stubs, options);
    let mut packed = load(&stubs.loader, &elf, file, options)?;
    for (index, (offset, skip)) in places.into_iter().enumerate().rev() {
        // Any number is as good as another one.
        let key = wide(index + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let parameters = Layer {
            flags: flags(index, options),
            header: u32::try_from(offset).unwrap_or(u32::MAX),
            key,
            size: wide(packed.len()),
            base,
            skip: u32::try_from(skip).unwrap_or(u32::MAX),
        };
        format::cipher(&mut packed, key);
        let mut layer = fill(&stubs.layer, &parameters.to_bytes())?;
        if options.lies.code && !options.farewell && index + 1 == options.layers {
            // xor ebp, ebp
            let start = layer.first_chunk_mut::<2>().ok_or(PackError::Stub)?;
            *start = [0x31, 0xed];
        }
        layer.resize(layer.len() + skip, 0);
        layer.extend(packed);
        packed = layer;
    }

    let size = wide(HEADERS + packed.len());
    let header = Header {
        e_type: if fixed {
            Header::ET_EXEC
        } else {
            Header::ET_DYN
        },
        e_entry: base + wide(HEADERS),
        e_phnum: 1,
        ..Header::default()
    };
    // Everything is decrypted where it is.
    let access = SegmentFlags::READ | SegmentFlags::WRITE | SegmentFlags::EXECUTE;
    let segment = Segment {
        p_type: SegmentKind::Load.to_raw(),
        p_flags: access.bits(),
        p_vaddr: base,
        p_paddr: base,
        p_filesz: size,
        p_memsz: size,
        p_align: PAGE,
        ..Segment::default()
    };
    Ok([&header.to_bytes()[..], &segment.to_bytes(), &packed].concat())
}

#[cfg(test)]
mod tests;
