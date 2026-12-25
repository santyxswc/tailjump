/*
 * @file mapping.rs
 * @brief Mapping, unmapping, permissions and the search for free ranges.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Mapping, unmapping, permissions and the search for free ranges.

use tailjump_core::mem::{
    Access, Backing, Limit, Limits, MapError, Overlap, PageRange, Permissions, ProtectError, Search,
};

use crate::support::{
    BASE, END, LIMITS, LOWEST, PAGE, R, RW, denied, layout, map_anonymous, pages, peek, private,
    shared, space, space_with, unmapped,
};

/// @brief One entry of [`layout`].
///
/// @param page The page.
///
/// @param count Number of pages.
///
/// @param permissions The permissions.
///
/// @return The entry.
fn entry(page: u64, count: u64, permissions: &str) -> (u64, u64, String) {
    (BASE + page * PAGE, count, permissions.to_owned())
}

#[test]
fn a_mapping_is_inside_the_usable_addresses() {
    let mut space = space();
    let mut map = |range| space.map(range, R, Backing::Anonymous, Overlap::Refuse);
    for range in [
        pages(LOWEST - PAGE, 1),
        pages(LOWEST - PAGE, 2),
        pages(END - PAGE, 2),
        pages(END, 1),
        pages(0xffff_8000_0000_0000, 1),
    ] {
        assert_eq!(map(range), Err(MapError::OutOfBounds), "{range}");
    }
    assert_eq!(map(pages(LOWEST, 1)), Ok(()));
    assert_eq!(map(pages(END - PAGE, 1)), Ok(()));
}

#[test]
fn a_bad_backing_is_refused() {
    let mut space = space();
    let object = space.create_object(&[1]).expect("there is room");
    let mut map = |backing| space.map(pages(BASE, 2), R, backing, Overlap::Refuse);
    let offset = 1;
    assert_eq!(
        map(Backing::Shared { object, offset }),
        Err(MapError::UnalignedOffset)
    );
    let offset = 0_u64.wrapping_sub(PAGE);
    assert_eq!(
        map(Backing::Private { object, offset }),
        Err(MapError::OffsetOverflow)
    );
    assert_eq!(map(private(object, 100)), Ok(()), "past the end is allowed");
    space.unmap(pages(BASE, 2)).expect("no split");
    space.release_object(object).expect("it is held");
    assert_eq!(
        space.map(pages(BASE, 2), R, shared(object, 0), Overlap::Refuse),
        Err(MapError::UnknownObject(object))
    );
    assert_eq!(space.mappings().count(), 0);
}

#[test]
fn an_occupied_range_is_refused_with_its_first_address_in_use() {
    let mut space = space();
    map_anonymous(&mut space, BASE + 2 * PAGE, 2, RW);
    space.write(BASE + 2 * PAGE, &[7]).expect("it is writable");
    let mut occupied = |page, count| {
        let range = pages(BASE + page * PAGE, count);
        space.map(range, R, Backing::Anonymous, Overlap::Refuse)
    };
    let at = |page| {
        let address = BASE + page * PAGE;
        Err(MapError::Occupied { address })
    };
    assert_eq!(occupied(0, 3), at(2));
    assert_eq!(occupied(0, 9), at(2));
    assert_eq!(occupied(3, 9), at(3));
    assert_eq!(occupied(0, 2), Ok(()));
    assert_eq!(occupied(4, 1), Ok(()));
    assert_eq!(peek(&space, BASE + 2 * PAGE), [7]);
}

#[test]
fn replacing_discards_what_was_there() {
    let mut space = space();
    map_anonymous(&mut space, BASE, 5, RW);
    space
        .write(BASE, &vec![9; 5 * 4096])
        .expect("the range is writable");
    assert_eq!(space.pages_in_use(), 5);
    let middle = pages(BASE + PAGE, 3);
    space
        .map(middle, R, Backing::Anonymous, Overlap::Replace)
        .expect("there is room");
    assert_eq!(space.pages_in_use(), 2);
    assert_eq!(
        layout(&space),
        [entry(0, 1, "rw-"), entry(1, 3, "r--"), entry(4, 1, "rw-")]
    );
    assert_eq!(peek(&space, middle.start() - 1), [9, 0]);
    assert_eq!(peek(&space, middle.end() - 1), [0, 9]);
}

#[test]
fn unmapping_splits_and_forgets_the_content() {
    let mut space = space();
    map_anonymous(&mut space, BASE, 4, RW);
    space.write(BASE + PAGE, &[1]).expect("it is writable");
    space.unmap(pages(BASE + PAGE, 1)).expect("one more fits");
    assert_eq!(layout(&space), [entry(0, 1, "rw-"), entry(2, 2, "rw-")]);
    assert_eq!(space.pages_in_use(), 0);
    let mut byte = [0];
    assert_eq!(
        space.read(BASE + PAGE, &mut byte),
        Err(unmapped(BASE + PAGE))
    );
    // Over gaps, over several mappings, and where there is nothing at all.
    space.unmap(pages(BASE, 9)).expect("it removes mappings");
    space.unmap(pages(BASE, 9)).expect("there is nothing");
    space
        .unmap(pages(0xffff_8000_0000_0000, 1))
        .expect("there is nothing outside the bounds either");
    assert_eq!(space.mappings().count(), 0);
}

#[test]
fn a_split_mapping_of_an_object_keeps_the_offsets() {
    let mut space = space();
    let content: Vec<u8> = (1..=5).flat_map(|page| [page; 4096]).collect();
    let object = space.create_object(&content).expect("there is room");
    space
        .map(pages(BASE, 5), R, private(object, 0), Overlap::Refuse)
        .expect("the range is free");
    space.unmap(pages(BASE + PAGE, 1)).expect("one more fits");
    space
        .protect(pages(BASE + 3 * PAGE, 1), RW)
        .expect("it is mapped");
    let backings: Vec<_> = space.mappings().map(|mapping| mapping.backing).collect();
    assert_eq!(backings, [0, 2, 3, 4].map(|page| private(object, page)));
    for page in [0, 2, 3, 4_u8] {
        assert_eq!(peek(&space, BASE + u64::from(page) * PAGE), [page + 1]);
    }
}

#[test]
fn changing_permissions_splits_and_joins_again() {
    let mut space = space();
    map_anonymous(&mut space, BASE, 5, RW);
    space.write(BASE + 2 * PAGE, &[5]).expect("it is writable");
    let middle = pages(BASE + 2 * PAGE, 1);
    space.protect(middle, R).expect("it is mapped");
    assert_eq!(
        layout(&space),
        [entry(0, 2, "rw-"), entry(2, 1, "r--"), entry(3, 2, "rw-")]
    );
    assert_eq!(
        space.check(BASE, 5 * PAGE, Access::Write),
        Err(denied(middle.start(), Access::Write))
    );
    assert_eq!(peek(&space, middle.start()), [5], "the content stays");
    space.protect(middle, RW).expect("it is mapped");
    assert_eq!(layout(&space), [entry(0, 5, "rw-")]);
    space
        .protect(pages(BASE + PAGE, 3), Permissions::NONE)
        .expect("it is mapped");
    space.protect(pages(BASE, 5), R).expect("it is mapped");
    assert_eq!(layout(&space), [entry(0, 5, "r--")]);
}

#[test]
fn permissions_are_not_changed_across_a_gap() {
    let mut space = space();
    map_anonymous(&mut space, BASE, 2, RW);
    map_anonymous(&mut space, BASE + 3 * PAGE, 1, RW);
    let before = layout(&space);
    for (page, count, gap) in [(0, 4, 2), (0, 3, 2), (2, 2, 2), (3, 2, 4), (7, 1, 7)] {
        let address = BASE + gap * PAGE;
        assert_eq!(
            space.protect(pages(BASE + page * PAGE, count), R),
            Err(ProtectError::Unmapped { address })
        );
    }
    assert_eq!(layout(&space), before);
}

#[test]
fn only_mappings_that_continue_each_other_are_joined() {
    let mut space = space();
    let one = space.create_object(&[]).expect("there is room");
    let other = space.create_object(&[]).expect("there is room");
    let backings = [
        shared(one, 0),
        shared(one, 1),
        shared(one, 3),
        private(one, 4),
        private(one, 5),
        private(other, 6),
        Backing::Anonymous,
        Backing::Anonymous,
    ];
    for (page, backing) in (0..).zip(backings) {
        space
            .map(pages(BASE + page * PAGE, 1), R, backing, Overlap::Refuse)
            .expect("the range is free");
    }
    let sizes: Vec<u64> = space
        .mappings()
        .map(|mapping| mapping.range.size() / PAGE)
        .collect();
    assert_eq!(sizes, [2, 1, 2, 1, 2]);
}

#[test]
fn the_mapping_of_an_address_is_found_at_both_ends() {
    let mut space = space();
    map_anonymous(&mut space, BASE, 2, R);
    let range = pages(BASE, 2);
    for address in [range.start(), range.end() - 1] {
        let mapping = space.mapping_at(address).expect("it is mapped");
        assert_eq!(mapping.range, range);
    }
    for address in [0, range.start() - 1, range.end(), u64::MAX] {
        assert_eq!(space.mapping_at(address), None);
    }
}

#[test]
fn a_mapping_has_a_maximum_size() {
    let mut space = space_with(Limits {
        mapping_size: 3 * PAGE,
        ..LIMITS
    });
    map_anonymous(&mut space, BASE, 3, R);
    assert_eq!(
        space.map(pages(BASE, 4), R, Backing::Anonymous, Overlap::Replace),
        Err(MapError::Limit(Limit::MappingSize))
    );
    assert_eq!(space.limits().mapping_size, 3 * PAGE);
}

#[test]
fn exhausting_the_mappings_changes_nothing() {
    let mut space = space_with(Limits {
        mappings: 2,
        ..LIMITS
    });
    map_anonymous(&mut space, BASE, 5, RW);
    space.write(BASE + 2 * PAGE, &[3]).expect("it is writable");
    let middle = pages(BASE + 2 * PAGE, 1);
    assert_eq!(
        space.protect(middle, R),
        Err(ProtectError::Limit(Limit::Mappings))
    );
    assert_eq!(
        space.map(middle, R, Backing::Anonymous, Overlap::Replace),
        Err(MapError::Limit(Limit::Mappings))
    );
    assert_eq!(layout(&space), [entry(0, 5, "rw-")]);
    assert_eq!(peek(&space, middle.start()), [3]);
    space.unmap(pages(BASE + PAGE, 1)).expect("two fit");
    assert_eq!(space.unmap(pages(BASE + 3 * PAGE, 1)), Err(Limit::Mappings));
    // Joining two and removing them is possible with the table full.
    map_anonymous(&mut space, BASE + PAGE, 1, RW);
    space.unmap(pages(BASE, 5)).expect("it removes mappings");
}

#[test]
fn free_ranges_are_searched_from_either_end() {
    let mut space = space();
    let window = pages(BASE, 10);
    let find = |space: &tailjump_core::mem::AddressSpace, count: u64, search| {
        space.find_free(count * PAGE, window, search).map(|range| {
            assert_eq!(range.size(), count * PAGE);
            (range.start() - BASE) / PAGE
        })
    };
    assert_eq!(find(&space, 10, Search::TopDown), Some(0));
    assert_eq!(find(&space, 10, Search::BottomUp), Some(0));
    assert_eq!(find(&space, 11, Search::TopDown), None);
    assert_eq!(find(&space, 11, Search::BottomUp), None);
    assert_eq!(find(&space, 1, Search::TopDown), Some(9));
    assert_eq!(find(&space, 1, Search::BottomUp), Some(0));

    // Used: 0, 3, 7 and 8. The gaps are 1-2, 4-6 and 9.
    map_anonymous(&mut space, BASE - PAGE, 2, R);
    map_anonymous(&mut space, BASE + 3 * PAGE, 1, R);
    map_anonymous(&mut space, BASE + 7 * PAGE, 2, R);
    for (count, top_down, bottom_up) in [
        (1, Some(9), Some(1)),
        (2, Some(5), Some(1)),
        (3, Some(4), Some(4)),
        (4, None, None),
    ] {
        assert_eq!(find(&space, count, Search::TopDown), top_down, "{count}");
        assert_eq!(find(&space, count, Search::BottomUp), bottom_up, "{count}");
    }

    // A mapping that covers the end of the window, and one that covers it all.
    map_anonymous(&mut space, BASE + 9 * PAGE, 2, R);
    assert_eq!(find(&space, 1, Search::TopDown), Some(6));
    space
        .map(
            pages(BASE - PAGE, 20),
            R,
            Backing::Anonymous,
            Overlap::Replace,
        )
        .expect("there is room");
    assert_eq!(find(&space, 1, Search::TopDown), None);
    assert_eq!(find(&space, 1, Search::BottomUp), None);
}

#[test]
fn a_free_range_is_inside_the_usable_addresses() {
    let space = space();
    let everything = PageRange::new(0, 1 << 63).expect("a valid range");
    for (search, start) in [(Search::TopDown, END - PAGE), (Search::BottomUp, LOWEST)] {
        let found = space.find_free(1, everything, search);
        assert_eq!(found, Some(pages(start, 1)), "the size is rounded up");
        assert_eq!(space.find_free(0, everything, search), None);
        assert_eq!(space.find_free(u64::MAX, everything, search), None);
        assert_eq!(space.find_free(1 << 48, everything, search), None);
        assert_eq!(space.find_free(PAGE, pages(0, 1), search), None);
    }
}
