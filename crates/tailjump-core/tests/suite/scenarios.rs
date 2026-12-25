/*
 * @file scenarios.rs
 * @brief What the memory model exists for, one test for each promise.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief What the memory model exists for, one test for each promise.

use tailjump_core::mem::{
    Access, AddressSpace, Backing, Limit, Limits, Overlap, PageId, PageRange, Permissions,
    WriteError,
};

use crate::support::{
    BASE, LIMITS, PAGE, R, RW, map_anonymous, pages, peek, private, shared, space, space_with,
};

/// @brief Another address, far from [`BASE`].
const ELSEWHERE: u64 = 0x7000_0000;

#[test]
fn a_private_mapping_of_the_file_written_over_stays_private() {
    // UPX 3.96 unpacks over a private mapping of its own file.
    let mut space = space();
    let file = space.create_object(&[0xaa; 8192]).expect("there is room");
    space
        .map(pages(BASE, 2), RW, private(file, 0), Overlap::Refuse)
        .expect("the range is free");
    space
        .map(pages(ELSEWHERE, 2), R, private(file, 0), Overlap::Refuse)
        .expect("the range is free");
    space.write(BASE + 10, &[0xc3]).expect("it is writable");
    space
        .protect(pages(BASE, 2), R | Permissions::EXECUTE)
        .expect("it is mapped");

    let mut code = [0; 3];
    space.fetch(BASE + 9, &mut code).expect("it is executable");
    assert_eq!(code, [0xaa, 0xc3, 0xaa]);
    let mut original = [0; 3];
    space
        .read_object(file, 9, &mut original)
        .expect("it exists");
    assert_eq!(original, [0xaa; 3]);
    assert_eq!(peek(&space, ELSEWHERE + 9), [0xaa; 3]);

    // The page that was written is another one, and its neighbour is not.
    let page = |address| space.page_at(address).expect("it is mapped").page;
    assert!(matches!(page(BASE), PageId::Private { .. }));
    let object = |index| PageId::Object {
        object: file,
        index,
    };
    assert_eq!(page(ELSEWHERE), object(0));
    assert_eq!(page(BASE + PAGE), object(1));
}

#[test]
fn a_page_not_written_follows_the_object_and_a_written_one_does_not() {
    let mut space = space();
    let file = space.create_object(&[1; 8192]).expect("there is room");
    space
        .map(pages(BASE, 2), RW, private(file, 0), Overlap::Refuse)
        .expect("the range is free");
    space.write(BASE, &[2]).expect("it is writable");
    space
        .write_object(file, 0, &[3; 8192])
        .expect("the size is the same");
    assert_eq!(peek(&space, BASE), [2, 1]);
    assert_eq!(peek(&space, BASE + PAGE), [3, 3]);
}

#[test]
fn code_written_through_a_shared_mapping_is_the_same_page_when_mapped_again() {
    // UPX 5 writes to a memfd, unmaps it and maps it again to execute it.
    let mut space = space();
    let memfd = space.create_object(&[]).expect("there is room");
    space.resize_object(memfd, 2 * PAGE).expect("it fits");
    space
        .map(pages(BASE, 2), RW, shared(memfd, 0), Overlap::Refuse)
        .expect("the range is free");
    let mut written = None;
    space
        .write_with(BASE + PAGE, &[0x90, 0xc3], |span| {
            written = Some(span.version);
        })
        .expect("it is writable");
    space.unmap(pages(BASE, 2)).expect("no split");
    space
        .map(
            pages(ELSEWHERE, 1),
            R | Permissions::EXECUTE,
            shared(memfd, 1),
            Overlap::Refuse,
        )
        .expect("the range is free");
    space.release_object(memfd).expect("it is held");

    let mut code = [0; 2];
    let mut executed = None;
    space
        .fetch_with(ELSEWHERE, &mut code, |span| executed = Some(span.version))
        .expect("it is executable");
    assert_eq!(code, [0x90, 0xc3]);
    assert!(executed.is_some());
    assert_eq!(executed, written);
}

#[test]
fn two_shared_mappings_of_an_object_are_aliases() {
    let mut space = space();
    let object = space.create_object(&[0; 4096]).expect("there is room");
    for start in [BASE, BASE + PAGE, ELSEWHERE] {
        space
            .map(pages(start, 1), RW, shared(object, 0), Overlap::Refuse)
            .expect("the range is free");
    }
    space.write(ELSEWHERE + 5, &[8]).expect("it is writable");
    assert_eq!(peek(&space, BASE + 5), [8]);
    // One write that reaches the same page twice, through its two mappings.
    let before = space.pages_in_use();
    space
        .write(BASE + PAGE - 1, &[1, 2])
        .expect("it is writable");
    assert_eq!(peek(&space, ELSEWHERE), [2]);
    assert_eq!(peek(&space, ELSEWHERE + PAGE - 1), [1]);
    assert_eq!(space.pages_in_use(), before);
    let mut bytes = [0; 6];
    space.read_object(object, 0, &mut bytes).expect("it exists");
    assert_eq!(bytes, [2, 0, 0, 0, 0, 8]);
}

#[test]
fn a_snapshot_is_restored_through_a_shared_alias() {
    let mut space = space();
    let memfd = space.create_object(b"before").expect("there is room");
    space
        .map(pages(BASE, 1), RW, shared(memfd, 0), Overlap::Refuse)
        .expect("the range is free");
    let snapshot = space.clone();
    assert_eq!(space.pages_in_use(), 1, "no page was copied");

    space.write(BASE, b"after!").expect("it is writable");
    space.unmap(pages(BASE, 1)).expect("no split");
    space
        .map(pages(ELSEWHERE, 1), R, shared(memfd, 0), Overlap::Refuse)
        .expect("the range is free");
    assert_eq!(&peek(&space, ELSEWHERE), b"after!");
    assert_eq!(&peek(&snapshot, BASE), b"before");
    assert_eq!(space.pages_in_use(), 2);

    space = snapshot.clone();
    space
        .map(pages(ELSEWHERE, 1), R, shared(memfd, 0), Overlap::Refuse)
        .expect("the range is free");
    assert_eq!(&peek(&space, ELSEWHERE), b"before");
    assert_eq!(space.pages_in_use(), 1);

    // It works in the other direction too, and resizing is also separate.
    let mut snapshot = snapshot;
    snapshot.write(BASE, b"other!").expect("it is writable");
    snapshot.resize_object(memfd, 2).expect("it fits");
    assert_eq!(&peek(&space, ELSEWHERE), b"before");
    assert_eq!(space.object_size(memfd), Ok(6));
}

#[test]
fn a_page_keeps_its_identity_when_it_is_separated_from_a_snapshot() {
    let mut space = space();
    map_anonymous(&mut space, BASE, 1, RW);
    space.write(BASE, &[1]).expect("it is writable");
    let before = space.page_at(BASE).expect("it is mapped");
    let snapshot = space.clone();
    let mut copied = None;
    space
        .write_with(BASE, &[2], |span| copied = span.copied_from)
        .expect("it is writable");
    let after = space.page_at(BASE).expect("it is mapped");
    assert_eq!(after.page, before.page);
    assert_eq!(copied, None);
    assert_eq!(snapshot.page_at(BASE), Ok(before));
}

#[test]
fn a_terabyte_costs_nothing_until_it_is_written() {
    let mut space = space();
    let range = PageRange::new(0x1000_0000_0000, 1 << 40).expect("a valid range");
    space
        .map(range, RW, Backing::Anonymous, Overlap::Refuse)
        .expect("the range is free");
    assert_eq!(peek(&space, range.start()), [0; 4096]);
    assert_eq!(peek(&space, range.end() - 1), [0]);
    assert_eq!(space.check(range.start(), 1 << 40, Access::Write), Ok(()));
    assert_eq!(space.pages_in_use(), 0);
    space.write(range.end() - 1, &[1]).expect("it is writable");
    assert_eq!(space.pages_in_use(), 1);
    space.unmap(range).expect("no split");
    assert_eq!(space.pages_in_use(), 0);
}

#[test]
fn the_budget_is_one_for_all_the_snapshots() {
    let mut space = space_with(Limits { pages: 4, ..LIMITS });
    map_anonymous(&mut space, BASE, 8, RW);
    space.write(BASE, &[1; 2 * 4096]).expect("two pages fit");
    let mut snapshots = vec![space.clone()];
    space.write(BASE, &[2]).expect("three pages fit");
    snapshots.push(space.clone());
    space.write(BASE, &[3]).expect("four pages fit");
    snapshots.push(space.clone());
    assert_eq!(space.pages_in_use(), 4);
    let exhausted = Err(WriteError::Limit(Limit::Pages));
    assert_eq!(space.write(BASE, &[4]), exhausted);
    assert_eq!(space.write(BASE + 2 * PAGE, &[4]), exhausted);
    for (expected, snapshot) in (1..).zip(&snapshots) {
        assert_eq!(peek(snapshot, BASE), [expected]);
        assert_eq!(snapshot.pages_in_use(), 4);
    }
    snapshots.clear();
    assert_eq!(space.pages_in_use(), 2);
    space.write(BASE, &[4]).expect("nothing is shared");
}

#[test]
fn a_storm_of_splits_ends_at_the_limit_of_mappings() {
    const MAPPINGS: usize = 1000;
    let limits = Limits {
        mappings: MAPPINGS,
        ..LIMITS
    };
    let range = PageRange::new(BASE, 1 << 30).expect("a valid range");
    let mut whole = space_with(limits);
    whole
        .map(range, RW, Backing::Anonymous, Overlap::Refuse)
        .expect("the range is free");
    let holes = |space: &mut AddressSpace| {
        (0..2 * MAPPINGS as u64)
            .map(|step| pages(BASE + PAGE + step * 2 * PAGE, 1))
            .take_while(|page| space.unmap(*page).is_ok())
            .count()
    };
    let mut space = whole.clone();
    assert_eq!(holes(&mut space), MAPPINGS - 1);
    assert_eq!(space.mappings().count(), MAPPINGS);

    let changes = |space: &mut AddressSpace| {
        (0..2 * MAPPINGS as u64)
            .map(|step| pages(BASE + PAGE + step * 2 * PAGE, 1))
            .take_while(|page| space.protect(*page, R).is_ok())
            .count()
    };
    let mut space = whole;
    assert_eq!(changes(&mut space), (MAPPINGS - 1) / 2);
    assert!(space.mappings().count() <= MAPPINGS);
    space.protect(range, RW).expect("it joins them all");
    assert_eq!(space.mappings().count(), 1);
}

#[test]
fn a_snapshot_can_go_to_another_thread() {
    let mut space = space();
    map_anonymous(&mut space, BASE, 4, RW);
    space.write(BASE, &[1; 4 * 4096]).expect("it is writable");
    let mut snapshot = space.clone();
    let other = std::thread::spawn(move || {
        for value in 0..200 {
            snapshot
                .write(BASE, &[value; 4 * 4096])
                .expect("it is writable");
        }
        peek(&snapshot, BASE + 3 * PAGE)
    });
    for value in 0..100 {
        space
            .write(BASE, &[value; 4 * 4096])
            .expect("it is writable");
    }
    assert_eq!(other.join().expect("it does not panic"), [199]);
    assert_eq!(peek(&space, BASE), [99]);
    assert_eq!(space.pages_in_use(), 4);
}
