/*
 * @file tests.rs
 * @brief Tests of the tracker against a model.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Tests of the tracker against a model.
//!
//! The model is made of two more address spaces that receive the same mappings
//! and the same writes. In one of them each byte is the number of its layer, and
//! in the other one whether it was executed. So what a page is, what a copy
//! inherits and which addresses lead to the same place is decided by the memory
//! itself, and not by a second version of the tracker.

// The crate denies these for what a sample can reach. A test has to panic.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use alloc::vec;
use alloc::vec::Vec;
use core::num::NonZeroU64;
use core::ops::ControlFlow;

use tailjump_core::machine::{Hooks, Write};
use tailjump_core::mem::{
    AddressSpace, Backing, Bounds, Limits, ObjectId, Overlap, PAGE_SIZE, PageId, PageRange, Paging,
    Permissions,
};

use super::{Tracker, Visit};
use crate::layer::Layer;
use crate::limits::AnalysisLimits;
use crate::shadow::{EXECUTED, LAYER, split};

/// @brief The addresses that the tests use: 24 pages.
const START: u64 = 0x40_0000;

/// @brief How many pages.
const PAGES: u64 = 24;

/// @brief Read, write and execute.
const RWX: Permissions = Permissions::READ
    .union(Permissions::WRITE)
    .union(Permissions::EXECUTE);

/// @brief The xorshift64 generator.
struct Random(u64);

impl Random {
    /// @brief A number below a limit.
    fn below(&mut self, limit: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % NonZeroU64::new(limit).expect("a limit")
    }
}

/// @brief An empty memory.
fn space() -> AddressSpace {
    let usable = PageRange::new(0x1_0000, 0x7fff_fffe_f000).expect("valid");
    let limits = Limits {
        pages: 1 << 12,
        mapping_size: 1 << 40,
        mappings: 1000,
        object_size: 1 << 20,
        objects: 100,
    };
    AddressSpace::new(
        Bounds::new(Paging::FourLevel, usable).expect("valid"),
        limits,
    )
}

/// @brief A number as a position.
fn position(value: u64) -> usize {
    usize::try_from(value).expect("small")
}

/// @brief The memory, the tracker, and what the tracker should say.
#[derive(Clone)]
struct Pair {
    /// @brief The memory that the tracker follows.
    real: AddressSpace,
    /// @brief The layer of each byte.
    layers: AddressSpace,
    /// @brief 1 in each byte that was executed since it was written.
    executed: AddressSpace,
    /// @brief The tracker.
    tracker: Tracker,
    /// @brief The layer of the last instruction.
    layer: u8,
    /// @brief The objects. They have the same name in the three memories.
    objects: Vec<ObjectId>,
    /// @brief Those that were made by the program.
    own: Vec<ObjectId>,
    /// @brief Instructions that took the short way.
    routine: u32,
}

impl Pair {
    /// @brief Nothing mapped, and a limit for the shadow.
    fn new(shadow_bytes: usize) -> Self {
        let limits = AnalysisLimits {
            shadow_bytes,
            layers: 40,
            ..AnalysisLimits::default()
        };
        let real = space();
        Self {
            tracker: Tracker::new(&real, &limits),
            real,
            layers: space(),
            executed: space(),
            layer: 0,
            objects: Vec::new(),
            own: Vec::new(),
            routine: 0,
        }
    }

    /// @brief The three memories.
    fn spaces(&mut self) -> [&mut AddressSpace; 3] {
        [&mut self.real, &mut self.layers, &mut self.executed]
    }

    /// @brief Maps a range in the three.
    fn map(&mut self, range: PageRange, backing: Backing) {
        for space in self.spaces() {
            space
                .map(range, RWX, backing, Overlap::Replace)
                .expect("it fits");
        }
        self.tracker.forget();
    }

    /// @brief Unmaps a range in the three.
    fn unmap(&mut self, range: PageRange) {
        for space in self.spaces() {
            space.unmap(range).expect("it fits");
        }
        self.tracker.forget();
    }

    /// @brief Makes an object of four pages. If it is a file, the current code
    /// is who brings its content.
    fn create(&mut self, file: bool) {
        let layer = if file { self.layer + 1 } else { 0 };
        let size = position(4 * PAGE_SIZE);
        let [real, layers, executed] = self.spaces();
        let object = real.create_object(&vec![0xaa; size]).expect("it fits");
        assert_eq!(
            layers.create_object(&vec![layer; size]).expect("it fits"),
            object
        );
        assert_eq!(
            executed.create_object(&vec![0; size]).expect("it fits"),
            object
        );
        if file {
            self.tracker.kernel_mapped(object);
        } else {
            self.own.push(object);
        }
        self.objects.push(object);
    }

    /// @brief Makes an object shorter, and as long as it was.
    fn cut(&mut self, object: ObjectId, from: u64) {
        for space in self.spaces() {
            for size in [from, 4 * PAGE_SIZE] {
                space.resize_object(object, size).expect("it fits");
            }
        }
        self.tracker.kernel_resized(object, from);
    }

    /// @brief Writes as the current code. It does nothing if it is not mapped.
    fn write(&mut self, address: u64, length: usize) {
        let mut spans = Vec::new();
        let written = self
            .real
            .write_with(address, &vec![0x90; length], |span| spans.push(span));
        if written.is_err() {
            return;
        }
        let event = Write {
            instruction: START,
            address,
            length: u8::try_from(length).expect("at most 16"),
            spans: [spans.first().copied(), spans.get(1).copied()],
        };
        if self.tracker.write(&event).is_break() {
            self.tracker.make_room(&self.real).expect("enough room");
        }
        let layer = self.layer + 1;
        self.layers
            .write(address, &vec![layer; length])
            .expect("mapped");
        self.executed
            .write(address, &vec![0; length])
            .expect("mapped");
    }

    /// @brief Executes an instruction. It does nothing if it is not mapped or is
    /// too deep.
    fn execute(&mut self, address: u64, length: usize) {
        let mut layers = vec![0; length];
        if self.layers.peek(address, &mut layers).is_err() {
            return;
        }
        let deepest = layers.iter().copied().max().expect("not empty");
        let (number, offset) = split(address);
        if self.tracker.is_routine(number, offset, length) {
            // The short way is only for what would change nothing.
            let mut executed = vec![0; length];
            self.executed.peek(address, &mut executed).expect("mapped");
            assert_eq!((deepest, &executed), (self.layer, &vec![1; length]));
            assert_eq!(self.tracker.visit(address, length), Visit::Done);
            self.routine += 1;
            return;
        }
        let mut visit = self.tracker.visit(address, length);
        if deepest > 40 {
            while let Visit::Unknown(unknown) = visit {
                self.tracker.resolve(&self.real, unknown).expect("room");
                visit = self.tracker.visit(address, length);
            }
            assert_eq!(visit, Visit::TooDeep);
            return;
        }
        loop {
            visit = match visit {
                Visit::Done => break,
                Visit::Unknown(unknown) => {
                    if self.tracker.resolve(&self.real, unknown).is_err() {
                        self.tracker.make_room(&self.real).expect("enough room");
                    }
                    self.tracker.visit(address, length)
                }
                Visit::Full => {
                    self.tracker.make_room(&self.real).expect("enough room");
                    self.tracker.visit(address, length)
                }
                Visit::Arrival(arrival) => {
                    assert_eq!((arrival.layer, arrival.from), (deepest, self.layer));
                    self.tracker.commit(address, length)
                }
                Visit::Returned | Visit::TooDeep => panic!("{visit:?}"),
            };
        }
        self.layer = deepest;
        for (address, layer) in (address..).zip(layers) {
            if layer == 0 {
                continue;
            }
            // Executing makes no private copy, so the mark goes to the page
            // that is there.
            let page = self.real.page_at(address).expect("mapped").page;
            if let PageId::Object { object, index } = page {
                let offset = index * PAGE_SIZE + address % PAGE_SIZE;
                self.executed
                    .write_object(object, offset, &[1])
                    .expect("it is there");
            } else {
                self.executed.write(address, &[1]).expect("mapped");
            }
        }
    }

    /// @brief Compares every byte.
    fn check(&self) {
        assert_eq!(self.tracker.layer, self.layer);
        for page in 0..PAGES {
            let page = START + page * PAGE_SIZE;
            let (mut layers, mut executed) = ([0; 4096], [0; 4096]);
            if self.layers.peek(page, &mut layers).is_err() {
                continue;
            }
            self.executed.peek(page, &mut executed).expect("the same");
            let version = self.real.page_at(page).expect("the same");
            let shadow = self.tracker.shadows.of(version.page);
            for offset in 0..4096 {
                let byte = shadow.map_or(0, |shadow| shadow.bytes[offset]);
                let known = shadow.is_some() || layers[offset] == 0;
                // A file that nobody touched has no shadow yet.
                if known {
                    assert_eq!(byte & LAYER, layers[offset], "{page:#x}+{offset:#x}");
                    assert_eq!(byte & EXECUTED != 0, executed[offset] != 0);
                } else {
                    assert_eq!(executed[offset], 0);
                }
            }
        }
    }

    /// @brief Does something at random.
    fn act(&mut self, random: &mut Random) {
        let address = START + random.below(PAGES * PAGE_SIZE);
        // Most accesses near the ends of the pages, where mistakes are.
        let near = (address & !0xfff) + 0xff8 + random.below(12);
        let address = if random.below(2) == 0 { address } else { near };
        match random.below(20) {
            0 | 1 => {
                let pages = random.below(4) + 1;
                let start = START + random.below(PAGES - pages) * PAGE_SIZE;
                let range = PageRange::new(start, pages * PAGE_SIZE).expect("valid");
                let backing = match (random.below(4), self.objects.len()) {
                    (0, _) | (_, 0) => Backing::Anonymous,
                    (kind, count) => {
                        let object = self.objects[position(random.below(count as u64))];
                        let offset = random.below(5 - pages) * PAGE_SIZE;
                        if kind == 1 {
                            Backing::Private { object, offset }
                        } else {
                            Backing::Shared { object, offset }
                        }
                    }
                };
                self.map(range, backing);
            }
            2 => {
                let range = PageRange::new(address & !0xfff, PAGE_SIZE).expect("valid");
                self.unmap(range);
            }
            3 if self.objects.len() < 12 => self.create(random.below(2) == 0),
            4 => {
                // It can be full of what is still in use.
                let _ = self.tracker.make_room(&self.real);
            }
            5 if !self.own.is_empty() => {
                let object = self.own[position(random.below(self.own.len() as u64))];
                self.cut(object, random.below(4 * PAGE_SIZE));
            }
            5..=11 => {
                let length = position(random.below(15) + 1);
                self.execute(address, length);
                // Many instructions are executed more than once.
                self.execute(address, length);
            }
            _ => self.write(address, position(random.below(16) + 1)),
        }
    }
}

#[test]
fn it_agrees_with_the_memory_whatever_happens() {
    let mut routine = 0;
    for seed in 1..=60 {
        let mut random = Random(0x9e37_79b9_7f4a_7c15_u64.wrapping_mul(seed));
        // One of every three has room for few pages, so it has to make more.
        let room = if seed % 3 == 0 { 1 << 20 } else { 1 << 24 };
        let mut pair = Pair::new(room);
        let range = PageRange::new(START, PAGES * PAGE_SIZE).expect("valid");
        pair.map(range, Backing::Anonymous);
        let mut saved = pair.clone();
        for step in 0..600 {
            pair.act(&mut random);
            if step % 20 == 0 {
                pair.check();
            }
            match random.below(60) {
                0 => saved = pair.clone(),
                1 => {
                    // Both histories go on, and give the same names to
                    // different pages.
                    core::mem::swap(&mut saved, &mut pair);
                    pair.check();
                }
                _ => {}
            }
        }
        pair.check();
        saved.check();
        routine += pair.routine;
    }
    assert!(routine > 100, "{routine}");
}

/// @brief Maps an object of four pages twice: at the start, and eight pages
/// after it as it is asked.
fn aliases(second: impl FnOnce(ObjectId) -> Backing) -> Pair {
    let mut pair = Pair::new(1 << 24);
    pair.create(false);
    let object = pair.objects[0];
    let shared = Backing::Shared { object, offset: 0 };
    let at = |page| PageRange::new(START + page * PAGE_SIZE, 4 * PAGE_SIZE).expect("valid");
    pair.map(at(0), shared);
    pair.map(at(8), second(object));
    pair
}

#[test]
fn what_is_written_through_one_address_is_generated_at_the_other() {
    let mut pair = aliases(|object| Backing::Shared { object, offset: 0 });
    let other = START + 8 * PAGE_SIZE;
    // Known as untracked before it is written.
    pair.execute(other + 0x10, 4);
    assert_eq!(pair.layer, 0);
    pair.write(START + 0x10, 4);
    pair.unmap(PageRange::new(START, 4 * PAGE_SIZE).expect("valid"));
    pair.execute(other + 0x10, 4);
    assert_eq!(pair.layer, 1);
    pair.check();
}

#[test]
fn a_private_copy_keeps_what_was_known_and_goes_its_own_way() {
    let mut pair = aliases(|object| Backing::Private { object, offset: 0 });
    let private = START + 8 * PAGE_SIZE;
    pair.write(START + 0x10, 4);
    // The copy is made here.
    pair.write(private + 0x20, 4);
    pair.write(START + 0x30, 4);
    let byte = |address| pair.tracker.byte(&pair.real, address) & LAYER;
    assert_eq!(
        [0x10, 0x20, 0x30].map(|offset| byte(private + offset)),
        [1, 1, 0]
    );
    assert_eq!(
        [0x10, 0x20, 0x30].map(|offset| byte(START + offset)),
        [1, 0, 1]
    );
    pair.check();
}

#[test]
fn what_the_kernel_writes_has_the_layer_after_the_one_of_the_caller() {
    let mut pair = aliases(|object| Backing::Shared { object, offset: 0 });
    pair.write(START, 8);
    pair.execute(START, 4);
    let address = START + PAGE_SIZE;
    let mut spans = Vec::new();
    pair.real
        .write_with(address, &[1; 100], |span| spans.push(span))
        .expect("mapped");
    pair.tracker
        .kernel_wrote(None, spans[0], START + 2)
        .expect("room");
    assert_eq!(pair.tracker.byte(&pair.real, address + 99) & LAYER, 2);
    assert_eq!(pair.tracker.byte(&pair.real, address + 100), 0);
    let through_the_other = address + 8 * PAGE_SIZE;
    assert_eq!(
        pair.tracker
            .writer(&pair.real, through_the_other, 2)
            .map(|writer| (writer.instruction, writer.epoch)),
        Some((START + 2, 0))
    );
}

#[test]
fn the_shadow_ends_and_the_write_is_recorded_when_there_is_room() {
    let mut pair = Pair::new(3 * (4096 + 256));
    let range = PageRange::new(START, PAGES * PAGE_SIZE).expect("valid");
    pair.map(range, Backing::Anonymous);
    for page in 0..3 {
        pair.write(START + page * PAGE_SIZE, 8);
    }
    let used = pair.tracker.shadow_bytes();
    let last = START + 3 * PAGE_SIZE;
    let mut spans = Vec::new();
    pair.real
        .write_with(last, &[1; 8], |span| spans.push(span))
        .expect("mapped");
    let event = Write {
        instruction: START,
        address: last,
        length: 8,
        spans: [Some(spans[0]), None],
    };
    assert!(matches!(pair.tracker.write(&event), ControlFlow::Break(_)));
    assert_eq!(pair.tracker.shadow_bytes(), used);
    assert!(pair.tracker.clone().make_room(&pair.real).is_err());
    let rest = PageRange::new(START, 3 * PAGE_SIZE).expect("valid");
    pair.real.unmap(rest).expect("it fits");
    pair.tracker.make_room(&pair.real).expect("three are gone");
    assert_eq!(pair.tracker.byte(&pair.real, last) & LAYER, 1);
}

#[test]
fn the_regions_of_a_layer_are_joined_and_limited() {
    let mut pair = Pair::new(1 << 24);
    let range = PageRange::new(START, 300 * PAGE_SIZE).expect("valid");
    pair.map(range, Backing::Anonymous);
    pair.write(START + 0xff8, 8);
    pair.write(START + 0x1000, 8);
    for page in 1..100 {
        pair.write(START + page * 3 * PAGE_SIZE, 1);
    }
    pair.execute(START + 0xffe, 4);
    let layers = pair.tracker.layers();
    assert_eq!(layers.len(), 2);
    let layer = &layers[1];
    assert_eq!((layer.layer, layer.written), (Layer(1), 115));
    assert_eq!((layer.executed, layer.frames), (4, 1));
    assert_eq!(layer.regions.len(), 64);
    let first = layer.regions[0];
    assert_eq!((first.start, first.end), (START + 0xff8, START + 0x1008));
    assert_eq!((first.bytes, first.executed), (16, 4));
}
