/*
 * @file placement.rs
 * @brief Finds the base address that the kernel chose, when it chose it at
 *        random.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief The layout of the loader is the one without randomization. Where
//! randomization cannot be disabled, one number of the layout is taken from the
//! process, so that everything else can still be compared exactly.
//!
//! The number is derived from the load bias alone, `AT_ENTRY` less `e_entry`.
//! It is only accepted if randomization could have produced it.

use std::fs;
use std::path::Path;

use tailjump_elf::{Elf, FileType, Segment, SegmentKind};
use tailjump_linux::binfmt::Layout;

/// @brief Size of a page.
const PAGE: u64 = 4096;
/// @brief The most that `arch_mmap_rnd` adds: `vm.mmap_rnd_bits` is at most 32.
const MMAP_RANDOM: u64 = 1 << 44;
/// @brief What the gap below the stack grows by with a random stack: 16 GiB
/// for the randomization and less than 128 MiB for the rest.
const STACK_RANDOM: u64 = (16 << 30) + (128 << 20);
/// @brief The most that `arch_randomize_brk` adds: 1 GiB, and the page that is
/// left before it.
const BREAK_RANDOM: u64 = (1 << 30) + PAGE;
/// @brief From this size on, a file system can align a mapping to a huge page.
const HUGE_PAGE: u64 = 2 << 20;

/// @brief Which number of the layout was taken from the process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Solved {
    /// @brief `mmap_base`, for an image without interpreter.
    MmapBase,
    /// @brief `dynamic_base`, for an image with one.
    DynamicBase,
}

impl Solved {
    /// @brief The name in the report.
    ///
    /// @return The name of the field.
    pub fn name(self) -> &'static str {
        match self {
            Self::MmapBase => "mmap_base",
            Self::DynamicBase => "dynamic_base",
        }
    }
}

/// @brief The layout for one process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Solution {
    /// @brief The layout.
    pub layout: Layout,
    /// @brief Which of its numbers was taken from the process.
    pub solved: Option<Solved>,
    /// @brief How far that number is from the one without randomization. It is
    /// not known if the base was rounded to a large alignment.
    pub distance: Option<u64>,
}

/// @brief The `PT_LOAD`s of a file.
///
/// @param elf The file.
///
/// @return The program headers, in table order.
fn loads<'e>(elf: &'e Elf<'_>) -> impl Iterator<Item = &'e Segment> {
    elf.segments()
        .iter()
        .filter(|s| s.kind() == SegmentKind::Load)
}

/// @brief Size of the whole image in whole pages.
///
/// @param elf The file.
///
/// @return The size.
fn span(elf: &Elf<'_>) -> u64 {
    let low = loads(elf).map(|s| s.p_vaddr - s.p_vaddr % PAGE).min();
    let high = loads(elf).map(|s| s.p_vaddr.wrapping_add(s.p_memsz)).max();
    high.unwrap_or(0)
        .wrapping_sub(low.unwrap_or(0))
        .checked_next_multiple_of(PAGE)
        .unwrap_or(0)
}

/// @brief Largest alignment that a segment asks for.
///
/// @param elf The file.
///
/// @return `None` if no `p_align` is a power of two.
fn alignment(elf: &Elf<'_>) -> Option<u64> {
    loads(elf)
        .map(|s| s.p_align)
        .filter(|align| align.is_power_of_two())
        .max()
}

/// @brief Whether the file system of a directory aligns large mappings to huge
/// pages, which the layout does not model.
///
/// @param mounts Contents of `/proc/self/mounts`.
///
/// @param directory The directory.
///
/// @return `true` if it is a tmpfs mounted with huge pages.
fn aligns_large_files(mounts: &str, directory: &Path) -> bool {
    mounts
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split(' ').collect();
            Some((*fields.get(1)?, *fields.get(3)?))
        })
        .filter(|(point, _)| directory.starts_with(point))
        .max_by_key(|(point, _)| point.len())
        .is_some_and(|(_, options)| {
            options
                .split(',')
                .any(|option| option.starts_with("huge=") && option != "huge=never")
        })
}

/// @brief What decides the addresses on this machine.
#[derive(Debug, Clone, Copy)]
pub struct Policy {
    /// @brief The layout without randomization.
    pub layout: Layout,
    /// @brief Whether the kernel randomized the addresses all the same.
    pub randomized: bool,
    /// @brief Whether the file system aligns large files.
    pub huge: bool,
}

impl Policy {
    /// @brief The policy of a directory of this machine.
    ///
    /// @param layout The layout without randomization.
    ///
    /// @param directory Where the files are.
    ///
    /// @return The policy, with randomization until the runner says otherwise.
    ///
    /// @retval `Err` The list of mounts cannot be read.
    pub fn detect(layout: Layout, directory: &Path) -> Result<Self, String> {
        let mounts = fs::read_to_string("/proc/self/mounts")
            .map_err(|e| format!("/proc/self/mounts: {e}"))?;
        Ok(Self {
            layout,
            randomized: true,
            huge: aligns_large_files(&mounts, directory),
        })
    }

    /// @brief Gives the layout for one process.
    ///
    /// @param elf The file.
    ///
    /// @param entry `AT_ENTRY`.
    ///
    /// @return The layout, and what was taken from the process.
    ///
    /// @retval `Err` Randomization cannot produce that address.
    pub fn solve(&self, elf: &Elf<'_>, entry: u64) -> Result<Solution, String> {
        let fixed = Solution {
            layout: self.layout,
            solved: None,
            distance: None,
        };
        let Some(first) = loads(elf).next() else {
            return Ok(fixed);
        };
        if elf.header().file_type() != FileType::Dynamic {
            return Ok(fixed);
        }
        let has_interpreter = elf.interpreter().is_some();
        if !has_interpreter && first.p_filesz == 0 {
            // The base is 0, not a number of the layout.
            return Ok(fixed);
        }
        let aligned_by_file_system = !has_interpreter && self.huge && span(elf) >= HUGE_PAGE;
        if !self.randomized && !aligned_by_file_system {
            return Ok(fixed);
        }
        let mut layout = self.layout;
        let aligned = alignment(elf).is_some();
        let bias = entry.wrapping_sub(elf.header().e_entry);
        // The bias is the page of the base less the address, so the base is in
        // the page that starts at their sum.
        let sum = bias.wrapping_add(first.p_vaddr);
        let slack = alignment(elf).filter(|align| *align > PAGE).unwrap_or(0);
        // The kernel has rounded this base down to a large alignment. The
        // loader gets one that is not rounded, so it has to do the same.
        let base = sum
            .checked_next_multiple_of(PAGE)
            .and_then(|base| base.checked_add(slack / 2))
            .unwrap_or(0);
        let low_bits = layout.dynamic_base % PAGE;
        let (solved, distance, most) = if has_interpreter {
            // The base is not a multiple of the page size. That is lost if some
            // segment asks for an alignment.
            layout.dynamic_base = if aligned || low_bits >= sum % PAGE {
                (if aligned { base } else { sum - sum % PAGE }) + low_bits
            } else {
                base + low_bits
            };
            let distance = layout.dynamic_base.wrapping_sub(self.layout.dynamic_base);
            (Solved::DynamicBase, distance, MMAP_RANDOM)
        } else {
            let large = slack != 0;
            // Without a large alignment the kernel uses what it finds, and the
            // image starts on the page of its first segment.
            let start = if large { base } else { sum - sum % PAGE };
            let high = !large && first.p_vaddr % PAGE != 0;
            let above = if high {
                layout.task_size() - layout.map_window
            } else {
                0
            };
            layout.mmap_base = start.wrapping_add(span(elf)).wrapping_sub(above);
            let distance = self.layout.mmap_base.wrapping_sub(layout.mmap_base);
            (Solved::MmapBase, distance, MMAP_RANDOM + STACK_RANDOM)
        };
        // Rounding down to a large alignment has moved the base by less than
        // it, down for one number and up in the distance of the other.
        let furthest = most.saturating_add(slack.saturating_mul(2));
        if distance.wrapping_add(slack) > furthest {
            return Err(format!(
                "{} would have to be {distance:#x} away from its place",
                solved.name()
            ));
        }
        Ok(Solution {
            layout,
            solved: Some(solved),
            distance: (slack == 0).then_some(distance),
        })
    }

    /// @brief Compares the start of the heap.
    ///
    /// @param predicted What the loader says.
    ///
    /// @param measured What the kernel recorded.
    ///
    /// @return The distance between them.
    ///
    /// @retval `Err` They differ, or by more than randomization explains.
    pub fn compare_break(&self, predicted: u64, measured: u64) -> Result<u64, String> {
        let distance = measured.wrapping_sub(predicted);
        let allowed = if self.randomized { BREAK_RANDOM } else { 0 };
        if distance > allowed || !distance.is_multiple_of(PAGE) {
            return Err(format!(
                "the program break is {measured:#x} and the loader says {predicted:#x}"
            ));
        }
        Ok(distance)
    }
}

#[cfg(test)]
mod tests {
    use tailjump_elf::parse;

    use super::super::cases;
    use super::super::compare::emulate;
    use super::*;

    /// @brief A policy.
    ///
    /// @param randomized Whether addresses are random.
    ///
    /// @return The policy, for a file system without huge pages.
    fn policy(randomized: bool) -> Policy {
        Policy {
            layout: Layout::default(),
            randomized,
            huge: false,
        }
    }

    /// @brief Loading with a moved base and solving for it gives a layout that
    /// leads to the same bias, for every file with a bias.
    #[test]
    fn a_moved_base_is_found() {
        let mut moved = Layout::default();
        moved.dynamic_base += 0x1234_5000;
        moved.mmap_base -= (16 << 30) + 0x1234_5000;
        for paging in [Layout::FOUR_LEVEL.paging, Layout::FIVE_LEVEL.paging] {
            moved.paging = paging;
            let mut policy = policy(true);
            policy.layout.paging = paging;
            for (name, data) in cases::all() {
                let elf = parse(&data).unwrap();
                let Ok((_, image)) = emulate(&data, &elf, &moved, None) else {
                    continue;
                };
                let layout = policy.solve(&elf, image.entry).expect(&name).layout;
                let (_, again) = emulate(&data, &elf, &layout, None).expect(&name);
                assert_eq!(again.load_bias, image.load_bias, "{name}");
            }
        }
    }

    /// @brief Nothing is taken from the process without randomization, or if the
    /// file has its addresses.
    #[test]
    fn nothing_to_solve() {
        let files = cases::all();
        for (index, randomized) in [(0, true), (files.len() - 1, false)] {
            let elf = parse(&files[index].1).unwrap();
            let solution = policy(randomized).solve(&elf, 5).unwrap();
            assert_eq!(
                (solution.layout, solution.solved),
                (Layout::default(), None)
            );
        }
    }

    /// @brief An address that randomization does not reach is an error.
    #[test]
    fn an_impossible_base_is_refused() {
        let interpreter = cases::interpreter();
        let elf = parse(&interpreter).unwrap();
        assert!(policy(true).solve(&elf, 0x40_0000).is_err());
        assert!(policy(true).solve(&elf, 0x7fff_ffff_0000).is_err());
    }

    /// @brief The heap is exact without randomization, and near with it.
    #[test]
    fn program_break() {
        assert_eq!(policy(false).compare_break(0x5000, 0x5000), Ok(0));
        assert!(policy(false).compare_break(0x5000, 0x6000).is_err());
        assert_eq!(policy(true).compare_break(0x5000, 0x7000), Ok(0x2000));
        assert!(policy(true).compare_break(0x5000, 0x4000).is_err());
        assert!(policy(true).compare_break(0x5000, 0x5001).is_err());
        assert!(policy(true).compare_break(0, 2 << 30).is_err());
    }

    /// @brief The innermost mount counts.
    #[test]
    fn huge_file_systems() {
        let mounts = "overlay / overlay rw 0 0\ntmpfs /tmp tmpfs rw,huge=advise 0 0\n\
                      tmpfs /tmp/a tmpfs rw,huge=never 0 0\n";
        assert!(aligns_large_files(mounts, Path::new("/tmp/x")));
        assert!(!aligns_large_files(mounts, Path::new("/tmp/a/x")));
        assert!(!aligns_large_files(mounts, Path::new("/home")));
    }
}
