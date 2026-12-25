/*
 * @file range.rs
 * @brief Ranges, bounds and permissions.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Ranges, bounds and permissions.

use tailjump_core::mem::{
    Access, Bounds, BoundsError, PAGE_SIZE, PageRange, Paging, Permissions, RangeError,
};

use crate::support::{END, LOWEST, PAGE, pages, space};

#[test]
fn a_range_is_made_of_whole_pages() {
    assert_eq!(PAGE_SIZE, PAGE);
    assert_eq!(PageRange::new(1, PAGE), Err(RangeError::Unaligned));
    assert_eq!(PageRange::new(PAGE, 0xfff), Err(RangeError::Unaligned));
    assert_eq!(PageRange::new(0x800, 0x800), Err(RangeError::Unaligned));
    assert_eq!(PageRange::new(PAGE, 0), Err(RangeError::Empty));
    assert_eq!(pages(0x1000, 2).to_string(), "0x1000-0x3000");
    let range = PageRange::new(0, PAGE).expect("page zero is a page");
    assert!(range.contains(0) && range.contains(0xfff) && !range.contains(PAGE));
}

#[test]
fn a_range_does_not_wrap_around() {
    let top = 0_u64.wrapping_sub(PAGE);
    assert_eq!(PageRange::new(top, PAGE), Err(RangeError::Overflow));
    assert_eq!(PageRange::new(PAGE, top), Err(RangeError::Overflow));
    let highest = PageRange::new(top - PAGE, PAGE).expect("it ends at the last page");
    assert_eq!(highest.end(), top);
}

#[test]
fn covering_rounds_both_ends_outwards() {
    assert_eq!(PageRange::covering(0x1fff, 1), Ok(pages(0x1000, 1)));
    assert_eq!(PageRange::covering(0x1fff, 2), Ok(pages(0x1000, 2)));
    assert_eq!(PageRange::covering(0x1000, PAGE), Ok(pages(0x1000, 1)));
    assert_eq!(PageRange::covering(0x1000, 0), Err(RangeError::Empty));
    assert_eq!(
        PageRange::covering(u64::MAX, 1),
        Err(RangeError::Overflow),
        "the end is 2^64"
    );
    assert_eq!(PageRange::covering(u64::MAX, 2), Err(RangeError::Overflow));
    assert_eq!(
        PageRange::covering(u64::MAX - PAGE, 2),
        Err(RangeError::Overflow),
        "the end does not overflow and rounding it does"
    );
}

#[test]
fn ranges_that_touch_have_nothing_in_common() {
    let range = pages(0x3000, 3);
    assert_eq!(range.intersection(&pages(0x1000, 2)), None);
    assert_eq!(range.intersection(&pages(0x6000, 1)), None);
    assert_eq!(
        range.intersection(&pages(0x1000, 3)),
        Some(pages(0x3000, 1))
    );
    assert_eq!(
        range.intersection(&pages(0x4000, 9)),
        Some(pages(0x4000, 2))
    );
}

#[test]
fn the_usable_range_is_inside_the_lower_half() {
    for (paging, end) in [(Paging::FourLevel, 1 << 47), (Paging::FiveLevel, 1 << 56)] {
        assert_eq!(paging.lower_half_end(), end);
        let whole = PageRange::new(0, end).expect("a valid range");
        let bounds = Bounds::new(paging, whole).expect("the whole half can be used");
        assert_eq!((bounds.paging(), bounds.usable()), (paging, whole));
        let more = PageRange::new(0, end + PAGE).expect("a valid range");
        assert_eq!(Bounds::new(paging, more), Err(BoundsError));
    }
    assert_eq!(space().bounds().usable().start(), LOWEST);
    assert_eq!(space().bounds().usable().end(), END);
}

#[test]
fn each_access_needs_its_own_permission() {
    let all = [
        (Permissions::READ, Access::Read, "r--"),
        (Permissions::WRITE, Access::Write, "-w-"),
        (Permissions::EXECUTE, Access::Execute, "--x"),
    ];
    for (permission, access, text) in all {
        assert_eq!(permission.to_string(), text);
        for (_, other, _) in all {
            assert_eq!(permission.allow(other), access == other);
        }
        assert!(!Permissions::NONE.allow(access));
    }
    assert_eq!(Permissions::NONE.to_string(), "---");
    assert_eq!(Permissions::default(), Permissions::NONE);
}
