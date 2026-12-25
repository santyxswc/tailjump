/*
 * @file access.rs
 * @brief Reads, writes and fetches: every fault, and accesses that cross.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Reads, writes and fetches: every fault, and accesses that cross.

use tailjump_core::mem::{
    Access, Bounds, Limit, Limits, Overlap, PageId, PageRange, PageSpan, Paging, Permissions,
    WriteError,
};

use crate::support::{
    BASE, END, HOLE, LIMITS, LOWEST, PAGE, R, RW, beyond, denied, map_anonymous, non_canonical,
    pages, peek, private, refused, shared, space, space_with, unmapped,
};

#[test]
fn untouched_memory_is_zero_and_written_memory_is_not() {
    let mut space = space();
    map_anonymous(&mut space, BASE, 2, RW);
    assert_eq!(peek(&space, BASE), [0; 8]);
    space.write(BASE + 3, &[1, 2, 3]).expect("it is writable");
    let mut bytes = [0xee; 5];
    space.read(BASE + 2, &mut bytes).expect("it is readable");
    assert_eq!(bytes, [0, 1, 2, 3, 0]);
}

#[test]
fn an_access_crosses_pages_and_mappings() {
    let mut space = space();
    let object = space.create_object(&[0; 8192]).expect("there is room");
    map_anonymous(&mut space, BASE, 1, RW);
    let next = BASE + PAGE;
    space
        .map(pages(next, 2), RW, shared(object, 0), Overlap::Refuse)
        .expect("the range is free");
    let bytes: Vec<u8> = (0..=255).cycle().take(4096 + 20).collect();
    space.write(next - 10, &bytes).expect("it is writable");
    let mut read = vec![0; bytes.len()];
    space.read(next - 10, &mut read).expect("it is readable");
    assert_eq!(read, bytes);
    let mut read = [0; 4];
    space
        .read_object(object, 4094, &mut read)
        .expect("it exists");
    assert_eq!(read, bytes[4104..4108]);
}

#[test]
fn each_access_checks_its_permission() {
    let all = [
        (Permissions::READ, Access::Read),
        (Permissions::WRITE, Access::Write),
        (Permissions::EXECUTE, Access::Execute),
    ];
    for (permission, allowed) in all {
        let mut space = space();
        map_anonymous(&mut space, BASE, 1, permission);
        let mut byte = [0xee];
        let expected = |access| {
            if access == allowed {
                Ok(())
            } else {
                Err(denied(BASE, access))
            }
        };
        assert_eq!(space.read(BASE, &mut byte), expected(Access::Read));
        assert_eq!(space.fetch(BASE, &mut byte), expected(Access::Execute));
        assert_eq!(
            space.write(BASE, &[1]),
            expected(Access::Write).map_err(WriteError::Fault)
        );
        assert_eq!(space.peek(BASE, &mut byte), Ok(()));
    }
}

#[test]
fn a_write_that_faults_in_its_second_page_changes_nothing() {
    let mut space = space();
    map_anonymous(&mut space, BASE, 1, RW);
    map_anonymous(&mut space, BASE + PAGE, 1, R);
    let second = BASE + PAGE;
    let mut called = false;
    let result = space.write_with(second - 2, &[1; 4], |_| called = true);
    assert_eq!(result, refused(denied(second, Access::Write)));
    assert!(!called);
    assert_eq!(peek(&space, second - 2), [0; 4]);
    assert_eq!(space.pages_in_use(), 0);
    let end = second + PAGE;
    let mut buffer = [0xee; 4];
    assert_eq!(space.read(end - 2, &mut buffer), Err(unmapped(end)));
    assert_eq!(buffer, [0xee; 4]);
}

#[test]
fn a_write_without_pages_for_all_of_it_changes_nothing() {
    let mut space = space_with(Limits { pages: 1, ..LIMITS });
    map_anonymous(&mut space, BASE, 2, RW);
    let second = BASE + PAGE;
    let exhausted = Err(WriteError::Limit(Limit::Pages));
    assert_eq!(space.write(second - 1, &[1, 1]), exhausted);
    assert_eq!(peek(&space, second - 1), [0, 0]);
    assert_eq!(space.pages_in_use(), 0);
    space.write(second - 1, &[1]).expect("one page fits");
    space.write(BASE, &[1]).expect("the page exists");
    assert_eq!(space.write(second, &[1]), exhausted);
}

#[test]
fn addresses_that_are_not_canonical_fault_apart() {
    let mut space = space();
    let mut check = |address, length| {
        let result = space.check(address, length, Access::Read);
        let bytes = vec![0; usize::try_from(length.min(64)).expect("it is small")];
        if length <= 64 {
            assert_eq!(
                space.write(address, &bytes),
                result.map_err(WriteError::Fault)
            );
        }
        result
    };
    let upper = 0_u64.wrapping_sub(HOLE);
    assert_eq!(check(HOLE, 1), Err(non_canonical(HOLE)));
    assert_eq!(check(1 << 63, 8), Err(non_canonical(1 << 63)));
    assert_eq!(check(upper - 1, 1), Err(non_canonical(upper - 1)));
    assert_eq!(check(upper - 1, 2), Err(non_canonical(upper - 1)));
    assert_eq!(check(upper, 1), Err(unmapped(upper)));
    assert_eq!(check(HOLE - 1, 1), Err(unmapped(HOLE - 1)));
    assert_eq!(
        check(HOLE - 1, 2),
        Err(non_canonical(HOLE)),
        "before the unmapped byte that comes first"
    );
    assert_eq!(check(u64::MAX, 1), Err(unmapped(u64::MAX)));
    assert_eq!(check(u64::MAX, 2), Err(unmapped(u64::MAX)), "it wraps");
    assert_eq!(check(BASE, u64::MAX), Err(non_canonical(HOLE)));
    assert_eq!(check(0, 1), Err(unmapped(0)));
}

#[test]
fn canonical_addresses_depend_on_the_paging() {
    let usable = PageRange::new(LOWEST, (1 << 56) - LOWEST).expect("a valid range");
    let bounds = Bounds::new(Paging::FiveLevel, usable).expect("valid bounds");
    let mut space = tailjump_core::mem::AddressSpace::new(bounds, LIMITS);
    map_anonymous(&mut space, HOLE - PAGE, 2, RW);
    space.write(HOLE - 1, &[1, 2]).expect("it is in the middle");
    assert_eq!(peek(&space, HOLE - 1), [1, 2]);
    let mut byte = [0];
    assert_eq!(space.read(1 << 56, &mut byte), Err(non_canonical(1 << 56)));
}

#[test]
fn the_last_usable_byte_is_accessible_and_the_next_one_is_not() {
    let mut space = space();
    map_anonymous(&mut space, END - PAGE, 1, RW);
    space.write(END - 1, &[1]).expect("it is writable");
    assert_eq!(space.write(END - 1, &[1, 2]), refused(unmapped(END)));
}

#[test]
fn an_access_of_no_bytes_succeeds_anywhere() {
    let mut space = space();
    for address in [0, BASE, HOLE, u64::MAX] {
        assert_eq!(space.read(address, &mut []), Ok(()));
        assert_eq!(space.fetch(address, &mut []), Ok(()));
        assert_eq!(space.peek(address, &mut []), Ok(()));
        assert_eq!(space.write(address, &[]), Ok(()));
        assert_eq!(space.accessible_prefix(address, 0, Access::Write), 0);
    }
}

#[test]
fn permissions_are_checked_before_the_end_of_the_object() {
    let mut space = space();
    let object = space.create_object(&[1; 5000]).expect("there is room");
    space
        .map(pages(BASE, 4), R, private(object, 1), Overlap::Refuse)
        .expect("the range is free");
    let past = BASE + PAGE;
    assert_eq!(
        peek(&space, past - 4096 + 903),
        [1, 0],
        "the page is filled"
    );
    assert_eq!(space.check(BASE, PAGE, Access::Read), Ok(()));
    assert_eq!(space.check(BASE, PAGE + 1, Access::Read), Err(beyond(past)));
    assert_eq!(
        space.check(past + 5, 1, Access::Write),
        Err(denied(past + 5, Access::Write))
    );
    // The whole mapping is past the end.
    space
        .map(pages(BASE, 1), R, shared(object, 9), Overlap::Replace)
        .expect("the range is free");
    assert_eq!(space.check(BASE, 1, Access::Read), Err(beyond(BASE)));
}

#[test]
fn the_accessible_prefix_ends_where_the_fault_is() {
    let mut space = space();
    map_anonymous(&mut space, BASE, 2, RW);
    map_anonymous(&mut space, BASE + 2 * PAGE, 1, R);
    let prefix = |address, length, access| space.accessible_prefix(address, length, access);
    assert_eq!(prefix(BASE + 1, 10, Access::Write), 10);
    assert_eq!(prefix(BASE + 1, 9 * PAGE, Access::Write), 2 * PAGE - 1);
    assert_eq!(prefix(BASE + 1, 9 * PAGE, Access::Read), 3 * PAGE - 1);
    assert_eq!(prefix(BASE, 1, Access::Execute), 0);
    assert_eq!(prefix(BASE, u64::MAX, Access::Read), 3 * PAGE);
    assert_eq!(prefix(HOLE, 5, Access::Read), 0);
}

#[test]
fn an_access_tells_the_pages_it_reached() {
    let mut space = space();
    let object = space.create_object(&[1; 4096]).expect("there is room");
    map_anonymous(&mut space, BASE, 1, RW | Permissions::EXECUTE);
    let next = BASE + PAGE;
    space
        .map(
            pages(next, 1),
            RW | Permissions::EXECUTE,
            private(object, 0),
            Overlap::Refuse,
        )
        .expect("the range is free");
    assert_eq!(space.page_at(BASE).map(|at| at.page), Ok(PageId::Zero));

    let mut spans: Vec<PageSpan> = Vec::new();
    space
        .write_with(next - 3, &[2; 5], |span| spans.push(span))
        .expect("it is writable");
    let [first, second] = spans[..] else {
        panic!("{spans:?}");
    };
    assert_eq!((first.offset, first.length), (4093, 3));
    assert_eq!((second.offset, second.length), (0, 2));
    assert_eq!(first.copied_from, Some(PageId::Zero));
    let origin = PageId::Object { object, index: 0 };
    assert_eq!(second.copied_from, Some(origin));
    assert!(matches!(first.version.page, PageId::Private { .. }));
    assert_ne!(first.version.page, second.version.page);
    assert_eq!(space.page_at(BASE), Ok(first.version));
    assert_eq!(space.page_at(next), Ok(second.version));

    // The second time nothing is copied, and a fetch sees the same pages.
    let mut again: Vec<PageSpan> = Vec::new();
    space
        .write_with(next - 3, &[3; 5], |span| again.push(span))
        .expect("it is writable");
    let mut fetched: Vec<PageSpan> = Vec::new();
    space
        .fetch_with(next - 3, &mut [0; 5], |span| fetched.push(span))
        .expect("it is executable");
    assert_eq!(fetched, again);
    for (old, new) in spans.iter().zip(&again) {
        assert_eq!(new.copied_from, None);
        assert_eq!(new.version.page, old.version.page);
        assert!(new.version.generation > old.version.generation);
    }
}

#[test]
fn pages_that_take_memory_are_found_without_visiting_the_rest() {
    let mut space = space();
    // A terabyte with two pages in use.
    let count = 1 << 28;
    map_anonymous(&mut space, BASE, count, RW);
    let all = pages(BASE, count);
    assert_eq!(space.first_stored(all), None);
    let far = BASE + (count - 1) * PAGE;
    space.write(far + 5, &[0]).expect("it is writable");
    assert_eq!(space.first_stored(all), Some(far));
    space.write(BASE + 7 * PAGE, &[1]).expect("it is writable");
    assert_eq!(space.first_stored(all), Some(BASE + 7 * PAGE));
    // Ranges that start and end in the middle of the mapping.
    assert_eq!(
        space.first_stored(pages(BASE + 7 * PAGE, 1)),
        Some(BASE + 7 * PAGE)
    );
    assert_eq!(space.first_stored(pages(BASE + 8 * PAGE, 100)), None);
    assert_eq!(space.first_stored(pages(BASE, 7)), None);
}

#[test]
fn a_page_that_takes_memory_is_a_copy_or_belongs_to_the_object() {
    let mut space = space();
    // An object of six pages where only the pages 3 and 4 were written.
    let object = space.create_object(&[]).expect("there is room");
    space.resize_object(object, 6 * PAGE).expect("it fits");
    space
        .write_object(object, 3 * PAGE, &[1; 8192])
        .expect("there is room");
    let mut map = |start, count, backing| {
        space
            .map(pages(start, count), RW, backing, Overlap::Refuse)
            .expect("the range is free");
    };
    // The mappings go past the end of the object, and there is a hole.
    let other = BASE + 0x10_0000;
    map(BASE, 8, private(object, 1));
    map(other, 8, shared(object, 1));
    assert_eq!(space.first_stored(pages(BASE, 8)), Some(BASE + 2 * PAGE));
    assert_eq!(space.first_stored(pages(BASE + 4 * PAGE, 4)), None);
    assert_eq!(
        space.first_stored(pages(BASE + 4 * PAGE, 0x200)),
        Some(other + 2 * PAGE)
    );

    // A private copy comes before the page of the object, and only there.
    space.write(BASE + PAGE, &[1]).expect("it is writable");
    assert_eq!(space.first_stored(pages(BASE, 8)), Some(BASE + PAGE));
    assert_eq!(space.first_stored(pages(other, 8)), Some(other + 2 * PAGE));
    // A write through the shared mapping goes to the object, so both see it.
    space.write(other, &[1]).expect("it is writable");
    assert_eq!(space.first_stored(pages(other, 8)), Some(other));
    assert_eq!(space.first_stored(pages(BASE, 8)), Some(BASE));
    // Nothing is mapped there.
    assert_eq!(space.first_stored(pages(BASE - 4 * PAGE, 4)), None);
}
