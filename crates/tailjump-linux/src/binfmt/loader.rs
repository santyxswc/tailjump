/*
 * @file loader.rs
 * @brief The mapping loop of the kernel.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief The mapping loop of the kernel.
//!
//! Function names without a file are in `fs/binfmt_elf.c`, v6.18. The kernel
//! computes with 64-bit values that wrap around, and so does this module where
//! it says `wrapping_`.

use alloc::vec::Vec;

use tailjump_core::mem::{
    AddressSpace, Backing, Limit, Mapping, ObjectError, ObjectId, Overlap, PAGE_SIZE, PageRange,
    Permissions, Search,
};
use tailjump_elf::{Elf, FileType, Segment, SegmentFlags, SegmentKind};

use super::error::LoadError;
use super::image::{Extent, Image, Part};
use super::layout::Layout;

/// @brief The bytes that are cleared after the contents, at most a page.
const ZEROS: [u8; 4096] = [0; 4096];

/// @brief Position of an address inside its page (`ELF_PAGEOFFSET`).
///
/// @param value Address or offset.
///
/// @return The low 12 bits.
const fn page_offset(value: u64) -> u64 {
    value & 0xfff
}

/// @brief Rounds down to a page (`ELF_PAGESTART`).
///
/// @param value Address or offset.
///
/// @return Start of the page.
const fn page_start(value: u64) -> u64 {
    value & !0xfff
}

/// @brief Rounds up to a page (`ELF_PAGEALIGN`), wrapping to 0 at the top.
///
/// @param value Address or size.
///
/// @return The rounded value.
const fn page_align(value: u64) -> u64 {
    page_start(value.wrapping_add(0xfff))
}

/// @brief Maps the segments of an ELF file as the Linux kernel does.
///
/// The kernel makes the stack before it maps the file. If the address space
/// already has it, a file that needs its place fails as on Linux. Segments
/// after the first one replace whatever is where they go, the stack included.
///
/// @param file Contents of the whole file.
///
/// @param elf The headers of the same file.
///
/// @param space Address space that receives the mappings. An error leaves it as
/// it was.
///
/// @param layout Where the kernel puts what has no address of its own.
///
/// @return Where everything is.
///
/// @retval `Err(LoadError::Failure)` [`Elf::load_check`] predicts that the
/// kernel kills the process.
///
/// @retval `Err(LoadError::NoFreeRange)` A position-independent image does not
/// fit anywhere.
///
/// @retval `Err(LoadError::Occupied)` The place of the first segment is taken.
///
/// @retval `Err(LoadError::Unmappable)` A segment falls outside the usable
/// addresses at the chosen base.
///
/// @retval `Err(LoadError::EntryOutside)` The entry point does, and there is no
/// interpreter.
///
/// @retval `Err(LoadError::Limit)` A limit of the address space is exceeded.
///
/// @pre `elf` is the result of parsing `file`, and the bounds of `space` are
/// [`Layout::bounds`]. Otherwise nothing panics, and the result is not that of
/// the kernel.
///
/// @note The memory that it takes is that of the file plus one page for each
/// writable segment that ends in zeros, whatever sizes the headers declare.
pub fn load(
    file: &[u8],
    elf: &Elf<'_>,
    space: &mut AddressSpace,
    layout: &Layout,
) -> Result<Image, LoadError> {
    elf.load_check(&layout.load_limits())?;
    // Everything is done on a snapshot, so that a failure in the middle leaves
    // no half-loaded image behind.
    let mut work = space.clone();
    let object = work.create_object(file).map_err(|error| match error {
        ObjectError::Limit(limit) => limit,
        // Creating an object has no other way to fail.
        _ => Limit::Objects,
    })?;
    let mut loader = Loader {
        space: work,
        file: object,
        layout,
        parts: Vec::new(),
    };
    let image = loader.run(elf)?;
    *space = loader.space;
    Ok(image)
}

/// @brief An image on its way into memory.
struct Loader<'a> {
    /// @brief The address space with what has been mapped so far.
    space: AddressSpace,
    /// @brief The object with the content of the file.
    file: ObjectId,
    /// @brief The placement policy.
    layout: &'a Layout,
    /// @brief The mappings made so far.
    parts: Vec<Part>,
}

/// @brief Where an image goes.
#[derive(Clone, Copy)]
struct Placement {
    /// @brief What is added to every address.
    bias: u64,
    /// @brief Bytes that have to be free from the first segment on, in whole
    /// pages. It is 0 if only the segment itself counts.
    reserve: u64,
}

/// @brief What the loop of the kernel remembers about the segments, before
/// adding the bias.
struct Record {
    /// @brief Address of the program headers.
    program_headers: u64,
    /// @brief `start_code` and `end_code`.
    code: Extent,
    /// @brief `start_data` and `end_data`.
    data: Extent,
    /// @brief `elf_brk`, the highest end in memory.
    end: u64,
}

impl Record {
    /// @brief The values before the first segment.
    ///
    /// @return The record.
    const fn new() -> Self {
        Self {
            program_headers: 0,
            code: Extent {
                start: u64::MAX,
                end: 0,
            },
            data: Extent { start: 0, end: 0 },
            end: 0,
        }
    }

    /// @brief Takes a segment into account.
    ///
    /// @param segment A `PT_LOAD`.
    ///
    /// @param table Value of `e_phoff`.
    fn add(&mut self, segment: &Segment, table: u64) {
        let address = segment.p_vaddr;
        let contents_end = address.wrapping_add(segment.p_filesz);
        // The last segment that has the table wins. Only its first byte counts.
        if segment.p_offset <= table && table < segment.p_offset.wrapping_add(segment.p_filesz) {
            self.program_headers = table.wrapping_sub(segment.p_offset).wrapping_add(address);
        }
        if segment.flags().contains(SegmentFlags::EXECUTE) {
            self.code.start = self.code.start.min(address);
            self.code.end = self.code.end.max(contents_end);
        }
        self.data.start = self.data.start.max(address);
        self.data.end = self.data.end.max(contents_end);
        self.end = self.end.max(address.wrapping_add(segment.p_memsz));
    }
}

/// @brief Moves two addresses.
///
/// @param extent The addresses.
///
/// @param bias What is added to them.
///
/// @return The final addresses.
const fn moved(extent: Extent, bias: u64) -> Extent {
    Extent {
        start: extent.start.wrapping_add(bias),
        end: extent.end.wrapping_add(bias),
    }
}

/// @brief The `PT_LOAD`s of a file in the order of the table.
///
/// @param elf The file.
///
/// @return Their indexes and headers.
fn loads<'e>(elf: &'e Elf<'_>) -> impl Iterator<Item = (usize, &'e Segment)> {
    elf.segments()
        .iter()
        .enumerate()
        .filter(|(_, segment)| segment.kind() == SegmentKind::Load)
}

/// @brief Size of the whole image (`total_mapping_size`).
///
/// @param elf The file.
///
/// @return Distance from the lowest page to the highest end.
fn image_span(elf: &Elf<'_>) -> u64 {
    let low = loads(elf).map(|(_, s)| page_start(s.p_vaddr)).min();
    let high = loads(elf)
        .map(|(_, s)| s.p_vaddr.wrapping_add(s.p_memsz))
        .max();
    high.unwrap_or(0).wrapping_sub(low.unwrap_or(0))
}

/// @brief Largest alignment that a segment asks for (`maximum_alignment`).
///
/// @param elf The file.
///
/// @return At least a page, or 0 if no `p_align` is a power of two.
fn alignment(elf: &Elf<'_>) -> u64 {
    let largest = loads(elf)
        .map(|(_, segment)| segment.p_align)
        .filter(|align| align.is_power_of_two())
        .max();
    page_align(largest.unwrap_or(0))
}

/// @brief Tells whether the stack is executable.
///
/// @param elf The file.
///
/// @return What the last `PT_GNU_STACK` says. The kernel looks at all of them.
fn executable_stack(elf: &Elf<'_>) -> bool {
    elf.segments()
        .iter()
        .rfind(|segment| segment.kind() == SegmentKind::GnuStack)
        .is_some_and(|segment| segment.flags().contains(SegmentFlags::EXECUTE))
}

/// @brief Permissions of the pages with file contents (`make_prot`).
///
/// @param flags Value of `p_flags`.
///
/// @return The permissions. The page tables of x86-64 cannot express a page
/// that is written or executed and not read, so those get `READ` too.
fn permissions(flags: SegmentFlags) -> Permissions {
    [
        (SegmentFlags::READ, Permissions::READ),
        (SegmentFlags::WRITE, Permissions::READ | Permissions::WRITE),
        (
            SegmentFlags::EXECUTE,
            Permissions::READ | Permissions::EXECUTE,
        ),
    ]
    .into_iter()
    .filter(|(flag, _)| flags.contains(*flag))
    .fold(Permissions::NONE, |all, (_, given)| all | given)
}

impl Loader<'_> {
    /// @brief Maps every segment and describes the result.
    ///
    /// @param elf The file.
    ///
    /// @return The image.
    ///
    /// @retval `Err(LoadError)` The first failure.
    fn run(&mut self, elf: &Elf<'_>) -> Result<Image, LoadError> {
        let header = elf.header();
        let dynamic = header.file_type() == FileType::Dynamic;
        let interpreter = elf.interpreter();

        let mut placement = Placement {
            bias: 0,
            reserve: 0,
        };
        let mut record = Record::new();
        let mut overlap = Overlap::Refuse;
        for (index, segment) in loads(elf) {
            if overlap == Overlap::Refuse && dynamic {
                placement = self.place(elf, segment, interpreter.is_some())?;
            }
            self.map_segment(index, segment, placement, overlap)?;
            record.add(segment, header.e_phoff);
            // MAP_FIXED_NOREPLACE is for the first segment. The others use
            // MAP_FIXED, which unmaps what is there.
            overlap = Overlap::Replace;
        }

        let bias = placement.bias;
        let entry = header.e_entry.wrapping_add(bias);
        if interpreter.is_none() && entry >= self.layout.task_size() {
            return Err(LoadError::EntryOutside { entry });
        }
        // A position-independent file without interpreter is taken for a
        // loader. Its heap is moved away from the mmap area, where it is.
        let end = if dynamic && interpreter.is_none() {
            self.layout.dynamic_base
        } else {
            record.end.wrapping_add(bias)
        };
        Ok(Image {
            file: self.file,
            load_bias: bias,
            entry,
            program_headers: record.program_headers.wrapping_add(bias),
            code: moved(record.code, bias),
            data: moved(record.data, bias),
            program_break: page_align(end),
            executable_stack: executable_stack(elf),
            interpreter: interpreter.map(<[u8]>::to_vec),
            parts: core::mem::take(&mut self.parts),
        })
    }

    /// @brief Chooses where a position-independent image goes.
    ///
    /// @param elf The file.
    ///
    /// @param first Its first `PT_LOAD`.
    ///
    /// @param has_interpreter Whether there is a `PT_INTERP`.
    ///
    /// @return The place.
    ///
    /// @retval `Err(LoadError::NoFreeRange)` It does not fit.
    fn place(
        &self,
        elf: &Elf<'_>,
        first: &Segment,
        has_interpreter: bool,
    ) -> Result<Placement, LoadError> {
        let reserve = page_align(image_span(elf));
        let alignment = alignment(elf);
        let start = if has_interpreter {
            self.layout.dynamic_base
        } else if first.p_filesz == 0 {
            // The kernel relies on the file mapping to find a free range, and
            // here there is none.
            0
        } else {
            // Without a large alignment the hint of the mapping is the page of
            // ELF_PAGESTART(-p_vaddr) + p_vaddr: page 0, which is no hint, or
            // the last page of the 64-bit space. The second one is above the
            // map window and opens the rest of the task size.
            let high = alignment <= PAGE_SIZE && page_offset(first.p_vaddr) != 0;
            let start = self
                .find_range(reserve, high)
                .ok_or(LoadError::NoFreeRange { size: reserve })?;
            if alignment <= PAGE_SIZE {
                let bias = start.wrapping_sub(page_start(first.p_vaddr));
                return Ok(Placement { bias, reserve });
            }
            start
        };
        let aligned = match alignment.checked_sub(1) {
            Some(mask) => start & !mask,
            None => start,
        };
        Ok(Placement {
            bias: page_start(aligned.wrapping_sub(first.p_vaddr)),
            reserve,
        })
    }

    /// @brief Looks for a free range as `mmap` without an address does
    /// (`arch_get_unmapped_area_topdown`, `arch/x86/kernel/sys_x86_64.c`).
    ///
    /// @param size Size in whole pages.
    ///
    /// @param high Whether the hint is above the map window.
    ///
    /// @return Its first address, or `None` if there is no such range.
    fn find_range(&self, size: u64, high: bool) -> Option<u64> {
        let layout = self.layout;
        let search = |start: u64, end: u64, order| {
            let start = start.max(self.space.bounds().usable().start());
            let window = PageRange::new(start, end.checked_sub(start)?).ok()?;
            let range = self.space.find_free(size, window, order)?;
            Some(range.start())
        };
        let (above, end) = if high {
            let task_size = layout.task_size();
            (task_size.saturating_sub(layout.map_window), task_size)
        } else {
            (0, layout.map_window)
        };
        let top = layout.mmap_base.saturating_add(above);
        // The second search only finds something if a huge stack limit has
        // pushed the mmap base down. It starts at TASK_UNMAPPED_BASE.
        search(0, top, Search::TopDown).or_else(|| {
            let bottom = page_align(layout.map_window.div_euclid(3));
            search(bottom, end, Search::BottomUp)
        })
    }

    /// @brief Maps one segment (`elf_load`).
    ///
    /// @param index Index of the program header.
    ///
    /// @param segment The program header.
    ///
    /// @param placement Where the image goes.
    ///
    /// @param overlap What to do with what is in the place of the contents.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(LoadError)` Something cannot be mapped.
    fn map_segment(
        &mut self,
        index: usize,
        segment: &Segment,
        placement: Placement,
        overlap: Overlap,
    ) -> Result<(), LoadError> {
        let address = placement.bias.wrapping_add(segment.p_vaddr);
        let unmappable = LoadError::Unmappable {
            segment: index,
            address,
        };
        // elf_load() returns this address even if it maps nothing.
        if address >= self.layout.task_size() {
            return Err(unmappable);
        }
        // The headers have been checked: a segment has at most the task size,
        // so none of the sums below goes past 2^64.
        let contents_end = address.wrapping_add(segment.p_filesz);
        let mut zeros_start = page_start(address);
        if segment.p_filesz > 0 {
            zeros_start = page_align(contents_end);
            let range =
                PageRange::covering(address, segment.p_filesz).map_err(|_| unmappable.clone())?;
            if overlap == Overlap::Refuse {
                self.require_free(index, address, range, placement.reserve)?;
            }
            let backing = Backing::Private {
                object: self.file,
                offset: segment.p_offset.wrapping_sub(page_offset(address)),
            };
            self.map(index, address, range, permissions(segment.flags()), backing)?;
        }
        if segment.p_memsz <= segment.p_filesz {
            return Ok(());
        }

        // padzero() clears the rest of the last page of the contents. If the
        // segment is not writable the kernel faults, ignores it, and what the
        // file has there stays visible.
        if segment.flags().contains(SegmentFlags::WRITE) {
            let rest = usize::try_from(zeros_start.saturating_sub(contents_end)).unwrap_or(0);
            let zeros = ZEROS.get(..rest).unwrap_or_default();
            self.space
                .write(contents_end, zeros)
                .map_err(|error| LoadError::from_write(index, address, &error))?;
        }
        // vm_brk_flags(): always readable and writable, whatever the segment
        // says, and it replaces what is there also for the first segment.
        let end = page_align(address.wrapping_add(segment.p_memsz));
        let Some(size) = end.checked_sub(zeros_start).filter(|size| *size > 0) else {
            return Ok(());
        };
        let range = PageRange::new(zeros_start, size).map_err(|_| unmappable)?;
        let execute = if segment.flags().contains(SegmentFlags::EXECUTE) {
            Permissions::EXECUTE
        } else {
            Permissions::NONE
        };
        let permissions = Permissions::READ | Permissions::WRITE | execute;
        self.map(index, address, range, permissions, Backing::Anonymous)
    }

    /// @brief Checks that the place of the first segment is free, and that of
    /// the whole image if the kernel reserves it (`MAP_FIXED_NOREPLACE`).
    ///
    /// The kernel maps the whole range and unmaps what the segment does not
    /// need. Only looking at it gives the same result, and a sparse image is
    /// not charged for its holes.
    ///
    /// @param segment Index of the program header.
    ///
    /// @param address Address of the segment.
    ///
    /// @param contents The pages of its contents.
    ///
    /// @param reserve Bytes of the whole image, or 0.
    ///
    /// @return Nothing if it is free.
    ///
    /// @retval `Err(LoadError::Unmappable)` It is not inside the usable
    /// addresses.
    ///
    /// @retval `Err(LoadError::Occupied)` Something is mapped there.
    fn require_free(
        &self,
        segment: usize,
        address: u64,
        contents: PageRange,
        reserve: u64,
    ) -> Result<(), LoadError> {
        let size = contents.size().max(reserve);
        let usable = self.space.bounds().usable();
        let range = PageRange::new(contents.start(), size)
            .ok()
            .filter(|range| usable.intersection(range) == Some(*range))
            .ok_or(LoadError::Unmappable { segment, address })?;
        self.space
            .find_free(size, range, Search::BottomUp)
            .map(|_| ())
            .ok_or(LoadError::Occupied { segment, address })
    }

    /// @brief Maps a range over whatever is there, and records it.
    ///
    /// @param segment Index of the program header.
    ///
    /// @param address Address of the segment, for the error.
    ///
    /// @param range Where.
    ///
    /// @param permissions What the program can do there.
    ///
    /// @param backing Where the bytes come from.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(LoadError)` It cannot be mapped.
    fn map(
        &mut self,
        segment: usize,
        address: u64,
        range: PageRange,
        permissions: Permissions,
        backing: Backing,
    ) -> Result<(), LoadError> {
        self.space
            .map(range, permissions, backing, Overlap::Replace)
            .map_err(|error| LoadError::from_map(segment, address, &error))?;
        let mapping = Mapping {
            range,
            permissions,
            backing,
        };
        self.parts.push(Part { segment, mapping });
        Ok(())
    }
}
