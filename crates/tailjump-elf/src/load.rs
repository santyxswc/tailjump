/*
 * @file load.rs
 * @brief Predicts whether the kernel kills the process while it maps the file.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Predicts whether the kernel kills the process while it maps the file.
//!
//! The kernel computes with 64-bit values that wrap around. Where a wrapped
//! value decides the result, this module wraps too, and says so with an explicit
//! `wrapping_` operation.

use core::error::Error;
use core::fmt;

use crate::header::{FileType, Header};
use crate::segment::{Segment, SegmentFlags};

/// @brief `MAX_LFS_FILESIZE`, the limit of a file mapping (`file_mmap_ok`,
/// `mm/mmap.c`, v6.18).
const MAX_FILE_OFFSET: u64 = i64::MAX.unsigned_abs();

/// @brief The address space in which a file would be loaded.
///
/// The default is an unprivileged process on x86-64 with four-level page tables
/// and the usual `vm.mmap_min_addr`.
///
/// @pre `page_size` is a power of two, `task_size` and `map_window` are
/// multiples of it, and `map_window` is not above `task_size`.
/// Other values do not panic, but the result has no meaning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LoadLimits {
    /// @brief Size of a page. It is 4096 on x86-64.
    pub page_size: u64,
    /// @brief `TASK_SIZE`, the first address that a program cannot use. It
    /// bounds the addresses that the file asks for.
    pub task_size: u64,
    /// @brief `DEFAULT_MAP_WINDOW`, the end of the range in which the kernel
    /// chooses addresses unless a hint above it asks for more. It is
    /// `task_size`, except with five-level page tables, where `task_size` has
    /// 56 bits and this stays at 47.
    pub map_window: u64,
    /// @brief `vm.mmap_min_addr`, the lowest address that a process without
    /// `CAP_SYS_RAWIO` can map. Use 0 for a process that has the capability.
    pub minimum_address: u64,
}

impl Default for LoadLimits {
    /// @brief Limits of an unprivileged process with 47-bit addresses.
    ///
    /// @return The limits.
    fn default() -> Self {
        Self {
            page_size: 4096,
            task_size: 0x7fff_ffff_f000,
            map_window: 0x7fff_ffff_f000,
            minimum_address: 65536,
        }
    }
}

impl LoadLimits {
    /// @brief Position of an address inside its page (`ELF_PAGEOFFSET`).
    ///
    /// @param value Address or offset.
    ///
    /// @return The low bits.
    const fn page_offset(&self, value: u64) -> u64 {
        value & self.page_size.wrapping_sub(1)
    }

    /// @brief Rounds down to a page (`ELF_PAGESTART`).
    ///
    /// @param value Address or offset.
    ///
    /// @return Start of the page.
    const fn page_start(&self, value: u64) -> u64 {
        value & !self.page_size.wrapping_sub(1)
    }

    /// @brief Rounds up to a page (`ELF_PAGEALIGN`), wrapping to 0 at the top.
    ///
    /// @param value Address or size.
    ///
    /// @return The rounded value.
    const fn page_align(&self, value: u64) -> u64 {
        self.page_start(value.wrapping_add(self.page_size.wrapping_sub(1)))
    }
}

/// @brief Why the kernel kills the process while it loads the file.
///
/// All of these are found after `begin_new_exec`. The program that called
/// `execve` is gone by then, so the kernel cannot return an error and sends
/// `SIGSEGV` instead (`bprm_execve`, `fs/exec.c`, v6.18).
///
/// Addresses are those the kernel would use: `p_vaddr` for an `ET_EXEC` file,
/// and `p_vaddr` plus the load bias for an `ET_DYN` file if the headers decide
/// the bias.
///
/// @see [`crate::Elf::load_check`]
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LoadFailure {
    /// @brief The `PT_LOAD`s of an `ET_DYN` file span zero bytes.
    EmptyImage,
    /// @brief The `PT_LOAD`s of an `ET_DYN` file span more than the address
    /// space, and the kernel reserves all of it with the first one. If the
    /// kernel chooses where the image goes, the space is that between the
    /// minimum address and the map window, or the task size if the hint of the
    /// mapping is above the window.
    ImageTooLarge {
        /// @brief Distance from the first page to the last byte, wrapped to 64
        /// bits as in the kernel.
        size: u64,
    },
    /// @brief `p_offset` and `p_vaddr` differ within the page, so no mapping
    /// can put the bytes at that address.
    Misaligned {
        /// @brief Index of the program header.
        segment: usize,
        /// @brief Value of `p_offset`.
        offset: u64,
        /// @brief Value of `p_vaddr`.
        address: u64,
    },
    /// @brief The mapping ends beyond the largest file offset.
    OffsetTooLarge {
        /// @brief Index of the program header.
        segment: usize,
        /// @brief Value of `p_offset`.
        offset: u64,
    },
    /// @brief The first page of a mapping is below the minimum address.
    BelowMinimumAddress {
        /// @brief Index of the program header.
        segment: usize,
        /// @brief Address of the segment.
        address: u64,
    },
    /// @brief The segment starts at or above the task size.
    AddressAboveTaskSize {
        /// @brief Index of the program header.
        segment: usize,
        /// @brief Address of the segment.
        address: u64,
    },
    /// @brief The segment is larger than the task size or ends above it.
    EndAboveTaskSize {
        /// @brief Index of the program header.
        segment: usize,
        /// @brief Address of the segment.
        address: u64,
        /// @brief The size that does not fit: `p_filesz` while the file is
        /// mapped, `p_memsz` afterwards.
        size: u64,
    },
    /// @brief A writable segment goes on after its file contents, and the page
    /// where the contents end is completely past the end of the file. The
    /// kernel faults when it clears the rest of that page.
    ZeroFillOutsideFile {
        /// @brief Index of the program header.
        segment: usize,
        /// @brief File offset at which the contents end.
        offset: u64,
        /// @brief Size of the file in bytes.
        file_size: u64,
    },
    /// @brief `p_filesz` is larger than `p_memsz`.
    FileSizeAboveMemorySize {
        /// @brief Index of the program header.
        segment: usize,
        /// @brief Value of `p_filesz`.
        file_size: u64,
        /// @brief Value of `p_memsz`.
        memory_size: u64,
    },
    /// @brief The file has no interpreter and its entry point is above the task
    /// size.
    EntryAboveTaskSize {
        /// @brief Value of `e_entry`.
        entry: u64,
    },
}

impl fmt::Display for LoadFailure {
    /// @brief Writes a sentence that explains the failure.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyImage => f.write_str("the loadable segments span zero bytes"),
            Self::ImageTooLarge { size } => {
                write!(
                    f,
                    "the loadable segments span {size:#x} bytes, more than the address space"
                )
            }
            Self::Misaligned {
                segment,
                offset,
                address,
            } => write!(
                f,
                "segment {segment} has file offset {offset:#x} and address {address:#x}, which differ within the page"
            ),
            Self::OffsetTooLarge { segment, offset } => write!(
                f,
                "segment {segment} at file offset {offset:#x} ends beyond the largest file offset"
            ),
            Self::BelowMinimumAddress { segment, address } => write!(
                f,
                "segment {segment} is at address {address:#x}, below the lowest address a program can map"
            ),
            Self::AddressAboveTaskSize { segment, address } => write!(
                f,
                "segment {segment} is at address {address:#x}, outside the address space"
            ),
            Self::EndAboveTaskSize {
                segment,
                address,
                size,
            } => write!(
                f,
                "segment {segment} ({size:#x} bytes at address {address:#x}) ends outside the address space"
            ),
            Self::ZeroFillOutsideFile {
                segment,
                offset,
                file_size,
            } => write!(
                f,
                "the contents of writable segment {segment} end at file offset {offset:#x}, on a page past the end of the file of {file_size} bytes"
            ),
            Self::FileSizeAboveMemorySize {
                segment,
                file_size,
                memory_size,
            } => write!(
                f,
                "segment {segment} has {file_size:#x} bytes in the file and only {memory_size:#x} in memory"
            ),
            Self::EntryAboveTaskSize { entry } => {
                write!(f, "the entry point {entry:#x} is outside the address space")
            }
        }
    }
}

impl Error for LoadFailure {}

/// @brief What is known about the value added to every address of the file.
#[derive(Clone, Copy)]
enum Bias {
    /// @brief The headers decide it.
    Known(u64),
    /// @brief The kernel picks a free range when it loads the file.
    Chosen {
        /// @brief `p_vaddr` of the first `PT_LOAD`, rounded down to a page.
        first_page: u64,
        /// @brief The end of the range from which the kernel picks.
        ceiling: u64,
    },
}

/// @brief One `PT_LOAD` on its way through the mapping code.
struct Mapping<'a> {
    /// @brief Index of the program header.
    index: usize,
    /// @brief The program header.
    segment: &'a Segment,
    /// @brief Final address of the segment, if the headers decide it.
    address: Option<u64>,
    /// @brief `total_size` of the kernel: the span of the image for the first
    /// segment of an `ET_DYN` file, 0 for every other segment.
    span: u64,
    /// @brief End of the range for an address that the kernel picks.
    ceiling: u64,
    /// @brief The address space.
    limits: &'a LoadLimits,
}

/// @brief Follows the mapping loop of `load_elf_binary` (v6.18).
///
/// @param header The file header, already accepted by the parser.
///
/// @param segments The program headers.
///
/// @param has_interpreter Whether there is a `PT_INTERP`.
///
/// @param file_size Size of the file in bytes.
///
/// @param limits The address space.
///
/// @return Nothing if the loop and the check of the entry point succeed.
///
/// @retval `Err(LoadFailure)` The first failure that the kernel would hit.
pub(crate) fn check(
    header: &Header,
    segments: &[Segment],
    has_interpreter: bool,
    file_size: u64,
    limits: &LoadLimits,
) -> Result<(), LoadFailure> {
    let dynamic = header.file_type() == FileType::Dynamic;
    let mut bias = Bias::Known(0);
    let mut first = true;

    // Table order, not address order: the kernel does not sort.
    for (index, segment) in segments.iter().enumerate().filter(|(_, s)| s.is_load()) {
        let mut span = 0;
        if first && dynamic {
            span = image_span(segments, limits);
            if span == 0 {
                return Err(LoadFailure::EmptyImage);
            }
            bias = dynamic_bias(segments, segment, has_interpreter, limits);
        }
        first = false;

        let (address, ceiling) = match bias {
            Bias::Known(bias) => (Some(segment.p_vaddr.wrapping_add(bias)), limits.task_size),
            Bias::Chosen { ceiling, .. } => (None, ceiling),
        };
        let mapping = Mapping {
            index,
            segment,
            address,
            span,
            ceiling,
            limits,
        };
        mapping.map_file(file_size)?;
        mapping.map_zeroes()?;
        mapping.check_declared_range()?;
    }

    // With an interpreter the kernel jumps to it, and never checks e_entry.
    if !has_interpreter && entry_is_outside(header.e_entry, bias, limits) {
        return Err(LoadFailure::EntryAboveTaskSize {
            entry: header.e_entry,
        });
    }
    Ok(())
}

/// @brief Size of the whole image (`total_mapping_size`, v6.18).
///
/// @param segments The program headers.
///
/// @param limits The address space.
///
/// @return Distance from the lowest page to the highest end. It wraps like the
/// value of the kernel when an address is absurd.
fn image_span(segments: &[Segment], limits: &LoadLimits) -> u64 {
    let (low, high) =
        segments
            .iter()
            .filter(|s| s.is_load())
            .fold((u64::MAX, 0_u64), |(low, high), s| {
                (
                    low.min(limits.page_start(s.p_vaddr)),
                    high.max(s.p_vaddr.wrapping_add(s.p_memsz)),
                )
            });
    high.wrapping_sub(low)
}

/// @brief Finds out whether the headers decide where an `ET_DYN` file goes.
///
/// Normally the kernel starts from a base address of its own choice. In two
/// cases that base is 0 for every choice:
///
/// * An alignment above the map window. The base that the kernel rounds down to
///   the alignment is inside the window, where the only multiple is 0.
/// * No interpreter and a first segment without file contents. The kernel relies
///   on the file mapping to find a free range, and here there is none.
///
/// @param segments The program headers.
///
/// @param first The first `PT_LOAD`.
///
/// @param has_interpreter Whether there is a `PT_INTERP`.
///
/// @param limits The address space.
///
/// @return The bias, or the page from which it will be computed.
fn dynamic_bias(
    segments: &[Segment],
    first: &Segment,
    has_interpreter: bool,
    limits: &LoadLimits,
) -> Bias {
    // maximum_alignment() skips values that are not powers of two.
    let alignment = segments
        .iter()
        .filter(|s| s.is_load() && s.p_align.is_power_of_two())
        .fold(0, |largest, s| s.p_align.max(largest));
    if alignment > limits.map_window || (!has_interpreter && first.p_filesz == 0) {
        return Bias::Known(limits.page_start(0_u64.wrapping_sub(first.p_vaddr)));
    }
    // Without an interpreter and without a large alignment, the hint of the
    // first mapping is the page of `ELF_PAGESTART(-p_vaddr) + p_vaddr`. That is
    // page 0 for an aligned address and the last page of the 64-bit space
    // otherwise, and a hint above the window makes the kernel search all of the
    // task size. With an interpreter the image goes to a fixed address from
    // ELF_ET_DYN_BASE, and only the task size limits where it ends.
    let high_hint = alignment <= limits.page_size && limits.page_offset(first.p_vaddr) != 0;
    Bias::Chosen {
        first_page: limits.page_start(first.p_vaddr),
        ceiling: if has_interpreter || high_hint {
            limits.task_size
        } else {
            limits.map_window
        },
    }
}

/// @brief Tells whether the final entry point is outside the address space.
///
/// `load_elf_binary` compares `e_entry` plus the bias, and the sum can wrap. If
/// the kernel chooses the bias, the answer is `true` only if it holds for every
/// base address that the kernel can choose.
///
/// @param entry Value of `e_entry`.
///
/// @param bias What is known about the bias.
///
/// @param limits The address space.
///
/// @return `true` if the check of the kernel is certain to fail.
fn entry_is_outside(entry: u64, bias: Bias, limits: &LoadLimits) -> bool {
    match bias {
        Bias::Known(bias) => entry.wrapping_add(bias) >= limits.task_size,
        Bias::Chosen {
            first_page,
            ceiling,
        } => {
            // The first page lands between the minimum address and the last page
            // below the ceiling, and the entry point keeps its distance. Whether
            // the sum is valid is still a matter of the task size.
            let distance = entry.wrapping_sub(first_page);
            let last_page = ceiling.saturating_sub(limits.page_size);
            let too_high = distance
                .checked_add(limits.minimum_address)
                .is_none_or(|lowest| lowest >= limits.task_size);
            let wraps_into_range = distance.checked_add(last_page).is_none();
            too_high && !wraps_into_range
        }
    }
}

impl Mapping<'_> {
    /// @brief Maps the file contents (`elf_map` and the first half of
    /// `elf_load`, v6.18).
    ///
    /// @param file_size Size of the file in bytes.
    ///
    /// @return Nothing if the mapping succeeds or there is nothing to map.
    ///
    /// @retval `Err(LoadFailure)` The mapping fails.
    fn map_file(&self, file_size: u64) -> Result<(), LoadFailure> {
        let Self {
            index,
            segment,
            limits,
            ..
        } = *self;
        if segment.p_filesz == 0 {
            // p_offset is not used at all, so it can have any value.
            return Ok(());
        }
        let in_page = limits.page_offset(segment.p_vaddr);
        let size = limits.page_align(segment.p_filesz.wrapping_add(in_page));
        if size == 0 {
            // p_filesz is within a page of 2^64 and the sum wrapped. The kernel
            // maps nothing and rejects the sizes in check_declared_range().
            return Ok(());
        }

        // vm_mmap() tests the overflow first and the alignment second. Both are
        // EINVAL before anything is mapped, so the order cannot be observed, and
        // this one gives the better message for a p_offset near zero.
        let offset = segment.p_offset.wrapping_sub(in_page);
        if limits.page_offset(offset) != 0 {
            return Err(LoadFailure::Misaligned {
                segment: index,
                offset: segment.p_offset,
                address: segment.p_vaddr,
            });
        }
        let too_far = LoadFailure::OffsetTooLarge {
            segment: index,
            offset: segment.p_offset,
        };
        let length = if self.span == 0 {
            size
        } else {
            limits.page_align(self.span)
        };
        if offset.checked_add(length).is_none() {
            return Err(too_far);
        }

        // do_mmap(): a span within a page of 2^64 wraps to a length of 0. If the
        // kernel chooses the address, vm_unmapped_area() (mm/mmap.c) never looks
        // below vm.mmap_min_addr, so the image has to fit above it.
        let room = match self.address {
            Some(_) => limits.task_size,
            None => self.ceiling.saturating_sub(limits.minimum_address),
        };
        if self.span != 0 && (length == 0 || length > room) {
            return Err(LoadFailure::ImageTooLarge { size: self.span });
        }
        self.check_range(0, length, segment.p_filesz)?;
        // file_mmap_ok() compares page numbers. The offset is a whole number of
        // pages here, so comparing bytes gives the same answer.
        if offset > MAX_FILE_OFFSET.saturating_sub(length) {
            return Err(too_far);
        }

        // padzero() clears from the end of the contents to the end of the page.
        // A page without a single byte of the file raises SIGBUS, which the
        // kernel turns into EFAULT and ignores if the segment is not writable.
        let end = segment.p_offset.wrapping_add(segment.p_filesz);
        if segment.p_memsz > segment.p_filesz
            && segment.flags().contains(SegmentFlags::WRITE)
            && limits.page_offset(end) != 0
            && limits.page_start(end) >= file_size
        {
            return Err(LoadFailure::ZeroFillOutsideFile {
                segment: index,
                offset: end,
                file_size,
            });
        }
        Ok(())
    }

    /// @brief Maps the zeroed pages after the file contents (`vm_brk_flags`, in
    /// the second half of `elf_load`, v6.18).
    ///
    /// @return Nothing if the mapping succeeds or there is nothing to map.
    ///
    /// @retval `Err(LoadFailure)` The mapping fails.
    fn map_zeroes(&self) -> Result<(), LoadFailure> {
        let Self {
            segment, limits, ..
        } = *self;
        let in_page = limits.page_offset(segment.p_vaddr);
        if segment.p_memsz > segment.p_filesz {
            // Distances from the first page of the segment.
            let start = if segment.p_filesz == 0 {
                0
            } else {
                limits.page_align(in_page.wrapping_add(segment.p_filesz))
            };
            let end = limits.page_align(in_page.wrapping_add(segment.p_memsz));
            let length = end.wrapping_sub(start);
            if length != 0 {
                self.check_range(start, length, segment.p_memsz)?;
            }
        }
        // elf_load() returns the address even if it mapped nothing, and the
        // caller rejects it if it is outside the address space.
        match self.address {
            Some(address) if limits.page_start(address) >= limits.task_size => {
                Err(LoadFailure::AddressAboveTaskSize {
                    segment: self.index,
                    address,
                })
            }
            _ => Ok(()),
        }
    }

    /// @brief Applies the limits of a mapping at a fixed address
    /// (`__get_unmapped_area` and `cap_mmap_addr`, v6.18).
    ///
    /// If the kernel chooses the address, only the length can be judged.
    ///
    /// @param start Distance from the first page of the segment.
    ///
    /// @param length Length of the mapping, in whole pages.
    ///
    /// @param size Size that caused the mapping, for the report.
    ///
    /// @return Nothing if the range can be mapped.
    ///
    /// @retval `Err(LoadFailure::EndAboveTaskSize)` It is too long or ends too high.
    ///
    /// @retval `Err(LoadFailure::AddressAboveTaskSize)` It starts too high.
    ///
    /// @retval `Err(LoadFailure::BelowMinimumAddress)` It starts too low.
    fn check_range(&self, start: u64, length: u64, size: u64) -> Result<(), LoadFailure> {
        let Self {
            index: segment,
            limits,
            ..
        } = *self;
        let address = self.address.unwrap_or(self.segment.p_vaddr);
        // Being too long and starting too high are both ENOMEM. A start that is
        // outside is the more precise report.
        if self.address.is_some() && address >= limits.task_size {
            return Err(LoadFailure::AddressAboveTaskSize { segment, address });
        }
        let Some(room) = limits.task_size.checked_sub(length) else {
            return Err(LoadFailure::EndAboveTaskSize {
                segment,
                address,
                size,
            });
        };
        if self.address.is_some() {
            let page = limits.page_start(address).wrapping_add(start);
            if page > room {
                return Err(LoadFailure::EndAboveTaskSize {
                    segment,
                    address,
                    size,
                });
            }
            if page < limits.minimum_address {
                return Err(LoadFailure::BelowMinimumAddress { segment, address });
            }
        }
        Ok(())
    }

    /// @brief Checks the declared address and sizes, which `load_elf_binary`
    /// does after mapping the segment and without the bias.
    ///
    /// @return Nothing if the segment is inside the address space.
    ///
    /// @retval `Err(LoadFailure::AddressAboveTaskSize)` `p_vaddr` is too high.
    ///
    /// @retval `Err(LoadFailure::FileSizeAboveMemorySize)` `p_filesz` is larger
    /// than `p_memsz`.
    ///
    /// @retval `Err(LoadFailure::EndAboveTaskSize)` The segment ends too high.
    fn check_declared_range(&self) -> Result<(), LoadFailure> {
        let segment = self.index;
        let Segment {
            p_vaddr: address,
            p_filesz,
            p_memsz,
            ..
        } = *self.segment;
        // One condition with four parts and one result in the kernel. The order
        // is that of the source, and cannot be observed.
        if address >= self.limits.task_size {
            return Err(LoadFailure::AddressAboveTaskSize { segment, address });
        }
        if p_filesz > p_memsz {
            return Err(LoadFailure::FileSizeAboveMemorySize {
                segment,
                file_size: p_filesz,
                memory_size: p_memsz,
            });
        }
        match self.limits.task_size.checked_sub(p_memsz) {
            Some(room) if address <= room => Ok(()),
            _ => Err(LoadFailure::EndAboveTaskSize {
                segment,
                address,
                size: p_memsz,
            }),
        }
    }
}
