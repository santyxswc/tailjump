/*
 * @file explain.rs
 * @brief Names why the kernel may kill a file that the parser accepts.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Three causes are not properties of the file alone: the memory policy
//! of the machine, the place of the stack and the base that the kernel chooses
//! for a position-independent image. A kill that none of them explains is a
//! contradiction.

use std::fmt;
use std::fs;

use tailjump_elf::{FileType, Header, LoadLimits, Segment, SegmentFlags, SegmentKind, parse};

/// @brief The most that the kernel moves the stack below the map window:
/// 16 GiB of randomization, and 16 MiB for the stack itself and its alignment.
const STACK_REACH: u64 = (16 << 30) + (16 << 20);
/// @brief Size of a page.
const PAGE: u64 = 4096;

/// @brief Why the kernel may kill an accepted file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Explanation {
    /// @brief The memory accounting refuses a request of the file.
    Memory,
    /// @brief A mapping at a fixed address is where the stack may be.
    Stack,
    /// @brief It depends on the base that the kernel chooses.
    Placement,
}

impl Explanation {
    /// @brief The explanations in the order of the tally.
    pub const ALL: [Self; 3] = [Self::Memory, Self::Stack, Self::Placement];

    /// @brief The word used in the report.
    ///
    /// @return The word.
    pub fn name(self) -> &'static str {
        match self {
            Self::Memory => "memory",
            Self::Stack => "stack",
            Self::Placement => "placement",
        }
    }
}

/// @brief The memory policy of the machine. Sizes are in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Memory {
    /// @brief `vm.overcommit_memory`.
    overcommit: u8,
    /// @brief `MemTotal`.
    total: u64,
    /// @brief `SwapTotal`.
    swap: u64,
    /// @brief `CommitLimit`.
    commit_limit: u64,
}

impl Memory {
    /// @brief The policy from the texts of the two files that describe it.
    ///
    /// @param overcommit Contents of `/proc/sys/vm/overcommit_memory`.
    ///
    /// @param meminfo Contents of `/proc/meminfo`.
    ///
    /// @return The policy.
    ///
    /// @retval `Err` The mode or a size is missing or not a number.
    fn from_texts(overcommit: &str, meminfo: &str) -> Result<Self, String> {
        let size = |key: &str| {
            meminfo
                .lines()
                .find_map(|line| line.strip_prefix(key)?.strip_prefix(':'))
                .and_then(|rest| rest.split_whitespace().next())
                .and_then(|kib| kib.parse::<u64>().ok())
                .and_then(|kib| kib.checked_mul(1024))
                .ok_or(format!("/proc/meminfo has no {key}"))
        };
        Ok(Self {
            overcommit: overcommit
                .trim()
                .parse()
                .map_err(|e| format!("vm.overcommit_memory: {e}"))?,
            total: size("MemTotal")?,
            swap: size("SwapTotal")?,
            commit_limit: size("CommitLimit")?,
        })
    }

    /// @brief The policy of this machine.
    ///
    /// @return The policy.
    ///
    /// @retval `Err` A file cannot be read or does not have the expected form.
    pub fn detect() -> Result<Self, String> {
        let read = |path: &str| fs::read_to_string(path).map_err(|e| format!("{path}: {e}"));
        Self::from_texts(
            &read("/proc/sys/vm/overcommit_memory")?,
            &read("/proc/meminfo")?,
        )
    }

    /// @brief Whether a single request is certain to be refused.
    ///
    /// Mode 0 refuses a request larger than memory and swap
    /// (`__vm_enough_memory`, `mm/util.c`), mode 2 one that passes the commit
    /// limit, and mode 1 refuses nothing.
    ///
    /// @param request Size of the request in bytes.
    ///
    /// @return `true` if it is refused.
    fn refuses(&self, request: u64) -> bool {
        match self.overcommit {
            1 => false,
            2 => request > self.commit_limit,
            _ => request > self.total.saturating_add(self.swap),
        }
    }
}

impl fmt::Display for Memory {
    /// @brief Writes the line of the report header.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "vm.overcommit_memory {}, MemTotal {} MiB, SwapTotal {} MiB",
            self.overcommit,
            self.total >> 20,
            self.swap >> 20
        )
    }
}

/// @brief Rounds up to a page, stopping at the largest value.
///
/// @param value Address or size.
///
/// @return The rounded value.
fn page_up(value: u64) -> u64 {
    value.checked_next_multiple_of(PAGE).unwrap_or(u64::MAX)
}

/// @brief The `PT_LOAD`s of a table.
///
/// @param segments The program headers.
///
/// @return Those that are loaded, in table order.
fn loads(segments: &[Segment]) -> impl Iterator<Item = &Segment> {
    segments.iter().filter(|s| s.kind() == SegmentKind::Load)
}

/// @brief The largest request that the memory accounting sees: the zero-filled
/// part of a segment, the file mapping of a writable one, and the whole image
/// when the first segment of an `ET_DYN` file is writable.
///
/// @param header The file header.
///
/// @param segments The program headers.
///
/// @return The size in bytes.
fn largest_request(header: &Header, segments: &[Segment]) -> u64 {
    let writable = |s: &Segment| s.flags().contains(SegmentFlags::WRITE);
    let each = loads(segments).map(|s| {
        let in_page = s.p_vaddr % PAGE;
        let end = |size: u64| page_up(in_page.saturating_add(size));
        let mapped = if s.p_filesz == 0 { 0 } else { end(s.p_filesz) };
        let zeroes = if s.p_memsz > s.p_filesz {
            end(s.p_memsz).saturating_sub(mapped)
        } else {
            0
        };
        if writable(s) {
            zeroes.max(mapped)
        } else {
            zeroes
        }
    });
    let whole_image = loads(segments)
        .next()
        .filter(|first| {
            header.file_type() == FileType::Dynamic && first.p_filesz > 0 && writable(first)
        })
        .map(|_| {
            let low = loads(segments).map(|s| s.p_vaddr - s.p_vaddr % PAGE).min();
            let high = loads(segments)
                .map(|s| s.p_vaddr.wrapping_add(s.p_memsz))
                .max();
            page_up(high.unwrap_or(0).wrapping_sub(low.unwrap_or(0)))
        });
    each.chain(whole_image).max().unwrap_or(0)
}

/// @brief The bias of a file without interpreter, if the headers decide it.
///
/// @param header The file header.
///
/// @param segments The program headers.
///
/// @param limits The address space.
///
/// @return 0 for `ET_EXEC`. For `ET_DYN`, the bias that moves the first segment
/// to page 0, or `None` if the kernel chooses the base.
fn fixed_bias(header: &Header, segments: &[Segment], limits: &LoadLimits) -> Option<u64> {
    if header.file_type() != FileType::Dynamic {
        return Some(0);
    }
    let first = loads(segments).next()?;
    let aligned_away =
        loads(segments).any(|s| s.p_align.is_power_of_two() && s.p_align > limits.map_window);
    let below = 0_u64.wrapping_sub(first.p_vaddr);
    (aligned_away || first.p_filesz == 0).then_some(below - below % PAGE)
}

/// @brief Whether a mapping at a fixed address reaches the range of the stack.
///
/// @param segments The program headers.
///
/// @param bias Value added to every address.
///
/// @param limits The address space.
///
/// @return `true` if one does.
fn meets_stack(segments: &[Segment], bias: u64, limits: &LoadLimits) -> bool {
    let bottom = limits.map_window.saturating_sub(STACK_REACH);
    loads(segments).any(|s| {
        let address = s.p_vaddr.wrapping_add(bias);
        let start = address - address % PAGE;
        let length = page_up((address % PAGE).saturating_add(s.p_memsz));
        length > 0 && start < limits.map_window && start.saturating_add(length) > bottom
    })
}

/// @brief Looks for a reason why the kernel may kill a file that the parser
/// accepts.
///
/// @param data Contents of the file.
///
/// @param limits The address space.
///
/// @param memory The memory policy.
///
/// @return The first that applies, or `None`.
pub fn explain(data: &[u8], limits: &LoadLimits, memory: &Memory) -> Option<Explanation> {
    let elf = parse(data).ok()?;
    let (header, segments) = (elf.header(), elf.segments());
    if memory.refuses(largest_request(header, segments)) {
        return Some(Explanation::Memory);
    }
    match fixed_bias(header, segments, limits) {
        Some(bias) => meets_stack(segments, bias, limits).then_some(Explanation::Stack),
        None => Some(Explanation::Placement),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// @brief 8 GiB of memory, 1 GiB of swap, a commit limit of 5 GiB.
    const MEMINFO: &str = "MemTotal:  8388608 kB\nSwapTotal: 1048576 kB\nCommitLimit: 5242880 kB\n";

    /// @brief A file with the given segments.
    ///
    /// @param kind `e_type`.
    ///
    /// @param segments The program headers.
    ///
    /// @return The headers, padded to a page.
    fn file(kind: u16, segments: &[Segment]) -> Vec<u8> {
        let header = Header {
            e_type: kind,
            e_phnum: u16::try_from(segments.len()).expect("too many"),
            ..Header::default()
        };
        let mut bytes = header.to_bytes().to_vec();
        bytes.extend(segments.iter().flat_map(Segment::to_bytes));
        bytes.resize(4096, 0);
        bytes
    }

    /// @brief A `PT_LOAD` at offset 0.
    ///
    /// @param flags `p_flags`.
    ///
    /// @param address `p_vaddr`.
    ///
    /// @param memory `p_memsz`; 0x81 bytes come from the file.
    ///
    /// @return The program header.
    fn segment(flags: u32, address: u64, memory: u64) -> Segment {
        Segment {
            p_type: 1,
            p_flags: flags,
            p_vaddr: address,
            p_filesz: 0x81,
            p_memsz: memory,
            p_align: PAGE,
            ..Segment::default()
        }
    }

    /// @brief The explanation of a file under a memory mode.
    ///
    /// @param mode `vm.overcommit_memory`.
    ///
    /// @param data The file.
    ///
    /// @return The explanation.
    fn explained(mode: &str, data: &[u8]) -> Option<Explanation> {
        let memory = Memory::from_texts(mode, MEMINFO).expect("valid texts");
        explain(data, &LoadLimits::default(), &memory)
    }

    /// @brief The texts are read, and incomplete ones are errors.
    #[test]
    fn memory_from_texts() {
        let expected = Memory {
            overcommit: 0,
            total: 8 << 30,
            swap: 1 << 30,
            commit_limit: 5 << 30,
        };
        assert_eq!(Memory::from_texts("0\n", MEMINFO), Ok(expected));
        assert!(Memory::from_texts("x", MEMINFO).is_err());
        assert!(Memory::from_texts("0", "MemTotal: 1 kB\n").is_err());
    }

    /// @brief Each mode has its own limit.
    #[test]
    fn modes() {
        let refused = |mode, request| {
            Memory::from_texts(mode, MEMINFO)
                .expect("valid texts")
                .refuses(request)
        };
        assert!(!refused("0", 9 << 30));
        assert!(refused("0", (9 << 30) + 1));
        assert!(refused("2", (5 << 30) + 1));
        assert!(!refused("1", u64::MAX));
    }

    /// @brief Zero fill counts in any segment, contents only if writable, and
    /// the whole image of a file whose first segment is writable.
    #[test]
    fn requests() {
        let request = |kind, segments: &[Segment]| {
            let header = Header {
                e_type: kind,
                ..Header::default()
            };
            largest_request(&header, segments)
        };
        assert_eq!(request(2, &[segment(5, 0x40_0000, 0x81)]), 0);
        assert_eq!(request(2, &[segment(6, 0x40_0000, 0x81)]), PAGE);
        assert_eq!(request(2, &[segment(5, 0x40_0000, 0x3000)]), 2 * PAGE);
        let apart = [segment(6, 0, 0x81), segment(5, 0x10_0000, 0x81)];
        assert_eq!(request(3, &apart), 0x10_1000);
        assert_eq!(request(2, &apart), PAGE);
    }

    /// @brief A huge request is explained by the memory policy, unless the
    /// policy refuses nothing.
    #[test]
    fn memory_explains() {
        let huge = file(2, &[segment(5, 0x40_0000, 0x200_0000_0081)]);
        assert_eq!(explained("0", &huge), Some(Explanation::Memory));
        assert_eq!(explained("1", &huge), None);
    }

    /// @brief A fixed mapping near the top of the window meets the stack; one
    /// elsewhere has no explanation.
    #[test]
    fn stack_explains() {
        let near = file(2, &[segment(5, 0x7ffc_0000_0000, 0x81)]);
        assert_eq!(explained("1", &near), Some(Explanation::Stack));
        for address in [0x40_0000, 0x7ff0_0000_0000, 0x8000_0000_0000] {
            let far = file(2, &[segment(5, address, 0x81)]);
            assert_eq!(explained("1", &far), None, "{address:#x}");
        }
    }

    /// @brief Only a base chosen by the kernel is a matter of placement.
    #[test]
    fn placement_explains() {
        let chosen = file(3, &[segment(5, 0, 0x81)]);
        assert_eq!(explained("1", &chosen), Some(Explanation::Placement));
        let mut no_contents = segment(5, 0, 0x81);
        no_contents.p_filesz = 0;
        assert_eq!(explained("1", &file(3, &[no_contents])), None);
    }
}
