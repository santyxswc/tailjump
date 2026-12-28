/*
 * @file coverage.rs
 * @brief The code that was executed, and the modules where it is.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The code that was executed, and the modules where it is.
//!
//! The tools that show coverage look for a module by its name and place the
//! blocks at a distance from its start. A packed program executes code that is in
//! no file, so what is a module needs a decision:
//!
//! * the image of the program is one, from its first segment to its last one;
//! * the memory that the program maps at an address that it does not choose is
//!   another one each time, and what it maps later on top of it or right after
//!   it at an address that it chooses is a part of it. This is how a stub makes
//!   room for the program that it hides, so the module starts where that
//!   program does.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt::Write as _;
use core::ops::Range;

/// @brief The most blocks that are kept.
const BLOCKS: usize = 1 << 20;

/// @brief The most modules. Their number has 16 bits in the file.
const MODULES: usize = 1 << 12;

/// @brief The part of a module that a block can be in: 2 GiB. The distance has
/// 32 bits in the file, and Cartographer reads it with a sign.
const REACH: u64 = 1 << 31;

/// @brief The most bytes of a block in the file. The size has 16 bits, and
/// Cartographer reads it with a sign.
const LARGEST: u64 = 0x7fff;

/// @brief How many of the last blocks are remembered to answer fast. The index
/// has 12 bits.
const RECENT: usize = 1 << 12;

/// @brief A block of code that was executed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Executed {
    /// @brief Distance from the start of the module.
    offset: u32,
    /// @brief Size in bytes.
    size: u16,
    /// @brief Index of the module.
    module: u16,
}

/// @brief A module of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Module {
    /// @brief Address of its start.
    pub start: u64,
    /// @brief Address after its end.
    pub end: u64,
    /// @brief Address where it starts to execute, or zero.
    pub entry: u64,
    /// @brief Its path or its name, with printable ASCII and without commas.
    pub name: String,
}

/// @brief Memory that is mapped now, and what it belongs to.
#[derive(Debug, Clone)]
struct Region {
    /// @brief Address after its end.
    end: u64,
    /// @brief Address from which the distances are measured.
    base: u64,
    /// @brief The name.
    name: Arc<str>,
    /// @brief Which region it was when it was made. The parts of one that was
    /// divided have the same number.
    origin: u64,
}

/// @brief The code that was executed.
///
/// ```
/// use tailjump_trace::Coverage;
///
/// let mut coverage = Coverage::default();
/// coverage.program(b"/home/user/program", 0x40_0000..0x40_2000, 0x40_1000);
/// assert!(coverage.add(0x40_1000, 5));
/// assert!(!coverage.add(0x40_1000, 5), "it is there already");
///
/// let file = coverage.to_drcov();
/// assert!(file.starts_with(b"DRCOV VERSION: 2\n"));
/// ```
#[derive(Debug, Clone)]
pub struct Coverage {
    /// @brief What is mapped, by its first address.
    regions: BTreeMap<u64, Region>,
    /// @brief How many regions were made.
    origins: u64,
    /// @brief The modules.
    modules: Vec<Module>,
    /// @brief The module of a region, by its number and the distance in units of
    /// [`REACH`].
    places: BTreeMap<(u64, u64), u16>,
    /// @brief The blocks in the order of their first execution.
    blocks: Vec<Executed>,
    /// @brief The same ones: address, size and module.
    seen: BTreeSet<(u64, u64, u16)>,
    /// @brief The last blocks that were given, by a part of their address.
    recent: Vec<(u64, u64)>,
    /// @brief Blocks that were not kept because there were too many.
    dropped: u64,
}

impl Default for Coverage {
    /// @brief Nothing is mapped and nothing was executed.
    ///
    /// @return The coverage.
    fn default() -> Self {
        Self {
            regions: BTreeMap::new(),
            origins: 0,
            modules: Vec::new(),
            places: BTreeMap::new(),
            blocks: Vec::new(),
            seen: BTreeSet::new(),
            recent: vec![(0, 0); RECENT],
            dropped: 0,
        }
    }
}

/// @brief Makes a name that the readers do not take for something else.
///
/// @param name The name.
///
/// @return The name with an underscore instead of each byte that is not
/// printable ASCII, and instead of each comma, which separates the columns.
fn clean(name: &[u8]) -> String {
    let clean = |byte: &u8| match byte {
        b',' => '_',
        b' '..=b'~' => char::from(*byte),
        _ => '_',
    };
    name.iter().map(clean).collect()
}

impl Coverage {
    /// @brief Says where the image of the program is. It is the first module,
    /// also if none of its code is executed.
    ///
    /// @param name The path of the program.
    ///
    /// @param range Its addresses.
    ///
    /// @param entry Address of the first instruction.
    pub fn program(&mut self, name: &[u8], range: Range<u64>, entry: u64) {
        let name: Arc<str> = clean(name).into();
        self.modules.insert(
            0,
            Module {
                start: range.start,
                end: range.end.min(range.start.saturating_add(REACH)),
                entry,
                name: String::from(&*name),
            },
        );
        let origin = self.put(&range, name);
        self.places.insert((origin, 0), 0);
    }

    /// @brief Makes a region.
    ///
    /// @param range Its addresses. What was there is not there any more.
    ///
    /// @param name Its name.
    ///
    /// @return Its number.
    fn put(&mut self, range: &Range<u64>, name: Arc<str>) -> u64 {
        self.cut_out(range);
        let origin = self.origins;
        self.origins = origin.saturating_add(1);
        let region = Region {
            end: range.end,
            base: range.start,
            name,
            origin,
        };
        self.regions.insert(range.start, region);
        origin
    }

    /// @brief Says that memory was mapped.
    ///
    /// @param range Its addresses.
    ///
    /// @param chosen Whether the program chose the address.
    pub fn map(&mut self, range: Range<u64>, chosen: bool) {
        self.forget_recent();
        if chosen && self.extend(&range) {
            return;
        }
        self.put(&range, format!("mapped-{:x}", range.start).into());
    }

    /// @brief Adds a range to the region where it starts, or after which it
    /// comes.
    ///
    /// @param range The range.
    ///
    /// @return `false` if there is none.
    fn extend(&mut self, range: &Range<u64>) -> bool {
        let mut before = self.regions.range(..=range.start);
        let Some((start, region)) = before.next_back() else {
            return false;
        };
        let (start, end) = (*start, region.end);
        if end < range.start {
            return false;
        }
        if range.end > end {
            self.cut_out(&(end..range.end));
            if let Some(region) = self.regions.get_mut(&start) {
                region.end = range.end;
                let places = (region.origin, 0)..=(region.origin, u64::MAX);
                for ((_, part), module) in self.places.range(places) {
                    let limit = part.saturating_add(1).saturating_mul(REACH);
                    let limit = region.base.saturating_add(limit);
                    let module = self.modules.get_mut(usize::from(*module));
                    if let Some(module) = module {
                        module.end = module.end.max(range.end.min(limit));
                    }
                }
            }
        }
        true
    }

    /// @brief Says that memory was unmapped.
    ///
    /// @param range Its addresses.
    pub fn unmap(&mut self, range: Range<u64>) {
        self.forget_recent();
        self.cut_out(&range);
    }

    /// @brief Takes a range out of the regions. The modules stay, because their
    /// code was executed.
    ///
    /// @param range The range.
    fn cut_out(&mut self, range: &Range<u64>) {
        let first = self.regions.range(..range.start).next_back();
        let first = first.map_or(range.start, |(start, _)| *start);
        let touched: Vec<u64> = self
            .regions
            .range(first..range.end.max(first))
            .filter(|(_, region)| region.end > range.start)
            .map(|(start, _)| *start)
            .collect();
        for start in touched {
            let Some(region) = self.regions.remove(&start) else {
                continue;
            };
            if region.end > range.end {
                self.regions.insert(range.end, region.clone());
            }
            if start < range.start {
                let end = range.start;
                self.regions.insert(start, Region { end, ..region });
            }
        }
    }

    /// @brief Forgets the last blocks, because their addresses can be of another
    /// module now.
    fn forget_recent(&mut self) {
        self.recent.fill((0, 0));
    }

    /// @brief Says that code was executed in a row.
    ///
    /// @param address Address of the first byte.
    ///
    /// @param size How many bytes.
    ///
    /// @return `true` if it is a block that was not there. After a million of
    /// them no other one is added.
    pub fn add(&mut self, address: u64, size: u64) -> bool {
        let slot = usize::try_from((address ^ (address >> 12) ^ size) & 0xfff).unwrap_or(0);
        let slot = self.recent.get_mut(slot);
        if let Some(slot) = slot {
            if *slot == (address, size) {
                return false;
            }
            *slot = (address, size);
        }
        let mut new = false;
        let end = address.saturating_add(size);
        let mut next = address;
        while next < end {
            let Some((module, start, limit)) = self.module_at(next) else {
                self.dropped = self.dropped.saturating_add(1);
                break;
            };
            let stop = end.min(limit).min(next.saturating_add(LARGEST));
            let size = stop.saturating_sub(next);
            if size == 0 {
                break;
            }
            new |= self.insert(next, size, module, start);
            next = stop;
        }
        new
    }

    /// @brief Adds a block that fits in the file.
    ///
    /// @param address Its address.
    ///
    /// @param size Its size.
    ///
    /// @param module Index of its module.
    ///
    /// @param start Address of the module.
    ///
    /// @return `true` if it was not there.
    fn insert(&mut self, address: u64, size: u64, module: u16, start: u64) -> bool {
        if self.seen.contains(&(address, size, module)) {
            return false;
        }
        let offset = u32::try_from(address.saturating_sub(start));
        let (Ok(offset), Ok(short)) = (offset, u16::try_from(size)) else {
            return false;
        };
        if self.blocks.len() >= BLOCKS {
            self.dropped = self.dropped.saturating_add(1);
            return false;
        }
        self.seen.insert((address, size, module));
        self.blocks.push(Executed {
            offset,
            size: short,
            module,
        });
        true
    }

    /// @brief Finds the module of an address, and makes it if it is the first
    /// time that its code is executed.
    ///
    /// @param address The address.
    ///
    /// @return Its index, its address, and the address after the last one for
    /// which the answer is the same. `None` if nothing is mapped there or there
    /// are too many.
    fn module_at(&mut self, address: u64) -> Option<(u16, u64, u64)> {
        let (_, region) = self.regions.range(..=address).next_back()?;
        if region.end <= address {
            return None;
        }
        let part = address.saturating_sub(region.base) / REACH;
        let start = region.base.saturating_add(part.saturating_mul(REACH));
        let limit = region.end.min(start.saturating_add(REACH));
        if let Some(module) = self.places.get(&(region.origin, part)) {
            // What is after a hole can be executed later than what is before.
            if let Some(module) = self.modules.get_mut(usize::from(*module)) {
                module.end = module.end.max(limit);
            }
            return Some((*module, start, limit));
        }
        if self.modules.len() >= MODULES {
            return None;
        }
        let module = u16::try_from(self.modules.len()).ok()?;
        let mut name = String::from(&*region.name);
        if part > 0 {
            let _ = write!(name, "-{start:x}");
        }
        // The same addresses can be mapped again for something else.
        let same = |known: &&Module| known.start == start;
        let before = self.modules.iter().filter(same).count();
        if before > 0 {
            let _ = write!(name, "-{}", before.saturating_add(1));
        }
        self.places.insert((region.origin, part), module);
        self.modules.push(Module {
            start,
            end: limit,
            entry: 0,
            name,
        });
        Some((module, start, limit))
    }

    /// @brief Adds a module that is a file made from the memory, with the blocks
    /// that are inside. They stay in the module where they were too.
    ///
    /// Whoever opens that file then finds its coverage.
    ///
    /// @param name Its name. If a module has it already, `-rebuilt` is added.
    ///
    /// @param parts The addresses of what is in the file. The first one is where
    /// it starts.
    ///
    /// @param entry Address of its first instruction.
    pub fn add_view(&mut self, name: &[u8], parts: &[Range<u64>], entry: u64) {
        let start = parts.iter().map(|part| part.start).min();
        let end = parts.iter().map(|part| part.end).max();
        let (Some(start), Some(end)) = (start, end) else {
            return;
        };
        let Ok(module) = u16::try_from(self.modules.len()) else {
            return;
        };
        // Another view has blocks of its own, which are the same ones.
        let mut taken = BTreeSet::new();
        let inside: Vec<Executed> = self
            .blocks()
            .filter(|block| taken.insert(*block))
            .filter(|(address, size)| {
                let end = address.saturating_add(*size);
                let holds = |part: &Range<u64>| part.start <= *address && end <= part.end;
                parts.iter().any(holds)
            })
            .filter_map(|(address, size)| {
                let offset = address.checked_sub(start).filter(|it| *it < REACH)?;
                Some(Executed {
                    offset: u32::try_from(offset).ok()?,
                    size: u16::try_from(size).ok()?,
                    module,
                })
            })
            .collect();
        let mut name = clean(name);
        let file = |name: &str| String::from(name.rsplit('/').next().unwrap_or_default());
        if self.modules.iter().any(|it| file(&it.name) == file(&name)) {
            name.push_str("-rebuilt");
        }
        self.modules.push(Module {
            start,
            end,
            entry,
            name,
        });
        self.blocks.extend(inside);
    }

    /// @brief Gives the modules.
    ///
    /// @return The modules. The first one is the program.
    #[must_use]
    pub fn modules(&self) -> &[Module] {
        &self.modules
    }

    /// @brief Gives the blocks in the order of their first execution.
    ///
    /// @return Address and size of each one.
    pub fn blocks(&self) -> impl Iterator<Item = (u64, u64)> + '_ {
        self.blocks.iter().filter_map(|block| {
            let module = self.modules.get(usize::from(block.module))?;
            let address = module.start.saturating_add(block.offset.into());
            Some((address, block.size.into()))
        })
    }

    /// @brief Counts the blocks that were not kept.
    ///
    /// @return How many times there was no room for one.
    #[must_use]
    pub const fn dropped(&self) -> u64 {
        self.dropped
    }

    /// @brief Writes a drcov file.
    ///
    /// It is version 2, with a table of modules of version 2, as DynamoRIO 7.0
    /// wrote it: the distances are from the start of the module. In later
    /// versions they are from that of a segment, and the readers do not agree on
    /// how to go from one to the other.
    ///
    /// @return The file.
    #[must_use]
    pub fn to_drcov(&self) -> Vec<u8> {
        let mut head = String::from("DRCOV VERSION: 2\nDRCOV FLAVOR: drcov-64\n");
        // Writing to a String cannot fail.
        let _ = writeln!(
            head,
            "Module Table: version 2, count {}\nColumns: id, base, end, entry, path",
            self.modules.len()
        );
        for (index, module) in self.modules.iter().enumerate() {
            let Module {
                start,
                end,
                entry,
                name,
            } = module;
            let _ = writeln!(
                head,
                "{index:3}, {start:#018x}, {end:#018x}, {entry:#018x}, {name}"
            );
        }
        let _ = writeln!(head, "BB Table: {} bbs", self.blocks.len());
        let mut file = head.into_bytes();
        for block in &self.blocks {
            file.extend(block.offset.to_le_bytes());
            file.extend(block.size.to_le_bytes());
            file.extend(block.module.to_le_bytes());
        }
        file
    }
}
