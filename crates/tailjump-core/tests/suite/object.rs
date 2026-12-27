/*
 * @file object.rs
 * @brief Objects: content, size, life and limits.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Objects: content, size, life and limits.

use tailjump_core::mem::{Limit, Limits, ObjectError, Overlap, PageId, PageSpan};

use crate::support::{
    BASE, LIMITS, PAGE, R, RW, beyond, pages, peek, private, refused, shared, space, space_with,
};

#[test]
fn an_object_is_read_up_to_its_end() {
    let mut space = space();
    let content: Vec<u8> = (0..=255).cycle().take(5000).collect();
    let object = space.create_object(&content).expect("there is room");
    assert_eq!(space.object_size(object), Ok(5000));
    let mut buffer = vec![0xee; 6000];
    assert_eq!(space.read_object(object, 0, &mut buffer), Ok(5000));
    assert_eq!(buffer[..5000], content);
    assert_eq!(buffer[5000..], [0xee; 1000]);
    let mut buffer = [0xee; 4];
    assert_eq!(space.read_object(object, 4094, &mut buffer), Ok(4));
    assert_eq!(buffer, content[4094..4098]);
    for offset in [5000, 5001, u64::MAX] {
        assert_eq!(space.read_object(object, offset, &mut buffer), Ok(0));
    }
}

#[test]
fn a_write_past_the_end_grows_the_object_with_zeros() {
    let mut space = space();
    let object = space.create_object(&[1; 10]).expect("there is room");
    space.write_object(object, 9000, &[2, 3]).expect("it fits");
    assert_eq!(space.object_size(object), Ok(9002));
    assert_eq!(space.pages_in_use(), 2, "the page between them is a hole");
    let mut buffer = vec![0xee; 9002];
    assert_eq!(space.read_object(object, 0, &mut buffer), Ok(9002));
    assert_eq!(buffer[..10], [1; 10]);
    assert!(buffer[10..9000].iter().all(|byte| *byte == 0));
    assert_eq!(buffer[9000..], [2, 3]);
    space.write_object(object, 5, &[4]).expect("it fits");
    space.write_object(object, 1 << 40, &[]).expect("no bytes");
    assert_eq!(space.object_size(object), Ok(9002));
}

#[test]
fn a_write_to_an_object_tells_the_pages_that_its_mappings_have() {
    let mut space = space();
    let object = space.create_object(&[1; 10]).expect("there is room");
    space
        .map(pages(BASE, 2), RW, shared(object, 0), Overlap::Refuse)
        .expect("the range is free");
    let mut spans: Vec<PageSpan> = Vec::new();
    space
        .write_object_with(object, 4090, &[2; 10], |span| spans.push(span))
        .expect("it fits");
    let [first, second] = spans[..] else {
        panic!("{spans:?}");
    };
    assert_eq!((first.offset, first.length), (4090, 6));
    assert_eq!((second.offset, second.length), (0, 4));
    assert_eq!((first.copied_from, second.copied_from), (None, None));
    assert_eq!(space.page_at(BASE), Ok(first.version));
    assert_eq!(space.page_at(BASE + PAGE), Ok(second.version));
    // The same page as a write through the mapping.
    let mut again: Vec<PageSpan> = Vec::new();
    space
        .write_with(BASE + 4090, &[3; 10], |span| again.push(span))
        .expect("it is writable");
    assert_eq!(again[0].version.page, first.version.page);
    assert_eq!(again[1].version.page, second.version.page);

    // Nothing is told if nothing is done.
    let nothing = |_| panic!("there is no write");
    assert_eq!(space.write_object_with(object, 0, &[], nothing), Ok(()));
    let result = space.write_object_with(object, u64::MAX, &[1], nothing);
    assert_eq!(result, Err(Limit::ObjectSize.into()));
}

#[test]
fn an_object_lives_while_it_is_held_or_mapped() {
    let mut space = space();
    let object = space.create_object(&[1]).expect("there is room");
    space.retain_object(object).expect("it exists");
    space.release_object(object).expect("it is held twice");
    space
        .map(pages(BASE, 3), RW, shared(object, 0), Overlap::Refuse)
        .expect("the range is free");
    space.release_object(object).expect("it is held once");
    assert_eq!(
        space.release_object(object),
        Err(ObjectError::NotHeld(object))
    );
    assert_eq!(space.object_size(object), Ok(1), "the mapping keeps it");
    space.unmap(pages(BASE + PAGE, 1)).expect("one more fits");
    space.unmap(pages(BASE, 1)).expect("no split");
    space.retain_object(object).expect("one part is left");
    space.release_object(object).expect("it is held");
    // Mapped again over itself, it is never without a mapping.
    let last = pages(BASE + 2 * PAGE, 1);
    space
        .map(last, R, private(object, 0), Overlap::Replace)
        .expect("it exists");
    assert_eq!(peek(&space, last.start()), [1]);
    space.unmap(last).expect("no split");

    let unknown = Err(ObjectError::Unknown(object));
    assert_eq!(space.pages_in_use(), 0);
    assert_eq!(space.object_size(object), Err(ObjectError::Unknown(object)));
    assert_eq!(space.retain_object(object), unknown);
    assert_eq!(space.release_object(object), unknown);
    assert_eq!(space.resize_object(object, 1), unknown);
    assert_eq!(space.write_object(object, 0, &[]), unknown);
    assert!(space.read_object(object, 0, &mut []).is_err());
    let next = space.create_object(&[]).expect("there is room");
    assert_ne!(next, object, "a name is not used again");
}

#[test]
fn an_object_that_shrinks_takes_its_pages_from_the_mappings() {
    let mut space = space();
    let object = space.create_object(&[1; 3 * 4096]).expect("there is room");
    let copy = BASE + 0x10_0000;
    space
        .map(pages(BASE, 3), RW, shared(object, 0), Overlap::Refuse)
        .expect("the range is free");
    space
        .map(pages(copy, 3), RW, private(object, 0), Overlap::Refuse)
        .expect("the range is free");
    space.write(copy, &[2; 3 * 4096]).expect("it is writable");
    assert_eq!(space.pages_in_use(), 6);
    space.resize_object(object, 100).expect("it fits");
    assert_eq!(space.pages_in_use(), 2, "the private copies go too");
    for start in [BASE, copy] {
        let gone = start + PAGE;
        let mut buffer = [0xee; 2];
        assert_eq!(space.read(gone - 1, &mut buffer), Err(beyond(gone)));
        assert_eq!(buffer, [0xee; 2]);
        assert_eq!(space.write(gone - 1, &[5, 5]), refused(beyond(gone)));
        assert_eq!(space.page_at(gone + 7), Err(beyond(gone + 7)));
    }
    assert_eq!(peek(&space, BASE + 99), [1, 0], "cleared after the end");
    assert_eq!(peek(&space, copy + 99), [2, 2], "a copy is not");
    space.resize_object(object, 2 * PAGE).expect("it fits");
    assert_eq!(peek(&space, copy + PAGE - 1), [2, 0]);
    assert_eq!(
        space.check(copy, 2 * PAGE, tailjump_core::mem::Access::Write),
        Ok(())
    );
}

#[test]
fn what_is_written_after_the_end_does_not_become_part_of_the_object() {
    let mut space = space();
    let object = space.create_object(&[1; 10]).expect("there is room");
    space
        .map(pages(BASE, 2), RW, shared(object, 0), Overlap::Refuse)
        .expect("the range is free");
    space.write(BASE + 10, &[9; 10]).expect("the page exists");
    assert_eq!(space.object_size(object), Ok(10));
    assert_eq!(peek(&space, BASE + 9), [1, 9]);
    space.resize_object(object, 15).expect("it fits");
    assert_eq!(peek(&space, BASE + 9), [1, 0]);
    space.write(BASE + 15, &[9]).expect("the page exists");
    space.write_object(object, 5000, &[3]).expect("it fits");
    assert_eq!(peek(&space, BASE + 15), [0]);
    space.write(BASE + 5001, &[9]).expect("the page exists");
    space.write_object(object, 5003, &[4]).expect("it fits");
    assert_eq!(peek(&space, BASE + 5000), [3, 0, 0, 4]);
}

#[test]
fn clearing_after_the_end_needs_a_page_if_a_snapshot_has_it() {
    let mut space = space_with(Limits { pages: 2, ..LIMITS });
    let object = space.create_object(&[7; 4096]).expect("there is room");
    let other = space.create_object(&[7; 4096]).expect("there is room");
    let snapshot = space.clone();
    let exhausted = Err(ObjectError::Limit(Limit::Pages));
    assert_eq!(space.resize_object(object, 10), exhausted);
    assert_eq!(space.object_size(object), Ok(4096));
    space.release_object(other).expect("it is held");
    assert_eq!(space.pages_in_use(), 2, "the snapshot still has it");
    assert_eq!(space.write_object(object, 0, &[1]), exhausted);
    drop(snapshot);
    space.resize_object(object, 10).expect("nothing is shared");
    assert_eq!(space.pages_in_use(), 1);
}

#[test]
fn growing_far_away_counts_the_page_that_is_cleared() {
    let mut space = space_with(Limits { pages: 3, ..LIMITS });
    let object = space.create_object(&[7; 10]).expect("there is room");
    space
        .map(pages(BASE, 1), RW, shared(object, 0), Overlap::Refuse)
        .expect("the range is free");
    space.write(BASE + 100, &[9]).expect("the page exists");
    let snapshot = space.clone();
    space.write_object(object, PAGE, &[1]).expect("two pages");
    assert_eq!(space.pages_in_use(), 3);
    assert_eq!(peek(&space, BASE + 100), [0]);
    assert_eq!(peek(&snapshot, BASE + 100), [9]);
}

#[test]
fn objects_are_limited_in_size_number_and_pages() {
    let mut space = space_with(Limits {
        pages: 3,
        objects: 2,
        object_size: 5 * PAGE,
        ..LIMITS
    });
    let limit = |limit| ObjectError::Limit(limit);
    assert_eq!(
        space.create_object(&vec![1; 5 * 4096 + 1]),
        Err(limit(Limit::ObjectSize))
    );
    assert_eq!(
        space.create_object(&[1; 4 * 4096]),
        Err(limit(Limit::Pages))
    );
    assert_eq!(space.pages_in_use(), 0);
    let object = space.create_object(&[1; 4096]).expect("there is room");
    space.create_object(&[]).expect("there is room");
    assert_eq!(space.create_object(&[]), Err(limit(Limit::Objects)));

    space.resize_object(object, 5 * PAGE).expect("it fits");
    let too_large = Err(limit(Limit::ObjectSize));
    assert_eq!(space.resize_object(object, 5 * PAGE + 1), too_large);
    assert_eq!(space.write_object(object, 5 * PAGE - 1, &[1, 1]), too_large);
    assert_eq!(space.write_object(object, u64::MAX, &[1]), too_large);
    assert_eq!(
        space.write_object(object, PAGE, &[2; 3 * 4096]),
        Err(limit(Limit::Pages))
    );
    assert_eq!(space.pages_in_use(), 1);
    let mut byte = [0xee];
    assert_eq!(space.read_object(object, PAGE, &mut byte), Ok(1));
    assert_eq!(byte, [0], "nothing was written");
}

#[test]
fn a_page_that_comes_back_after_shrinking_has_a_new_generation() {
    let mut space = space();
    let object = space.create_object(&[1; 4096]).expect("there is room");
    space
        .map(pages(BASE, 1), R, shared(object, 0), Overlap::Refuse)
        .expect("the range is free");
    let before = space.page_at(BASE).expect("it is mapped");
    assert_eq!(before.page, PageId::Object { object, index: 0 });
    space.resize_object(object, 0).expect("it fits");
    space.resize_object(object, PAGE).expect("it fits");
    let after = space.page_at(BASE).expect("it is mapped");
    assert_eq!(after.page, before.page);
    assert!(after.generation > before.generation);
    assert_eq!(peek(&space, BASE), [0]);
}
