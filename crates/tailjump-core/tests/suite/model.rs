/*
 * @file model.rs
 * @brief Random operations on the address space and on a reference model.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Random operations on the address space and on a reference model.
//!
//! After every operation the results have to be the same, and every few
//! operations the whole content. A failure prints the seed and the step.

mod reference;

use std::collections::BTreeMap;
use std::fmt::Debug;

use tailjump_core::cpu::Cpu;
use tailjump_core::exec::{Exception, Protection, Step, StepError, execute};
use tailjump_core::inst::{Gpr, Inst, Mem, Mnemonic, Operand, Reg, Width};
use tailjump_core::mem::{
    Access, AddressSpace, Backing, Bounds, Fault, FaultKind, Limit, Limits, MapError, ObjectError,
    ObjectId, Overlap, PageRange, Paging, Permissions, ProtectError, Search, WriteError,
};

use crate::random::Random;
use crate::support::PAGE;
use reference::{FIRST, OBJECT_PAGES, Reference, SIZE, WINDOW};

/// @brief Operations for each seed.
const STEPS: usize = 2000;

/// @brief Seeds for each set of limits.
const SEEDS: u64 = 50;

/// @brief Operations between two comparisons of everything.
const COMPARE_EVERY: usize = 8;

/// @brief Largest mapping, in pages.
const MAPPING_PAGES: usize = 12;

/// @brief Snapshots kept at once.
const SNAPSHOTS: usize = 3;

/// @brief Prints where a run was if the test fails.
struct Position {
    /// @brief The seed.
    seed: u64,
    /// @brief The step.
    step: usize,
}

impl Drop for Position {
    /// @brief Prints the position while the thread panics.
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("model test: seed {}, step {}", self.seed, self.step);
        }
    }
}

/// @brief How often each operation gave each result.
type Tally = BTreeMap<String, usize>;

/// @brief The two models and what the operations need.
struct Run<'a> {
    /// @brief What is tested.
    space: AddressSpace,
    /// @brief What it is compared with.
    reference: Reference,
    /// @brief Earlier states of both.
    snapshots: Vec<(AddressSpace, Reference)>,
    /// @brief Names that have been given, valid or not.
    names: Vec<ObjectId>,
    /// @brief Where the choices come from.
    random: Random,
    /// @brief Counts the results.
    tally: &'a mut Tally,
}

impl Run<'_> {
    /// @brief Counts a result, by the names of its variants.
    ///
    /// @param operation Name of the operation.
    ///
    /// @param result Its result.
    fn count(&mut self, operation: &str, result: &impl Debug) {
        let text = format!("{result:?}");
        let name: String = text
            .split(|c: char| !c.is_ascii_alphabetic())
            .filter(|word| word.starts_with(char::is_uppercase))
            .filter(|word| !["ObjectId", "Fault"].contains(word))
            .collect::<Vec<_>>()
            .join(" ");
        *self
            .tally
            .entry(format!("{operation}: {name}"))
            .or_default() += 1;
    }

    /// @brief Some pages of the window. A few ranges go out of it.
    ///
    /// @return The count.
    fn pages(&mut self) -> std::ops::Range<usize> {
        let start = self.random.below(WINDOW);
        let count = 1 + self.random.below(8);
        if self.random.below(16) == 0 {
            return start..start + count + 8;
        }
        start..(start + count).min(WINDOW)
    }

    /// @brief The addresses of some pages.
    ///
    /// @param pages Numbers of the pages.
    ///
    /// @return The range.
    fn range(pages: &std::ops::Range<usize>) -> PageRange {
        let start = FIRST + pages.start as u64 * PAGE;
        PageRange::new(start, pages.len() as u64 * PAGE).expect("it is not empty")
    }

    /// @brief Any set of permissions, most often with all but one.
    ///
    /// @return The permissions.
    fn permissions(&mut self) -> Permissions {
        let mut permissions = Permissions::NONE;
        for one in [Permissions::READ, Permissions::WRITE, Permissions::EXECUTE] {
            if self.random.below(4) != 0 {
                permissions = permissions | one;
            }
        }
        permissions
    }

    /// @brief A name, most often one that is valid.
    ///
    /// @return `None` if there is none.
    fn name(&mut self) -> Option<ObjectId> {
        let any = self.random.below(8) == 0;
        let names = self.names.iter().copied();
        let names: Vec<ObjectId> = names
            .filter(|name| any || self.reference.size(*name).is_some())
            .collect();
        (!names.is_empty()).then(|| self.random.pick(&names))
    }

    /// @brief An address near the window and a length, short most often.
    ///
    /// @return The address and the length.
    fn access(&mut self) -> (u64, usize) {
        let page = self.random.below(WINDOW + 2) as u64;
        let edge = [0, 1, 7, 2048, 4088, 4095];
        let address = FIRST - PAGE + page * PAGE + self.random.pick(&edge);
        let length = match self.random.below(8) {
            0 => self.random.below(3 * SIZE),
            1 => 0,
            _ => 1 + self.random.below(16),
        };
        (address, length)
    }

    /// @brief Bytes to write. They are not zero, so that they can be told from
    /// memory that was not written.
    ///
    /// @param length Number of bytes.
    ///
    /// @return The bytes.
    fn bytes(&mut self, length: usize) -> Vec<u8> {
        (0..length)
            .map(|_| self.random.below(255).to_le_bytes()[0] + 1)
            .collect()
    }

    /// @brief Checks that a refusal for lack of pages was not gratuitous.
    ///
    /// @param needed Upper bound of the pages that the operation needed.
    fn exhausted(&self, needed: usize) {
        let limit = self.space.limits().pages;
        let used = self.space.pages_in_use();
        assert!(used + needed > limit, "{used} + {needed} pages fit");
    }

    /// @brief Maps something.
    fn map(&mut self) {
        let pages = self.pages();
        let permissions = self.permissions();
        let offset = self.random.below(OBJECT_PAGES + 1) as u64 * PAGE;
        let backing = match (self.random.below(3), self.name()) {
            (1, Some(object)) => Backing::Private { object, offset },
            (2, Some(object)) => Backing::Shared { object, offset },
            _ => Backing::Anonymous,
        };
        let overlap = self
            .random
            .pick(&[Overlap::Refuse, Overlap::Replace, Overlap::Replace]);
        let object = backing.object().map(|(object, _)| object);
        let after = self.reference.mappings_after(pages.clone(), |step, _| {
            let distance = step as u64 * PAGE;
            let backing = match backing {
                Backing::Anonymous => backing,
                Backing::Private { object, offset } => Backing::Private {
                    object,
                    offset: offset + distance,
                },
                Backing::Shared { object, offset } => Backing::Shared {
                    object,
                    offset: offset + distance,
                },
            };
            Some((permissions, backing))
        });
        let expected = if pages.end > WINDOW {
            Err(MapError::OutOfBounds)
        } else if pages.len() > MAPPING_PAGES {
            Err(MapError::Limit(Limit::MappingSize))
        } else if let Some(object) = object.filter(|id| self.reference.size(*id).is_none()) {
            Err(MapError::UnknownObject(object))
        } else if let Some(page) = self.reference.first(pages.clone(), true)
            && overlap == Overlap::Refuse
        {
            let address = FIRST + page as u64 * PAGE;
            Err(MapError::Occupied { address })
        } else if after > self.space.limits().mappings {
            Err(MapError::Limit(Limit::Mappings))
        } else {
            Ok(())
        };
        let range = Self::range(&pages);
        let result = self.space.map(range, permissions, backing, overlap);
        assert_eq!(result, expected);
        if result.is_ok() {
            self.reference.map(pages, permissions, backing);
        }
        self.count("map", &result);
    }

    /// @brief Unmaps something.
    fn unmap(&mut self) {
        let pages = self.pages();
        let after = self.reference.mappings_after(pages.clone(), |_, _| None);
        let expected = if after > self.space.limits().mappings {
            Err(Limit::Mappings)
        } else {
            Ok(())
        };
        let result = self.space.unmap(Self::range(&pages));
        assert_eq!(result, expected);
        if result.is_ok() {
            self.reference.unmap(pages);
        }
        self.count("unmap", &result);
    }

    /// @brief Changes permissions.
    fn protect(&mut self) {
        let pages = self.pages();
        let permissions = self.permissions();
        let after = self.reference.mappings_after(pages.clone(), |_, page| {
            page.map(|(_, backing)| (permissions, backing))
        });
        let expected = if let Some(page) = self.reference.first(pages.clone(), false) {
            let address = FIRST + page as u64 * PAGE;
            Err(ProtectError::Unmapped { address })
        } else if after > self.space.limits().mappings {
            Err(ProtectError::Limit(Limit::Mappings))
        } else {
            Ok(())
        };
        let result = self.space.protect(Self::range(&pages), permissions);
        assert_eq!(result, expected);
        if result.is_ok() {
            self.reference.protect(pages, permissions);
        }
        self.count("protect", &result);
    }

    /// @brief Looks for a free range.
    fn find_free(&mut self) {
        let window = self.pages();
        let size = 1 + self.random.below(4);
        let search = self.random.pick(&[Search::TopDown, Search::BottomUp]);
        let end = window.end.min(WINDOW);
        let mut starts = (window.start..end)
            .filter(|start| start + size <= end)
            .filter(|start| self.reference.first(*start..start + size, true).is_none());
        let start = match search {
            Search::TopDown => starts.next_back(),
            Search::BottomUp => starts.next(),
        };
        let result = self
            .space
            .find_free(size as u64 * PAGE, Self::range(&window), search);
        assert_eq!(
            result,
            start.map(|start| Self::range(&(start..start + size)))
        );
        self.count("find", &result);
    }

    /// @brief Reads, with or without permissions.
    fn read(&mut self) {
        let (address, length) = self.access();
        let access = self
            .random
            .pick(&[Some(Access::Read), Some(Access::Execute), None]);
        let mut buffer = vec![0xee; length];
        let result = match access {
            Some(Access::Read) => self.space.read(address, &mut buffer),
            None => self.space.peek(address, &mut buffer),
            Some(_) => self.space.fetch(address, &mut buffer),
        };
        assert_eq!(result.err(), self.reference.fault(address, length, access));
        if result.is_ok() {
            assert_eq!(buffer, self.reference.read(address, length));
        } else {
            assert!(buffer.iter().all(|byte| *byte == 0xee), "it was touched");
        }
        if let Some(access) = access {
            let prefix = self.space.accessible_prefix(address, length as u64, access);
            let expected = self
                .reference
                .first_fault(address, length, Some(access))
                .map_or(length as u64, |fault| fault.address - address);
            assert_eq!(prefix, expected);
        }
        self.count("read", &result);
    }

    /// @brief Reads as an instruction does, which first looks for the page among
    /// those that were just used.
    fn load(&mut self) {
        let (address, _) = self.access();
        let width = self.random.pick(&Width::ALL);
        let length = usize::from(width.bytes());
        let operands = [
            Operand::Reg(Reg::new(Gpr::Rax, width)),
            Operand::Mem(Mem::absolute(address, width)),
        ];
        let inst = Inst::new(Mnemonic::Mov, width, 1, &operands).expect("it has two operands");
        let mut cpu = Cpu::new();
        let result = execute(&mut cpu, &mut self.space, &inst);
        let fault = self.reference.fault(address, length, Some(Access::Read));
        if fault.is_none() {
            let mut expected = self.reference.read(address, length);
            expected.resize(8, 0);
            assert_eq!(result, Ok(Step::Finished));
            assert_eq!(cpu.gpr(Gpr::Rax).to_le_bytes(), expected[..]);
        } else {
            let found = match result {
                Err(StepError::Exception(Exception::PageFault(fault))) => Some(fault),
                Err(StepError::Exception(Exception::GeneralProtection(
                    Protection::NonCanonical { address },
                ))) => Some(Fault {
                    address,
                    kind: FaultKind::NonCanonical,
                }),
                _ => None,
            };
            assert_eq!(found, fault, "{result:?}");
        }
        self.count("load", &fault);
    }

    /// @brief Writes.
    fn write(&mut self) {
        let (address, length) = self.access();
        let bytes = self.bytes(length);
        let mut covered = 0;
        let mut last = None;
        let result = self.space.write_with(address, &bytes, |span| {
            covered += span.length;
            last = Some(span.version);
        });
        let fault = self.reference.fault(address, length, Some(Access::Write));
        match (result, fault) {
            (Ok(()), None) => {
                self.reference.write(address, &bytes);
                assert_eq!(covered, length);
                if let Some(version) = last {
                    let end = address + length as u64 - 1;
                    assert_eq!(self.space.page_at(end), Ok(version));
                }
            }
            (Err(WriteError::Limit(Limit::Pages)), None) => {
                self.exhausted(length.div_ceil(SIZE) + 1);
                assert_eq!(covered, 0);
            }
            (result, fault) => {
                assert_eq!(result.err(), fault.map(WriteError::Fault));
                assert_eq!(covered, 0);
            }
        }
        self.count("write", &result);
    }

    /// @brief Creates an object.
    fn create(&mut self) {
        let length = self.random.below(OBJECT_PAGES * SIZE + 2);
        let length = self.random.pick(&[0, 10, 5000, length]);
        let bytes = self.bytes(length);
        let result = self.space.create_object(&bytes);
        match result {
            Ok(name) => {
                self.reference.create(name, &bytes);
                self.names.push(name);
            }
            Err(ObjectError::Limit(Limit::Objects)) => {
                assert_eq!(self.reference.objects(), self.space.limits().objects);
            }
            Err(ObjectError::Limit(Limit::ObjectSize)) => {
                assert!(length > OBJECT_PAGES * SIZE);
            }
            Err(error) => {
                assert_eq!(error, ObjectError::Limit(Limit::Pages));
                self.exhausted(length.div_ceil(SIZE));
            }
        }
        self.count("create", &result);
    }

    /// @brief Holds an object once more or once less.
    fn hold(&mut self) {
        let Some(name) = self.name() else { return };
        let retain = self.random.below(3) == 0;
        let result = if retain {
            self.space.retain_object(name)
        } else {
            self.space.release_object(name)
        };
        if self.reference.size(name).is_none() {
            assert_eq!(result, Err(ObjectError::Unknown(name)));
        } else {
            let holds = self.reference.holds(name);
            let after = if retain {
                Some(holds + 1)
            } else {
                holds.checked_sub(1)
            };
            assert_eq!(result, after.map(|_| ()).ok_or(ObjectError::NotHeld(name)));
            if let Some(after) = after {
                self.reference.hold(name, after);
            }
        }
        self.count("hold", &result);
    }

    /// @brief Resizes, writes or reads an object.
    fn object(&mut self) {
        let Some(name) = self.name() else { return };
        let offset = self.random.below(OBJECT_PAGES * SIZE + 9);
        let exists = self.reference.size(name).is_some();
        let kind = self.random.below(3);
        let result = if kind == 0 {
            self.space.resize_object(name, offset as u64)
        } else if kind == 1 {
            let length = self.random.pick(&[0, 1, 9, 5000]);
            let bytes = self.bytes(length);
            let result = self.space.write_object(name, offset as u64, &bytes);
            if result.is_ok() {
                self.reference.write_object(name, offset, &bytes);
            }
            let end = offset + length;
            if exists && length > 0 && end > OBJECT_PAGES * SIZE {
                assert_eq!(result, Err(ObjectError::Limit(Limit::ObjectSize)));
            }
            result
        } else {
            let mut buffer = vec![0; 5000];
            let result = self.space.read_object(name, offset as u64, &mut buffer);
            if let Ok(length) = result {
                let expected = self.reference.read_object(name, offset, 5000);
                assert_eq!(length, expected.len());
                assert!(buffer[..length] == expected, "content of the object");
            }
            result.map(|_| ())
        };
        match result {
            Ok(()) if kind == 0 => self.reference.resize(name, offset),
            Ok(()) => assert!(exists),
            Err(ObjectError::Limit(Limit::Pages)) => self.exhausted(3),
            Err(ObjectError::Limit(limit)) => {
                assert_eq!(limit, Limit::ObjectSize);
                assert!(offset + 5000 > OBJECT_PAGES * SIZE);
            }
            Err(error) => {
                assert_eq!(error, ObjectError::Unknown(name));
                assert!(!exists);
            }
        }
        let operation = ["resize", "write object", "read object"][kind];
        self.count(operation, &result);
    }

    /// @brief Takes a snapshot, goes back to one, or continues from one and
    /// keeps the current state as another.
    fn snapshot(&mut self) {
        let choice = self.random.below(3);
        if choice == 0 || self.snapshots.is_empty() {
            let used = self.space.pages_in_use();
            if self.snapshots.len() == SNAPSHOTS {
                self.snapshots.remove(0);
            }
            self.snapshots
                .push((self.space.clone(), self.reference.clone()));
            assert!(self.space.pages_in_use() <= used, "a page was copied");
            self.count("snapshot", &"Taken");
            return;
        }
        let at = self.random.below(self.snapshots.len());
        if choice == 1 {
            let (space, reference) = &self.snapshots[at];
            self.space = space.clone();
            self.reference = reference.clone();
        } else {
            let (space, reference) = &mut self.snapshots[at];
            std::mem::swap(&mut self.space, space);
            std::mem::swap(&mut self.reference, reference);
        }
        self.compare();
        let name = ["", "Restored", "Exchanged"][choice];
        self.tally
            .entry(format!("snapshot: {name}"))
            .and_modify(|count| *count += 1)
            .or_insert(1);
    }

    /// @brief Compares everything.
    fn compare(&mut self) {
        self.reference.compare(&self.space);
        let used = self.space.pages_in_use();
        let own = self.reference.pages();
        assert!(used <= self.space.limits().pages, "{used} pages");
        assert!(own <= used, "{own} pages exist and {used} are counted");
        if self.snapshots.is_empty() {
            assert_eq!(own, used);
        }
    }

    /// @brief Does one operation.
    fn step(&mut self) {
        match self.random.below(50) {
            0..6 => self.map(),
            6 => self.unmap(),
            7..10 => self.protect(),
            10..12 => self.find_free(),
            12..18 => self.read(),
            18..29 => self.write(),
            29..31 => self.create(),
            31..33 => self.hold(),
            33..38 => self.object(),
            38..48 => self.load(),
            _ => self.snapshot(),
        }
    }
}

/// @brief Runs all the seeds with some limits.
///
/// @param limits The limits.
///
/// @return How often each result was seen.
fn run(limits: Limits) -> Tally {
    let mut tally = Tally::new();
    for seed in 1..=SEEDS {
        let mut position = Position { seed, step: 0 };
        let usable = PageRange::new(FIRST, WINDOW as u64 * PAGE).expect("a valid range");
        let bounds = Bounds::new(Paging::FourLevel, usable).expect("valid bounds");
        let mut run = Run {
            space: AddressSpace::new(bounds, limits),
            reference: Reference::new(),
            snapshots: Vec::new(),
            names: Vec::new(),
            random: Random::new(seed),
            tally: &mut tally,
        };
        for step in 0..STEPS {
            position.step = step;
            run.step();
            if step % COMPARE_EVERY == 0 {
                run.compare();
            }
        }
        // Each snapshot is still what it was, whatever happened since. Without
        // them the count of pages is exact.
        run.compare();
        while let Some((space, reference)) = run.snapshots.pop() {
            run.space = space;
            run.reference = reference;
            run.compare();
        }
    }
    tally
}

/// @brief Checks that each of some results was seen often enough.
///
/// @param tally The counts.
///
/// @param results The results.
fn seen(tally: &Tally, results: &[&str]) {
    for result in results {
        let count = tally.get(*result).copied().unwrap_or(0);
        assert!(count >= 20, "{result} was seen {count} times: {tally:#?}");
    }
}

/// @brief Results that do not depend on the limits.
const ALWAYS: [&str; 28] = [
    "map: Ok",
    "map: Err OutOfBounds",
    "map: Err UnknownObject",
    "map: Err Occupied",
    "map: Err Limit MappingSize",
    "unmap: Ok",
    "protect: Ok",
    "protect: Err Unmapped",
    "find: Some PageRange",
    "find: None",
    "read: Ok",
    "read: Err NonCanonical",
    "read: Err Unmapped",
    "read: Err Protection Read",
    "read: Err Protection Execute",
    "read: Err BeyondObject",
    "load: None",
    "load: Some Unmapped",
    "load: Some Protection Read",
    "load: Some BeyondObject",
    "write: Ok",
    "write: Err Protection Write",
    "write: Err BeyondObject",
    "hold: Err NotHeld",
    "resize: Ok",
    "write object: Ok",
    "snapshot: Restored",
    "snapshot: Exchanged",
];

#[test]
fn random_operations_agree_with_the_reference() {
    let tally = run(Limits {
        pages: 1000,
        mapping_size: MAPPING_PAGES as u64 * PAGE,
        mappings: WINDOW,
        object_size: (OBJECT_PAGES * SIZE) as u64,
        objects: 8,
    });
    seen(&tally, &ALWAYS);
    assert!(!tally.keys().any(|result| result.ends_with("Limit Pages")));
}

#[test]
fn random_operations_agree_when_the_limits_are_exhausted() {
    let tally = run(Limits {
        pages: 24,
        mapping_size: MAPPING_PAGES as u64 * PAGE,
        mappings: 7,
        object_size: (OBJECT_PAGES * SIZE) as u64,
        objects: 4,
    });
    seen(&tally, &ALWAYS);
    seen(
        &tally,
        &[
            "map: Err Limit Mappings",
            "unmap: Err Mappings",
            "protect: Err Limit Mappings",
            "write: Err Limit Pages",
            "create: Err Limit Pages",
            "create: Err Limit Objects",
            "write object: Err Limit Pages",
            "write object: Err Limit ObjectSize",
            "resize: Err Limit Pages",
        ],
    );
}
