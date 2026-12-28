/*
 * @file disassembly.rs
 * @brief Disassembles the executable memory of a file, one line at a time.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Disassembles the executable memory of a file, one line at a time.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};
use tailjump_core::inst::{DecodeError, Decoder, Inst};
use tailjump_core::mem::{
    Access, AddressSpace, Limits, Mapping, PAGE_SIZE, PageId, PageRange, Permissions,
};
use tailjump_decode_iced::IcedDecoder;
use tailjump_elf::{SegmentKind, parse};
use tailjump_linux::binfmt::{self, Layout, LoadError};
use tailjump_linux::raw::map_code;

use crate::finding::Hex;
use crate::rejected::Rejected;

/// @brief Pages and mappings beyond those of the file contents. A file has at
/// most 1170 segments. Each one clears at most a page and splits a mapping.
pub(crate) const SEGMENT_ROOM: usize = 4096;

/// @brief Largest number of pages full of zeros that a sweep reads: 16 GiB.
///
/// Many segments can map the same zeros of the file. Skipping them writes
/// nothing, so the limit of instructions does not bound that work.
const MAX_ZERO_PAGES: u64 = 1 << 22;

/// @brief Fewest zeros at the end of a page that are skipped. The ones that a
/// few instructions can have in their operands are fewer.
const MIN_ZERO_TAIL: u64 = 16;

/// @brief A file in memory, as the Linux kernel maps it, without its
/// interpreter and its stack.
///
/// ```
/// use tailjump::{Line, Program, SweepOptions};
/// use tailjump_elf::{Header, Segment};
///
/// // A program of one segment: headers and `ret`.
/// let header = Header { e_entry: 0x40_0078, e_phnum: 1, ..Header::default() };
/// let code = Segment {
///     p_type: 1, p_flags: 5, p_vaddr: 0x40_0000, p_filesz: 121, p_memsz: 121,
///     ..Segment::default()
/// };
/// let file = [&header.to_bytes()[..], &code.to_bytes(), &[0xc3]].concat();
///
/// let program = Program::load(&file)?;
/// let options = SweepOptions { start: Some(program.entry()), ..SweepOptions::default() };
/// let first = program.sweep(&options).find_map(|line| match line {
///     Line::Instruction { text, .. } => Some(text),
///     _ => None,
/// });
/// assert_eq!(first.as_deref(), Some("ret"));
/// # Ok::<(), tailjump::NoListing>(())
/// ```
#[derive(Debug)]
pub struct Program {
    /// @brief The memory.
    space: AddressSpace,
    /// @brief Address of the entry point, with the bias.
    entry: u64,
    /// @brief What was added to every address of the file.
    load_bias: u64,
    /// @brief Where the zeros that the kernel writes after the contents of a
    /// segment start, in order. The rest of that page is zeros.
    cleared: Vec<u64>,
}

/// @brief The facts about a [`Program`] that open a listing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "record", rename = "image")]
#[non_exhaustive]
pub struct ImageSummary {
    /// @brief Name and version of the listing: `tailjump.disasm/1`.
    pub schema: &'static str,
    /// @brief Address of the entry point in memory.
    pub entry: Hex,
    /// @brief What was added to every address of the file. It wraps.
    pub load_bias: Hex,
}

/// @brief Why there is nothing to disassemble in a file.
///
/// It serializes to a report with the schema `tailjump.error/1`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum NoListing {
    /// @brief The kernel would refuse to execute the file.
    Refused(Rejected),
    /// @brief The file was not mapped. [`LoadError::is_kill`] tells whether the
    /// kernel would kill the process.
    Failed(LoadError),
    /// @brief The listing had to start at the entry point, and that address
    /// cannot be executed.
    EntryNotExecutable {
        /// @brief The entry point in memory.
        entry: Hex,
    },
    /// @brief The place of the bare code is not valid.
    RawCode {
        /// @brief Why.
        reason: String,
    },
}

impl fmt::Display for NoListing {
    /// @brief Writes a sentence that explains the error.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(rejected) => rejected.fmt(f),
            Self::Failed(error) => error.fmt(f),
            Self::EntryNotExecutable { entry } => {
                write!(f, "the entry point {entry} is not in executable memory")
            }
            Self::RawCode { reason } => f.write_str(reason),
        }
    }
}

impl Error for NoListing {}

impl From<LoadError> for NoListing {
    /// @brief Wraps an error of the loader.
    ///
    /// @param error The error.
    ///
    /// @return The reason.
    fn from(error: LoadError) -> Self {
        Self::Failed(error)
    }
}

impl Serialize for NoListing {
    /// @brief Serializes the error report. Only a refusal has an `errno`.
    ///
    /// @param serializer Destination.
    ///
    /// @return What the serializer returns.
    ///
    /// @retval `Err(S::Error)` The serializer failed.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let kind = match self {
            Self::Refused(rejected) => return rejected.serialize(serializer),
            Self::Failed(error) if error.is_kill() => "killed_while_loading",
            Self::Failed(_) => "limit",
            Self::EntryNotExecutable { .. } => "entry_not_executable",
            Self::RawCode { .. } => "raw_code",
        };
        let mut report = serializer.serialize_struct("NoListing", 3)?;
        report.serialize_field("schema", "tailjump.error/1")?;
        report.serialize_field("kind", kind)?;
        report.serialize_field("message", &self.to_string())?;
        report.end()
    }
}

impl Program {
    /// @brief Maps a file as the kernel does, without address randomization.
    ///
    /// @param file Contents of the whole file.
    ///
    /// @return The program.
    ///
    /// @retval `Err(NoListing::Refused)` The kernel would refuse the file.
    ///
    /// @retval `Err(NoListing::Failed)` It would kill the process while mapping
    /// the file.
    ///
    /// @note The memory it takes is about that of the file, whatever the headers
    /// declare.
    pub fn load(file: &[u8]) -> Result<Self, NoListing> {
        let elf = parse(file).map_err(|refusal| NoListing::Refused(refusal.into()))?;
        let layout = Layout::default();
        // Enough for every file, so that a limit never decides the result.
        let limits = Limits {
            pages: file.len().div_ceil(4096).saturating_add(SEGMENT_ROOM),
            mapping_size: u64::MAX,
            mappings: SEGMENT_ROOM,
            object_size: u64::try_from(file.len()).unwrap_or(u64::MAX),
            objects: 1,
        };
        // The default layout has usable addresses.
        let bounds = layout.bounds().ok_or(LoadError::NoFreeRange { size: 0 })?;
        let mut space = AddressSpace::new(bounds, limits);
        let image = binfmt::load(file, &elf, &mut space, &layout)?;
        let mut cleared: Vec<u64> = elf
            .segments()
            .iter()
            .filter(|segment| segment.kind() == SegmentKind::Load)
            .filter(|segment| segment.p_filesz < segment.p_memsz)
            .map(|segment| segment.p_vaddr.wrapping_add(segment.p_filesz))
            .map(|end| end.wrapping_add(image.load_bias))
            // A page that nobody wrote has the bytes of the file.
            .filter(|end| {
                space
                    .page_at(*end)
                    .is_ok_and(|version| matches!(version.page, PageId::Private { .. }))
            })
            .collect();
        cleared.sort_unstable();
        Ok(Self {
            space,
            cleared,
            entry: image.entry,
            load_bias: image.load_bias,
        })
    }

    /// @brief Maps bare code, such as shellcode, that starts at its first byte.
    ///
    /// @param code The code.
    ///
    /// @param base Its address, a multiple of 4096.
    ///
    /// @return The program. Its load bias is zero.
    ///
    /// @retval `Err(NoListing::RawCode)` There is no code, or it cannot be there.
    pub fn load_raw(code: &[u8], base: u64) -> Result<Self, NoListing> {
        let limits = Limits {
            pages: SEGMENT_ROOM,
            mapping_size: u64::MAX,
            mappings: SEGMENT_ROOM,
            object_size: u64::MAX,
            objects: 1,
        };
        let layout = Layout::default();
        let bounds = layout.bounds().ok_or(LoadError::NoFreeRange { size: 0 })?;
        let mut space = AddressSpace::new(bounds, limits);
        let image = map_code(&mut space, code, base, 0).map_err(|error| NoListing::RawCode {
            reason: error.to_string(),
        })?;
        Ok(Self {
            space,
            cleared: Vec::new(),
            entry: image.entry,
            load_bias: 0,
        })
    }

    /// @brief Gives the address of the entry point in memory.
    ///
    /// @return The address. It can be outside the executable memory.
    #[must_use]
    pub const fn entry(&self) -> u64 {
        self.entry
    }

    /// @brief Gives the address of the entry point if it can be executed.
    ///
    /// @return The address.
    ///
    /// @retval `Err(NoListing::EntryNotExecutable)` The program would crash there.
    pub fn executable_entry(&self) -> Result<u64, NoListing> {
        let entry = Hex(self.entry);
        self.space
            .check(self.entry, 1, Access::Execute)
            .map(|()| self.entry)
            .map_err(|_| NoListing::EntryNotExecutable { entry })
    }

    /// @brief Describes the image.
    ///
    /// @return What a listing starts with.
    #[must_use]
    pub const fn summary(&self) -> ImageSummary {
        ImageSummary {
            schema: "tailjump.disasm/1",
            entry: Hex(self.entry),
            load_bias: Hex(self.load_bias),
        }
    }

    /// @brief Disassembles the executable memory in the order of the addresses.
    ///
    /// Each mapping is swept from its first byte in the range to its last one:
    /// an instruction starts where the previous one ends. Data between functions
    /// is therefore decoded as if it were code.
    ///
    /// @param options What to disassemble.
    ///
    /// @return An iterator that decodes as it advances.
    #[must_use]
    pub fn sweep(&self, options: &SweepOptions) -> Sweep<'_> {
        let from = options.start.unwrap_or(0);
        let to = options.stop.unwrap_or(u64::MAX);
        let regions: Vec<_> = self
            .space
            .mappings()
            .filter(|mapping| mapping.permissions.allow(Access::Execute))
            .map(|mapping| self.region(mapping, from, to))
            .filter(|region| region.address < region.end)
            .collect();
        Sweep {
            space: &self.space,
            regions: regions.into_iter(),
            current: None,
            limit: options.max_instructions,
            zero_pages: 0,
            summary: Summary::default(),
        }
    }

    /// @brief Describes the part of a mapping that is in a range.
    ///
    /// @param mapping The mapping.
    ///
    /// @param from First address of the range.
    ///
    /// @param to First address after it.
    ///
    /// @return The part. It is empty if its end is not above its address.
    fn region(&self, mapping: &Mapping, from: u64, to: u64) -> Region {
        let address = mapping.range.start().max(from);
        let end = mapping.range.end().min(to);
        let file = mapping.backing.object().map(|(object, offset)| {
            let distance = address.saturating_sub(mapping.range.start());
            let offset = offset.saturating_add(distance);
            let left = self.space.object_size(object).unwrap_or(0);
            // A start inside a cleared page tail has no bytes of the file.
            let page = address & !0xfff;
            let zeros = self.cleared.iter().find(|start| **start >= page);
            let size = left
                .saturating_sub(offset)
                .min(end.saturating_sub(address))
                .min(zeros.map_or(u64::MAX, |start| start.saturating_sub(address)));
            (offset, size)
        });
        Region {
            address,
            end,
            permissions: mapping.permissions,
            file,
        }
    }
}

/// @brief What [`Program::sweep`] covers. The default is everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SweepOptions {
    /// @brief First address in memory, or `None` for the lowest one.
    pub start: Option<u64>,
    /// @brief First address after the range, or `None` for the end of memory. An
    /// instruction that goes past it is truncated.
    pub stop: Option<u64>,
    /// @brief Largest number of instructions. A byte that cannot be decoded
    /// counts as one.
    pub max_instructions: u64,
}

impl Default for SweepOptions {
    /// @brief All the executable memory, without a limit of instructions.
    ///
    /// @return The options.
    fn default() -> Self {
        Self {
            start: None,
            stop: None,
            max_instructions: u64::MAX,
        }
    }
}

/// @brief The bytes of an instruction, displayed as `0f a2` and serialized as
/// `0fa2`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Encoding(Vec<u8>);

impl Encoding {
    /// @brief Wraps the bytes of an instruction.
    ///
    /// @param bytes The bytes.
    ///
    /// @return The encoding.
    pub(crate) const fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    /// @brief Gives the bytes.
    ///
    /// @return From 1 to 15 bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// @brief Writes the bytes in hexadecimal.
    ///
    /// @param separator What goes between two bytes.
    ///
    /// @return The text.
    fn joined(&self, separator: &str) -> String {
        let bytes: Vec<_> = self.0.iter().map(|byte| format!("{byte:02x}")).collect();
        bytes.join(separator)
    }
}

impl fmt::Display for Encoding {
    /// @brief Writes the bytes separated by spaces, padded as asked.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(&self.joined(" "))
    }
}

impl Serialize for Encoding {
    /// @brief Serializes the bytes as a string.
    ///
    /// @param serializer Destination.
    ///
    /// @return What the serializer returns.
    ///
    /// @retval `Err(S::Error)` The serializer failed.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.joined(""))
    }
}

/// @brief One line of a listing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "record", rename_all = "snake_case")]
#[non_exhaustive]
pub enum Line {
    /// @brief A part of an executable mapping starts. Its lines follow.
    Mapping {
        /// @brief First address that is swept.
        start: Hex,
        /// @brief First address after the sweep.
        end: Hex,
        /// @brief Permissions, such as `r-x`.
        permissions: String,
        /// @brief Offset in the file of the byte at `start`, or `None` if the
        /// mapping is not of the file.
        file_offset: Option<Hex>,
        /// @brief How many bytes from `start` on are those of the file. The rest
        /// are zeros, or are past its end.
        file_size: u64,
    },
    /// @brief A valid instruction.
    Instruction {
        /// @brief Address of its first byte.
        address: Hex,
        /// @brief Its bytes.
        bytes: Encoding,
        /// @brief The instruction in Intel syntax.
        text: String,
        /// @brief Whether the emulator executes it.
        supported: bool,
    },
    /// @brief A byte where no complete instruction starts. The sweep goes on at
    /// the next one.
    Data {
        /// @brief Its address.
        address: Hex,
        /// @brief The byte.
        bytes: Encoding,
    },
    /// @brief Bytes that were not disassembled.
    Skipped {
        /// @brief Address of the first one.
        address: Hex,
        /// @brief How many.
        size: u64,
        /// @brief Why.
        reason: SkipReason,
    },
}

/// @brief Why some bytes were not disassembled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SkipReason {
    /// @brief They are zeros up to the end of a page, or of the range: at least
    /// 16, or whole pages.
    Zeros,
    /// @brief The file ends before them. A program that reaches them gets
    /// `SIGBUS`.
    BeyondFile,
}

/// @brief Which limit ended a sweep.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Stop {
    /// @brief [`SweepOptions::max_instructions`].
    MaxInstructions,
    /// @brief The number of pages of zeros that a sweep reads, 4194304.
    ZeroPages,
}

/// @brief The totals of a sweep.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(tag = "record", rename = "summary")]
#[non_exhaustive]
pub struct Summary {
    /// @brief Valid instructions.
    pub instructions: u64,
    /// @brief Those that the emulator does not execute.
    pub unsupported: u64,
    /// @brief Bytes where no complete instruction starts.
    pub undecodable: u64,
    /// @brief Bytes that were not disassembled.
    pub skipped: u64,
    /// @brief The limit that ended the sweep, or `None` if it is complete.
    pub stopped_by: Option<Stop>,
    /// @brief How many unsupported instructions there are of each name.
    pub unsupported_mnemonics: BTreeMap<String, u64>,
}

/// @brief What is left of the mapping being swept.
#[derive(Debug, Clone)]
struct Region {
    /// @brief The next byte.
    address: u64,
    /// @brief First address after the sweep.
    end: u64,
    /// @brief Permissions of the mapping.
    permissions: Permissions,
    /// @brief Offset in the file and number of bytes that come from it.
    file: Option<(u64, u64)>,
}

/// @brief The mapping being swept.
#[derive(Debug)]
struct Current {
    /// @brief The next byte.
    address: u64,
    /// @brief First address after the sweep.
    end: u64,
    /// @brief First address without a byte of the file behind it, or `end`.
    present: u64,
    /// @brief The addresses below this one are in a page with contents.
    checked: u64,
    /// @brief From here to the end of that page, or of the sweep, there are only
    /// zeros.
    tail: u64,
}

/// @brief The lines of a listing. [`Program::sweep`] makes it.
///
/// It keeps no line, so the memory it takes does not depend on the length of
/// the listing.
#[derive(Debug)]
pub struct Sweep<'a> {
    /// @brief The memory.
    space: &'a AddressSpace,
    /// @brief The mappings that have not started.
    regions: std::vec::IntoIter<Region>,
    /// @brief The mapping being swept.
    current: Option<Current>,
    /// @brief Largest number of instructions and undecodable bytes.
    limit: u64,
    /// @brief Pages full of zeros that were read.
    zero_pages: u64,
    /// @brief The totals so far.
    summary: Summary,
}

impl Sweep<'_> {
    /// @brief Gives the totals of the lines that the iterator has returned.
    ///
    /// @return The totals. They are those of the listing once the iterator has
    /// returned `None`.
    #[must_use]
    pub const fn summary(&self) -> &Summary {
        &self.summary
    }

    /// @brief Finds the end of the zeros at an address.
    ///
    /// @param address Where to start.
    ///
    /// @param end First address that does not count.
    ///
    /// @return First address of a page with contents, or `end`. It is not above
    /// `address` if that one is in a page with contents.
    fn end_of_zeros(&mut self, address: u64, end: u64) -> u64 {
        let mut page = address & !0xfff;
        while page < end && self.zero_pages < MAX_ZERO_PAGES {
            let stored = PageRange::covering(page, end.saturating_sub(page))
                .ok()
                .and_then(|rest| self.space.first_stored(rest));
            let Some(stored) = stored else {
                return end;
            };
            page = stored;
            let mut content = [0; 4096];
            let read = self.space.peek(page, &mut content);
            if read.is_err() || content != [0; 4096] {
                break;
            }
            self.zero_pages = self.zero_pages.saturating_add(1);
            page = page.saturating_add(PAGE_SIZE);
        }
        page.min(end)
    }

    /// @brief Finds the zeros at the end of a page.
    ///
    /// @param page Address of the page.
    ///
    /// @param end First address that does not count. It is not above the end of
    /// the page.
    ///
    /// @return First address after the last byte that is not zero.
    fn start_of_tail(&self, page: u64, end: u64) -> u64 {
        let mut content = [0; 4096];
        // The range was checked when the mapping started, so this cannot fail.
        let _ = self.space.peek(page, &mut content);
        (page..end)
            .zip(content)
            .filter(|(_, byte)| *byte != 0)
            .last()
            .map_or(page, |(address, _)| address.saturating_add(1))
    }

    /// @brief Skips what has no contents at the current address.
    ///
    /// @param current The mapping being swept.
    ///
    /// @return `None` if there is something to decode.
    fn skip(&mut self, current: &mut Current) -> Option<Line> {
        let address = current.address;
        let mut next = address;
        let mut reason = SkipReason::Zeros;
        if address >= current.present {
            next = current.end;
            reason = SkipReason::BeyondFile;
        } else if address >= current.checked {
            next = self.end_of_zeros(address, current.present);
            if next <= address {
                if self.zero_pages >= MAX_ZERO_PAGES {
                    // The page was not read, and the sweep ends here.
                    return None;
                }
                // Each page with contents is examined once.
                let page = address & !0xfff;
                current.checked = page.saturating_add(PAGE_SIZE);
                current.tail = self.start_of_tail(page, current.checked.min(current.present));
            }
        }
        if next <= address {
            let end = current.checked.min(current.present);
            if address < current.tail || end.saturating_sub(address) < MIN_ZERO_TAIL {
                return None;
            }
            // The pages of zeros that follow go in the same line.
            next = self.end_of_zeros(end, current.present).max(end);
        }
        let size = next.saturating_sub(address);
        current.address = next;
        self.summary.skipped = self.summary.skipped.saturating_add(size);
        Some(Line::Skipped {
            address: Hex(address),
            size,
            reason,
        })
    }

    /// @brief Decodes at the current address and moves past the result.
    ///
    /// @param current The mapping being swept, with at least a byte left.
    ///
    /// @return An instruction or a byte of data.
    fn decode(&mut self, current: &mut Current) -> Line {
        let address = current.address;
        let mut buffer = [0; 15];
        let left = current.present.saturating_sub(address);
        let length = usize::try_from(left).map_or(buffer.len(), |left| left.min(buffer.len()));
        let bytes = buffer.get_mut(..length).unwrap_or_default();
        // The range was checked when the mapping started, so this cannot fail.
        let _ = self.space.fetch(address, bytes);
        let bytes = &*bytes;

        let Ok(decoded) = IcedDecoder.disassemble(bytes, address) else {
            current.address = address.saturating_add(1);
            self.summary.undecodable = self.summary.undecodable.saturating_add(1);
            return Line::Data {
                address: Hex(address),
                bytes: Encoding(bytes.iter().copied().take(1).collect()),
            };
        };
        let size = u64::try_from(decoded.bytes.len()).unwrap_or(1);
        current.address = address.saturating_add(size);
        self.summary.instructions = self.summary.instructions.saturating_add(1);
        if decoded.inst.is_none() {
            self.count_unsupported(IcedDecoder.decode(bytes, address));
        }
        Line::Instruction {
            address: Hex(address),
            bytes: Encoding(decoded.bytes.to_vec()),
            text: decoded.text,
            supported: decoded.inst.is_some(),
        }
    }

    /// @brief Counts an instruction that the emulator does not execute.
    ///
    /// @param decoded What the decoder of the emulator says about it.
    fn count_unsupported(&mut self, decoded: Result<Inst, DecodeError>) {
        self.summary.unsupported = self.summary.unsupported.saturating_add(1);
        if let Err(
            DecodeError::Unsupported { mnemonic, .. } | DecodeError::Absent { mnemonic, .. },
        ) = decoded
        {
            let count = self
                .summary
                .unsupported_mnemonics
                .entry(mnemonic)
                .or_default();
            *count = count.saturating_add(1);
        }
    }

    /// @brief Starts the next mapping.
    ///
    /// @return Its line, or `None` if there are no more.
    fn start_region(&mut self) -> Option<Line> {
        let region = self.regions.next()?;
        let size = region.end.saturating_sub(region.address);
        let present = self
            .space
            .accessible_prefix(region.address, size, Access::Execute);
        self.current = Some(Current {
            address: region.address,
            end: region.end,
            present: region.address.saturating_add(present),
            checked: 0,
            tail: 0,
        });
        Some(Line::Mapping {
            start: Hex(region.address),
            end: Hex(region.end),
            permissions: region.permissions.to_string(),
            file_offset: region.file.map(|(offset, _)| Hex(offset)),
            file_size: region.file.map_or(0, |(_, size)| size),
        })
    }

    /// @brief Tells which limit does not let the sweep decode more.
    ///
    /// @return `None` if there is none.
    fn exhausted(&self) -> Option<Stop> {
        let done = self
            .summary
            .instructions
            .saturating_add(self.summary.undecodable);
        if done >= self.limit {
            Some(Stop::MaxInstructions)
        } else if self.zero_pages >= MAX_ZERO_PAGES {
            Some(Stop::ZeroPages)
        } else {
            None
        }
    }
}

impl Iterator for Sweep<'_> {
    type Item = Line;

    /// @brief Decodes the next line.
    ///
    /// @return `None` at the end of the range or at a limit, which is then in
    /// [`Summary::stopped_by`].
    fn next(&mut self) -> Option<Line> {
        if self.summary.stopped_by.is_some() {
            return None;
        }
        let Some(mut current) = self
            .current
            .take()
            .filter(|current| current.address < current.end)
        else {
            return self.start_region();
        };
        let skipped = self.skip(&mut current);
        let line = if skipped.is_some() {
            skipped
        } else if let Some(stop) = self.exhausted() {
            self.summary.stopped_by = Some(stop);
            None
        } else {
            Some(self.decode(&mut current))
        };
        self.current = Some(current);
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use tailjump_elf::{Header, Segment};

    #[test]
    fn reading_too_many_pages_of_zeros_ends_the_sweep() -> Result<(), NoListing> {
        let header = Header {
            e_phnum: 1,
            ..Header::default()
        };
        let segment = Segment {
            p_type: 1,
            p_flags: 5,
            p_vaddr: 0x40_0000,
            p_filesz: 0x4000,
            p_memsz: 0x4000,
            ..Segment::default()
        };
        let mut file = [&header.to_bytes()[..], &segment.to_bytes()].concat();
        file.resize(0x4000, 0);
        let program = Program::load(&file)?;
        let options = SweepOptions {
            start: Some(0x40_1000),
            ..SweepOptions::default()
        };

        // A file that reaches the limit takes seconds, so this starts near it.
        let mut sweep = program.sweep(&options);
        sweep.zero_pages = MAX_ZERO_PAGES - 2;
        let sizes: Vec<_> = sweep
            .by_ref()
            .filter_map(|line| match line {
                Line::Skipped { size, .. } => Some(size),
                _ => None,
            })
            .collect();
        assert_eq!(sizes, [0x2000]);
        assert_eq!(sweep.summary().stopped_by, Some(Stop::ZeroPages));
        assert_eq!(sweep.next(), None);

        let mut sweep = program.sweep(&options);
        sweep.zero_pages = MAX_ZERO_PAGES - 3;
        assert_eq!(sweep.by_ref().count(), 2);
        assert_eq!(sweep.summary().stopped_by, None);
        Ok(())
    }
}
