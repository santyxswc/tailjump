/*
 * @file load.rs
 * @brief Fuzzes the loader with arbitrary files and tight limits.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Fuzzes the loader with arbitrary files and tight limits.

#![no_main]

use libfuzzer_sys::fuzz_target;
use tailjump_core::mem::{Access, AddressSpace, Limits, PAGE_SIZE, Permissions};
use tailjump_elf::{Elf, parse};
use tailjump_fuzz::check_text;
use tailjump_linux::binfmt::{Image, Layout, load};

/// @brief Little enough for a file to reach every limit: the longest input has
/// 18 pages.
const TIGHT: Limits = Limits {
    pages: 16,
    mapping_size: 1 << 40,
    mappings: 8,
    object_size: 1 << 16,
    objects: 1,
};
/// @brief Enough for every input. A file has at most 1170 segments, and each
/// one splits a mapping and adds two.
const WIDE: Limits = Limits {
    pages: 2048,
    mapping_size: u64::MAX,
    mappings: 4096,
    object_size: 1 << 20,
    objects: 1,
};

/// @brief Asserts that the mappings are whole pages, in bounds, in order and
/// readable if they are writable or executable.
///
/// @param space The memory after a load.
fn check_mappings(space: &AddressSpace) {
    let usable = space.bounds().usable();
    let mut end = 0;
    for mapping in space.mappings() {
        let range = mapping.range;
        assert_eq!(
            (range.start() % PAGE_SIZE, range.size() % PAGE_SIZE),
            (0, 0)
        );
        assert_eq!(usable.intersection(&range), Some(range));
        assert!(end <= range.start());
        end = range.end();
        assert!(
            mapping.permissions == Permissions::NONE || mapping.permissions.allow(Access::Read)
        );
    }
}

/// @brief Asserts that the first and the last byte that each segment takes from
/// the file are in memory, unless a later segment replaced them.
///
/// @param data The file.
///
/// @param elf Its headers.
///
/// @param space The memory.
///
/// @param image The image.
fn check_contents(data: &[u8], elf: &Elf<'_>, space: &AddressSpace, image: &Image) {
    for (index, part) in image.parts.iter().enumerate() {
        let segment = &elf.segments()[part.segment];
        if part.mapping.backing.object().is_none() {
            continue;
        }
        let address = image.load_bias.wrapping_add(segment.p_vaddr);
        for inside in [0, segment.p_filesz - 1] {
            let place = address + inside;
            let replaced = image.parts[index + 1..]
                .iter()
                .any(|later| later.mapping.range.contains(place));
            let offset = usize::try_from(segment.p_offset + inside).ok();
            if let Some(expected) = offset.and_then(|at| data.get(at))
                && !replaced
            {
                let mut found = [0];
                assert_eq!(space.peek(place, &mut found), Ok(()));
                assert_eq!(found[0], *expected);
            }
        }
    }
}

/// @brief Loads a file and asserts what always holds.
///
/// @param data The file.
///
/// @param elf Its headers.
///
/// @param layout The layout.
///
/// @param limits The limits.
///
/// @return The image.
///
/// @retval `Err` It does not load. The value says whether Linux would kill the
/// process.
fn check(data: &[u8], elf: &Elf<'_>, layout: &Layout, limits: Limits) -> Result<Image, bool> {
    let bounds = layout.bounds().expect("the layout is valid");
    let mut space = AddressSpace::new(bounds, limits);
    let result = load(data, elf, &mut space, layout);
    assert!(space.pages_in_use() <= limits.pages);
    assert!(space.mappings().count() <= limits.mappings);
    match result {
        Ok(image) => {
            check_mappings(&space);
            check_contents(data, elf, &space, &image);
            Ok(image)
        }
        Err(error) => {
            check_text(&error);
            // A failure leaves nothing behind.
            assert_eq!((space.mappings().count(), space.pages_in_use()), (0, 0));
            Err(error.is_kill())
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let Ok(elf) = parse(data) else {
        return;
    };
    for layout in [Layout::FOUR_LEVEL, Layout::FIVE_LEVEL] {
        let wide = check(data, &elf, &layout, WIDE);
        // No input exceeds the wide limits.
        assert_ne!(wide, Err(false));
        // Limits never change the result, they only prevent it.
        let tight = check(data, &elf, &layout, TIGHT);
        assert!(tight == wide || tight == Err(false));
        // The headers predict every failure but those that depend on the base.
        if elf.load_check(&layout.load_limits()).is_err() {
            assert_eq!(wide, Err(true));
        }
    }
});
