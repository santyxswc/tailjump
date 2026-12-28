/*
 * @file state.rs
 * @brief States to start from, made from bytes.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief States to start from, made from bytes.
//!
//! The module only names types of `tailjump-core`, so that the fuzz targets can
//! use it.

use tailjump_core::cpu::Cpu;
use tailjump_core::inst::{Gpr, Segment, Xmm};
use tailjump_core::mem::{
    AddressSpace, Backing, Bounds, Limits, Overlap, PAGE_SIZE, PageRange, PageVersion, Paging,
    Permissions,
};

/// @brief A page of code. Nothing follows it.
pub const CODE: u64 = 0x40_0000;

/// @brief The first of the pages of data. Nothing is before it.
pub const DATA: u64 = 0x50_0000;

/// @brief Read and write.
const RW: Permissions = Permissions::READ.union(Permissions::WRITE);

/// @brief The pages, with their permissions. The code can be changed, so that an
/// instruction can write over itself.
const PAGES: [(u64, Permissions); 5] = [
    (CODE, RW.union(Permissions::EXECUTE)),
    (DATA, RW),
    (DATA + PAGE_SIZE, RW),
    (DATA + 2 * PAGE_SIZE, Permissions::READ),
    (DATA + 3 * PAGE_SIZE, Permissions::NONE),
];

/// @brief A state to start from.
#[derive(Clone)]
pub struct State {
    /// @brief The processor.
    pub cpu: Cpu,
    /// @brief The memory.
    pub space: AddressSpace,
}

/// @brief Chooses a value that is often an address or a small number.
///
/// @param next Gives the next byte of the input.
///
/// @return The value.
fn value(next: &mut impl FnMut() -> u8) -> u64 {
    let kind = next();
    let small = u64::from(u16::from_le_bytes([next(), next()]));
    match kind % 8 {
        0 => u64::from_le_bytes(std::array::from_fn(|_| next())),
        1 => small & 0xff,
        2 => (small & 0xff).wrapping_neg(),
        // The edges between the pages.
        3 => DATA + PAGE_SIZE * (small >> 8 & 7) - 16 + (small & 31),
        // The end of the canonical addresses.
        4 => (1 << 47) - 16 + (small & 31),
        5 => CODE + small % PAGE_SIZE,
        _ => DATA + small % (4 * PAGE_SIZE),
    }
}

impl State {
    /// @brief Makes a state from bytes.
    ///
    /// @param next Gives the next byte of the input.
    ///
    /// @param code Bytes to execute, at most a page. They are at the end of their
    /// page if the input says so.
    ///
    /// @return The state.
    pub fn new(next: &mut impl FnMut() -> u8, code: &[u8]) -> Self {
        let mut cpu = Cpu::new();
        for gpr in Gpr::ALL {
            cpu.set_gpr(gpr, value(next));
        }
        cpu.set_rflags(u64::from(u16::from_le_bytes([next(), next()])));
        for segment in [Segment::Fs, Segment::Gs] {
            cpu.set_segment_base(segment, value(next));
        }

        let place = next();
        let usable = PageRange::new(0x1_0000, 0x7fff_fffe_f000).expect("a valid range");
        let limits = Limits {
            // Sometimes there is no memory for a page more.
            pages: if place & 2 == 0 { 100 } else { 3 },
            mapping_size: 1 << 20,
            mappings: 10,
            object_size: 0,
            objects: 0,
        };
        let bounds = Bounds::new(Paging::FourLevel, usable).expect("a valid range");
        let mut space = AddressSpace::new(bounds, limits);
        for (page, permissions) in PAGES {
            let range = PageRange::new(page, PAGE_SIZE).expect("a valid range");
            space
                .map(range, permissions, Backing::Anonymous, Overlap::Refuse)
                .expect("the pages are apart");
        }
        let start = if place & 1 == 0 {
            CODE
        } else {
            CODE + PAGE_SIZE - code.len() as u64
        };
        space.write(start, code).expect("the page is writable");
        let pattern: [u8; 16] = std::array::from_fn(|_| next());
        space
            .write(DATA + PAGE_SIZE - 8, &pattern[..8])
            .expect("the page is writable");
        cpu.set_rip(start);
        // They are last, so that an input from before they existed has the same
        // meaning.
        for xmm in (0..16).filter_map(Xmm::new) {
            cpu.set_xmm(xmm, u128::from_le_bytes(std::array::from_fn(|_| next())));
        }
        // Any rounding and any masks, and the initial ones without more input.
        let changed = u32::from(u16::from_le_bytes([next(), next()]));
        cpu.set_mxcsr(Cpu::INITIAL_MXCSR ^ changed);
        Self { cpu, space }
    }

    /// @brief Everything that a program could notice in memory.
    ///
    /// @return The content of each page, and its identity and generation.
    pub fn memory(&self) -> Vec<(Vec<u8>, PageVersion)> {
        PAGES
            .iter()
            .map(|(page, _)| {
                let mut bytes = vec![0; 4096];
                self.space.peek(*page, &mut bytes).expect("it is mapped");
                (bytes, self.space.page_at(*page).expect("it is mapped"))
            })
            .collect()
    }
}
