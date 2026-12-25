/*
 * @file reference.rs
 * @brief A memory model that is too simple to be wrong in the same way.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief A memory model that is too simple to be wrong in the same way.
//!
//! Every page and every object is a flat array of bytes, and everything is
//! decided byte by byte or page by page.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use tailjump_core::mem::{
    Access, AddressSpace, Backing, Fault, FaultKind, Mapping, ObjectId, PageId, PageRange,
    Permissions,
};

use crate::support::{HOLE, PAGE};

/// @brief Number of usable pages. They are the last ones of the lower half.
pub const WINDOW: usize = 24;

/// @brief First usable address.
pub const FIRST: u64 = HOLE - WINDOW as u64 * PAGE;

/// @brief Maximum size of an object, in pages.
pub const OBJECT_PAGES: usize = 6;

/// @brief Size of a page, as an index.
pub const SIZE: usize = 4096;

/// @brief An object.
#[derive(Clone)]
struct Object {
    /// @brief The content, and what is after its end.
    bytes: Vec<u8>,
    /// @brief Size in bytes.
    size: usize,
    /// @brief How many times it is held.
    holds: usize,
    /// @brief Which pages have been written.
    written: [bool; OBJECT_PAGES],
}

/// @brief A page of the address space.
#[derive(Clone)]
struct Page {
    /// @brief Its permissions.
    permissions: Permissions,
    /// @brief Its backing, with the offset of this page.
    backing: Backing,
    /// @brief Its own content, with a number that no other copy has.
    copy: Option<(usize, Vec<u8>)>,
}

/// @brief What makes two pages the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Key {
    /// @brief Memory that was never written.
    Zero,
    /// @brief A page of an object.
    Object(ObjectId, usize),
    /// @brief A copy.
    Copy(usize),
}

/// @brief The state of the reference.
#[derive(Clone)]
pub struct Reference {
    /// @brief The objects.
    objects: BTreeMap<ObjectId, Object>,
    /// @brief The pages of the window.
    table: Vec<Option<Page>>,
    /// @brief Number of the next copy.
    next_copy: usize,
    /// @brief What each identity has been used for.
    identities: HashMap<PageId, Key>,
    /// @brief The identity of each page, and its last generation and content.
    versions: HashMap<Key, (PageId, u64, Rc<[u8]>)>,
}

/// @brief Converts a number of 64 bits to an index.
///
/// @param number The number.
///
/// @return The index.
fn index(number: u64) -> usize {
    usize::try_from(number).expect("the test uses small numbers")
}

/// @brief Moves a backing some pages further.
///
/// @param backing The backing of the first page.
///
/// @param pages How many.
///
/// @return The backing of that page.
fn moved(backing: Backing, pages: usize) -> Backing {
    let distance = pages as u64 * PAGE;
    match backing {
        Backing::Anonymous => Backing::Anonymous,
        Backing::Private { object, offset } => Backing::Private {
            object,
            offset: offset + distance,
        },
        Backing::Shared { object, offset } => Backing::Shared {
            object,
            offset: offset + distance,
        },
    }
}

/// @brief Joins the pages that continue each other.
///
/// @param pages The table.
///
/// @return The mappings in order.
fn runs(pages: &[Option<(Permissions, Backing)>]) -> Vec<Mapping> {
    let mut runs: Vec<Mapping> = Vec::new();
    for (number, page) in pages.iter().enumerate() {
        let Some((permissions, backing)) = *page else {
            continue;
        };
        let start = FIRST + number as u64 * PAGE;
        if let Some(last) = runs.last_mut()
            && last.range.end() == start
            && last.permissions == permissions
            && moved(last.backing, index(last.range.size() / PAGE)) == backing
        {
            last.range = PageRange::new(last.range.start(), last.range.size() + PAGE)
                .expect("it is in the window");
        } else {
            runs.push(Mapping {
                range: PageRange::new(start, PAGE).expect("it is in the window"),
                permissions,
                backing,
            });
        }
    }
    runs
}

impl Reference {
    /// @brief An empty address space.
    ///
    /// @return The model.
    pub fn new() -> Self {
        Self {
            objects: BTreeMap::new(),
            table: vec![None; WINDOW],
            next_copy: 0,
            identities: HashMap::new(),
            versions: HashMap::new(),
        }
    }

    /// @brief The page of an address, if it is in the window and mapped.
    ///
    /// @param address The address.
    ///
    /// @return The page.
    fn page(&self, address: u64) -> Option<&Page> {
        let number = address.checked_sub(FIRST)? / PAGE;
        self.table.get(index(number))?.as_ref()
    }

    /// @brief The fault of one byte.
    ///
    /// @param address Its address.
    ///
    /// @param access The permission to check, if any.
    ///
    /// @return `None` if it can be accessed.
    fn fault_at(&self, address: u64, access: Option<Access>) -> Option<FaultKind> {
        let Some(page) = self.page(address) else {
            return Some(FaultKind::Unmapped);
        };
        if let Some(access) = access
            && !page.permissions.allow(access)
        {
            return Some(FaultKind::Protection { access });
        }
        let (object, offset) = page.backing.object()?;
        let pages = self.objects[&object].size.div_ceil(SIZE);
        (index(offset) / SIZE >= pages).then_some(FaultKind::BeyondObject)
    }

    /// @brief The fault of an access.
    ///
    /// @param address Address of the first byte.
    ///
    /// @param length Number of bytes.
    ///
    /// @param access The permission to check, if any.
    ///
    /// @return `None` if every byte can be accessed.
    pub fn fault(&self, address: u64, length: usize, access: Option<Access>) -> Option<Fault> {
        let end = address + length as u64;
        if end > HOLE && length > 0 {
            let address = address.max(HOLE);
            let kind = FaultKind::NonCanonical;
            return Some(Fault { address, kind });
        }
        self.first_fault(address, length, access)
    }

    /// @brief The first byte with a fault, in the order of the addresses.
    ///
    /// @param address Address of the first byte.
    ///
    /// @param length Number of bytes.
    ///
    /// @param access The permission to check, if any.
    ///
    /// @return `None` if every byte can be accessed.
    pub fn first_fault(
        &self,
        address: u64,
        length: usize,
        access: Option<Access>,
    ) -> Option<Fault> {
        // All the bytes of a page have the same fault.
        let end = address + length as u64;
        let next = |address: &u64| Some((address / PAGE + 1) * PAGE);
        std::iter::successors(Some(address), next)
            .take_while(|address| *address < end)
            .find_map(|address| {
                let kind = self.fault_at(address, access)?;
                Some(Fault { address, kind })
            })
    }

    /// @brief The content of a page that does not fault.
    ///
    /// @param page The page.
    ///
    /// @return What the page is, and its bytes.
    fn content(&self, page: &Page) -> (Key, Vec<u8>) {
        if let Some((number, bytes)) = &page.copy {
            return (Key::Copy(*number), bytes.clone());
        }
        page.backing
            .object()
            .map_or((Key::Zero, vec![0; SIZE]), |(object, offset)| {
                let start = index(offset);
                let bytes = self.objects[&object].bytes[start..start + SIZE].to_vec();
                (Key::Object(object, start / SIZE), bytes)
            })
    }

    /// @brief Reads bytes that do not fault.
    ///
    /// @param address Address of the first byte.
    ///
    /// @param length Number of bytes.
    ///
    /// @return The bytes.
    pub fn read(&self, address: u64, length: usize) -> Vec<u8> {
        let mut bytes = Vec::new();
        while bytes.len() < length {
            let address = address + bytes.len() as u64;
            let page = self.page(address).expect("it was checked");
            let offset = index(address % PAGE);
            bytes.extend_from_slice(&self.content(page).1[offset..]);
        }
        bytes.truncate(length);
        bytes
    }

    /// @brief Writes bytes that do not fault.
    ///
    /// @param address Address of the first byte.
    ///
    /// @param bytes The bytes.
    pub fn write(&mut self, address: u64, bytes: &[u8]) {
        for (address, byte) in (address..).zip(bytes) {
            let number = index((address - FIRST) / PAGE);
            let offset = index(address % PAGE);
            let page = self.table[number].as_ref().expect("it was checked");
            if let Backing::Shared {
                object,
                offset: start,
            } = page.backing
            {
                let object = self.objects.get_mut(&object).expect("it is mapped");
                object.bytes[index(start) + offset] = *byte;
                object.written[index(start) / SIZE] = true;
                continue;
            }
            if page.copy.is_none() {
                let content = self.content(page).1;
                let page = self.table[number].as_mut().expect("it was checked");
                page.copy = Some((self.next_copy, content));
                self.next_copy += 1;
            }
            let page = self.table[number].as_mut().expect("it was checked");
            page.copy.as_mut().expect("it was just made").1[offset] = *byte;
        }
    }

    /// @brief The first page of a range that is mapped, or that is not.
    ///
    /// @param pages Numbers of the pages.
    ///
    /// @param mapped Whether to look for a page that is mapped.
    ///
    /// @return `None` if there is no such page.
    pub fn first(&self, pages: std::ops::Range<usize>, mapped: bool) -> Option<usize> {
        pages
            .into_iter()
            .find(|page| self.table.get(*page).is_some_and(Option::is_some) == mapped)
    }

    /// @brief How many mappings there would be after a change.
    ///
    /// @param pages Numbers of the pages.
    ///
    /// @param change Gives the new state of a page from its position in the range and its old state.
    ///
    /// @return The count.
    pub fn mappings_after(
        &self,
        pages: std::ops::Range<usize>,
        change: impl Fn(usize, Option<(Permissions, Backing)>) -> Option<(Permissions, Backing)>,
    ) -> usize {
        let mut plan = self.plan();
        for (step, page) in pages.enumerate() {
            if let Some(entry) = plan.get_mut(page) {
                *entry = change(step, *entry);
            }
        }
        runs(&plan).len()
    }

    /// @brief The table without the content.
    ///
    /// @return Permissions and backing of each page.
    fn plan(&self) -> Vec<Option<(Permissions, Backing)>> {
        self.table
            .iter()
            .map(|page| page.as_ref().map(|page| (page.permissions, page.backing)))
            .collect()
    }

    /// @brief Maps pages, over what is there.
    ///
    /// @param pages Numbers of the pages.
    ///
    /// @param permissions The permissions.
    ///
    /// @param start The backing of the first page.
    pub fn map(&mut self, pages: std::ops::Range<usize>, permissions: Permissions, start: Backing) {
        for (step, page) in pages.enumerate() {
            self.table[page] = Some(Page {
                permissions,
                backing: moved(start, step),
                copy: None,
            });
        }
        self.sweep();
    }

    /// @brief Unmaps pages.
    ///
    /// @param pages Numbers of the pages.
    pub fn unmap(&mut self, pages: std::ops::Range<usize>) {
        for page in pages {
            if let Some(page) = self.table.get_mut(page) {
                *page = None;
            }
        }
        self.sweep();
    }

    /// @brief Changes the permissions of pages that are mapped.
    ///
    /// @param pages Numbers of the pages.
    ///
    /// @param permissions The permissions.
    pub fn protect(&mut self, pages: std::ops::Range<usize>, permissions: Permissions) {
        for page in pages {
            self.table[page].as_mut().expect("it is mapped").permissions = permissions;
        }
    }

    /// @brief Forgets the objects that nobody holds and nothing maps.
    fn sweep(&mut self) {
        let table = &self.table;
        self.objects.retain(|id, object| {
            let mapped = |page: &Page| page.backing.object().is_some_and(|(at, _)| at == *id);
            object.holds > 0 || table.iter().flatten().any(mapped)
        });
    }

    /// @brief Number of objects.
    ///
    /// @return The count.
    pub fn objects(&self) -> usize {
        self.objects.len()
    }

    /// @brief Size of an object, if it exists.
    ///
    /// @param object The object.
    ///
    /// @return `None` if it does not exist.
    pub fn size(&self, object: ObjectId) -> Option<usize> {
        self.objects.get(&object).map(|object| object.size)
    }

    /// @brief How many times an object is held.
    ///
    /// @param object The object.
    ///
    /// @return The count.
    pub fn holds(&self, object: ObjectId) -> usize {
        self.objects[&object].holds
    }

    /// @brief Adds an object.
    ///
    /// @param id The object.
    ///
    /// @param content Its first bytes.
    pub fn create(&mut self, id: ObjectId, content: &[u8]) {
        let object = Object {
            bytes: vec![0; OBJECT_PAGES * SIZE],
            size: 0,
            holds: 1,
            written: [false; OBJECT_PAGES],
        };
        assert!(self.objects.insert(id, object).is_none(), "a name was used");
        self.write_object(id, 0, content);
    }

    /// @brief Changes how many times an object is held.
    ///
    /// @param object The object.
    ///
    /// @param holds The new count.
    pub fn hold(&mut self, object: ObjectId, holds: usize) {
        self.objects.get_mut(&object).expect("it exists").holds = holds;
        self.sweep();
    }

    /// @brief Changes the size of an object.
    ///
    /// @param id The object.
    ///
    /// @param size The new size in bytes.
    pub fn resize(&mut self, id: ObjectId, size: usize) {
        let object = self.objects.get_mut(&id).expect("it exists");
        object.bytes[size.min(object.size)..].fill(0);
        object.size = size;
        let pages = size.div_ceil(SIZE);
        object.written[pages..].fill(false);
        for page in self.table.iter_mut().flatten() {
            if let Some((object, offset)) = page.backing.object()
                && object == id
                && index(offset) / SIZE >= pages
            {
                page.copy = None;
            }
        }
    }

    /// @brief Writes to an object, which grows if it has to.
    ///
    /// @param id The object.
    ///
    /// @param offset Offset of the first byte.
    ///
    /// @param bytes The bytes.
    pub fn write_object(&mut self, id: ObjectId, offset: usize, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let end = offset + bytes.len();
        if end > self.objects[&id].size {
            self.resize(id, end);
        }
        let object = self.objects.get_mut(&id).expect("it exists");
        object.bytes[offset..end].copy_from_slice(bytes);
        for position in offset..end {
            object.written[position / SIZE] = true;
        }
    }

    /// @brief Reads an object.
    ///
    /// @param id The object.
    ///
    /// @param offset Offset of the first byte.
    ///
    /// @param length Number of bytes.
    ///
    /// @return The bytes, fewer if the object ends before.
    pub fn read_object(&self, id: ObjectId, offset: usize, length: usize) -> Vec<u8> {
        let object = &self.objects[&id];
        let end = object.size.min(offset + length);
        object.bytes[offset.min(end)..end].to_vec()
    }

    /// @brief How many pages of memory the content takes.
    ///
    /// @return The count.
    pub fn pages(&self) -> usize {
        let copies = self.table.iter().flatten();
        let objects = self.objects.values();
        copies.filter(|page| page.copy.is_some()).count()
            + objects
                .flat_map(|object| object.written)
                .filter(|written| *written)
                .count()
    }

    /// @brief Tells whether a page of the window takes memory.
    ///
    /// @param number Number of the page.
    ///
    /// @return `false` also if nothing is mapped there.
    fn is_stored(&self, number: usize) -> bool {
        self.table[number].as_ref().is_some_and(|page| {
            let written = page.backing.object().is_some_and(|(object, offset)| {
                let written = &self.objects[&object].written;
                written.get(index(offset) / SIZE) == Some(&true)
            });
            page.copy.is_some() || written
        })
    }

    /// @brief Compares the search for pages that take memory, from every page
    /// of the window to its end and to a few pages further on.
    ///
    /// @param space The address space.
    fn compare_stored(&self, space: &AddressSpace) {
        let address = |number: usize| FIRST + number as u64 * PAGE;
        for start in 0..WINDOW {
            for count in [1, 3, WINDOW - start] {
                let end = (start + count).min(WINDOW);
                let range = PageRange::new(address(start), (end - start) as u64 * PAGE)
                    .expect("it is not empty");
                let expected = (start..end).find(|number| self.is_stored(*number));
                assert_eq!(
                    space.first_stored(range),
                    expected.map(address),
                    "first page stored in {range}"
                );
            }
        }
    }

    /// @brief Compares everything that can be seen of an address space.
    ///
    /// Besides the content it checks the identities: two pages have the same
    /// one if and only if they are the same page, now and in the past, and a
    /// page with the same generation as before has the same content.
    ///
    /// @param space The address space.
    pub fn compare(&mut self, space: &AddressSpace) {
        assert!(space.mappings().eq(&runs(&self.plan())), "mappings");
        self.compare_stored(space);
        for number in 0..WINDOW {
            let address = FIRST + number as u64 * PAGE;
            let mut bytes = vec![0xee; SIZE];
            let result = space.peek(address, &mut bytes);
            if let Some(fault) = self.fault(address, 1, None) {
                assert_eq!(result, Err(fault));
                assert_eq!(space.page_at(address), Err(fault));
                continue;
            }
            assert_eq!(result, Ok(()));
            let page = self.table[number].as_ref().expect("it does not fault");
            let (key, content) = self.content(page);
            assert!(bytes == content, "content of page {number}");
            let version = space.page_at(address).expect("it does not fault");
            let used = *self.identities.entry(version.page).or_insert(key);
            assert_eq!(used, key, "an identity was used again");
            let new = (version.page, version.generation, Rc::from(content));
            let old = self
                .versions
                .insert(key, new.clone())
                .unwrap_or_else(|| new.clone());
            assert_eq!(old.0, new.0, "a page changed its identity");
            assert!(old.1 <= new.1, "a generation went back");
            assert!(
                old.1 < new.1 || old.2 == new.2,
                "same version, other content"
            );
        }
        for (id, object) in &self.objects {
            assert_eq!(space.object_size(*id), Ok(object.size as u64));
            let mut bytes = vec![0; OBJECT_PAGES * SIZE];
            assert_eq!(space.read_object(*id, 0, &mut bytes), Ok(object.size));
            let content = self.read_object(*id, 0, object.size);
            assert!(bytes[..object.size] == content, "content of object {id}");
        }
    }
}
