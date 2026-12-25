/*
 * @file placement.rs
 * @brief Where position-independent files go.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Where position-independent files go.

use tailjump_core::mem::{Backing, Overlap, PageRange, Paging, Permissions};
use tailjump_elf::{Header, Segment, parse};
use tailjump_linux::binfmt::{Image, Layout, LoadError, load};

use crate::build::{R, RW, RX, file, load_with, segment, space};

/// @brief `mmap_base` of the default layout.
const TOP: u64 = 0x7fff_f7ff_f000;
/// @brief The page of `ELF_ET_DYN_BASE` and the next one.
const DYNAMIC: u64 = 0x5555_5555_4000;

/// @brief Loads a position-independent file.
///
/// @param interpreter Whether it has one.
///
/// @param layout The layout.
///
/// @param segments The program headers.
///
/// @return The image.
///
/// @retval `Err` The loader fails.
fn place(interpreter: bool, layout: &Layout, segments: &[Segment]) -> Result<Image, LoadError> {
    let file = file(Header::ET_DYN, interpreter, segments);
    load_with(&file, layout).map(|(_, image)| image)
}

/// @brief Load bias with the default layout.
///
/// @param interpreter Whether there is an interpreter.
///
/// @param segments The program headers.
///
/// @return The bias.
fn bias(interpreter: bool, segments: &[Segment]) -> u64 {
    place(interpreter, &Layout::default(), segments)
        .expect("the file should load")
        .load_bias
}

/// @brief Text and data, three pages from start to end.
///
/// @param align `p_align` of both.
///
/// @return The program headers.
fn program(align: u64) -> [Segment; 2] {
    [
        segment(RX, 0, 0, (0x1000, 0x1000)),
        segment(RW, 0x1000, 0x1000, (0x10, 0x1010)),
    ]
    .map(|segment| Segment {
        p_align: align,
        ..segment
    })
}

#[test]
fn with_an_interpreter_the_base_is_fixed() {
    let image = place(true, &Layout::default(), &program(0x1000)).unwrap();
    assert_eq!(image.load_bias, DYNAMIC);
    assert_eq!(image.entry, DYNAMIC + 0x200);
    assert_eq!(image.program_headers, DYNAMIC + 64);
    assert_eq!(image.code.start, DYNAMIC);
    assert_eq!(image.program_break, DYNAMIC + 0x3000);
    // ELF_PAGESTART(load_bias - vaddr) rounds down after the subtraction, so
    // an address inside a page puts the image one page lower.
    let shifted = [segment(RX, 0x234, 0x1_0234, (0x10, 0x10))];
    assert_eq!(bias(true, &shifted), DYNAMIC - 0x1_1000);
}

#[test]
fn without_one_the_image_ends_at_the_mmap_base() {
    let image = place(false, &Layout::default(), &program(0x1000)).unwrap();
    assert_eq!(image.load_bias, TOP - 0x3000);
    // The heap is where the program would be if it had an interpreter.
    assert_eq!(image.program_break, 0x5555_5555_5000);
}

#[test]
fn large_alignments_round_the_base_down() {
    for align in [0x4000, 0x20_0000, 1 << 30] {
        assert_eq!(bias(true, &program(align)), DYNAMIC & !(align - 1));
        assert_eq!(bias(false, &program(align)), (TOP - 0x3000) & !(align - 1));
    }
    // The largest one counts, and those that are not powers of two do not.
    let mut mixed = program(0x4000);
    mixed[1].p_align = 0x20_0000;
    assert_eq!(bias(true, &mixed), DYNAMIC & !0x1f_ffff);
    mixed[1].p_align = 0x20_0001;
    assert_eq!(bias(true, &mixed), DYNAMIC & !0x3fff);
}

#[test]
fn without_a_valid_alignment_the_base_is_not_rounded() {
    // The low bits of ELF_ET_DYN_BASE are 0xaaa, and they survive until the
    // bias is rounded.
    let at =
        |offset| [segment(RX, offset, offset, (0x10, 0x10))].map(|s| Segment { p_align: 0, ..s });
    assert_eq!(bias(true, &at(0xaaa)), DYNAMIC);
    assert_eq!(bias(true, &at(0xaab)), DYNAMIC - 0x1000);
}

#[test]
fn a_first_segment_without_contents_means_base_0() {
    let first = segment(RW, 0, 0, (0, 0));
    let text = segment(RX, 0, 0x20_0000, (0x1000, 0x1000));
    assert_eq!(bias(false, &[first, text]), 0);
    assert_eq!(bias(true, &[first, text]), DYNAMIC);
}

#[test]
fn descending_segments_count_from_the_first() {
    let [text, data] = program(0x1000);
    // The range of three pages starts at the data, and the text goes below.
    assert_eq!(bias(false, &[data, text]), TOP - 0x3000 - 0x1000);
}

#[test]
fn holes_do_not_need_a_mapping() {
    let far = segment(RW, 0x1000, 1 << 40, (0x10, 0x10));
    let file = file(
        Header::ET_DYN,
        false,
        &[segment(RX, 0, 0, (0x1000, 0x1000)), far],
    );
    let (space, image) = load_with(&file, &Layout::default()).unwrap();
    assert_eq!(image.load_bias, TOP - (1 << 40) - 0x1000);
    assert_eq!(space.mappings().count(), 2);
}

#[test]
fn five_levels_are_used_if_the_first_address_is_not_a_multiple_of_the_page() {
    let layout = Layout::FIVE_LEVEL;
    let above = layout.task_size() - layout.map_window;
    let at = |offset| place(false, &layout, &[segment(RX, offset, offset, (0x10, 0x10))]);
    assert_eq!(at(0).unwrap().load_bias, TOP - 0x1000);
    assert_eq!(at(0x40).unwrap().load_bias, TOP - 0x1000 + above);
    // A large alignment makes the kernel search without that hint. The bias is
    // rounded down after subtracting the address, which costs a page.
    let aligned = Segment {
        p_align: 0x4000,
        ..segment(RX, 0x40, 0x40, (0x10, 0x10))
    };
    let image = place(false, &layout, &[aligned]).unwrap();
    assert_eq!(image.load_bias, ((TOP - 0x1000) & !0x3fff) - 0x1000);
    // With an interpreter nothing changes.
    assert_eq!(
        place(true, &layout, &program(0x1000)).unwrap().load_bias,
        DYNAMIC
    );
}

#[test]
fn what_is_mapped_is_avoided_or_reported() {
    let layout = Layout::default();
    let taken = PageRange::new(TOP - 0x1000, 0x1000).unwrap();
    let file = file(Header::ET_DYN, false, &program(0x1000));
    let elf = parse(&file).unwrap();
    let mut memory = space(&layout);
    memory
        .map(
            taken,
            Permissions::READ,
            Backing::Anonymous,
            Overlap::Refuse,
        )
        .unwrap();
    let image = load(&file, &elf, &mut memory, &layout).unwrap();
    assert_eq!(image.load_bias, TOP - 0x4000);

    // A fixed base does not move.
    let file = self::file(Header::ET_DYN, true, &program(0x1000));
    let elf = parse(&file).unwrap();
    let taken = PageRange::new(DYNAMIC + 0x2000, 0x1000).unwrap();
    memory
        .map(
            taken,
            Permissions::READ,
            Backing::Anonymous,
            Overlap::Refuse,
        )
        .unwrap();
    let result = load(&file, &elf, &mut memory, &layout);
    assert_eq!(
        result,
        Err(LoadError::Occupied {
            segment: 0,
            address: DYNAMIC
        })
    );
}

#[test]
fn a_low_mmap_base_falls_back_to_the_bottom_up_search() {
    let layout = Layout {
        mmap_base: 0x1_2000,
        ..Layout::default()
    };
    let third = layout.map_window.div_euclid(3).next_multiple_of(0x1000);
    let image = place(false, &layout, &program(0x1000)).unwrap();
    assert_eq!(image.load_bias, third);
    // Two pages fit below it.
    let small = [segment(R, 0, 0, (0x1000, 0x1000))];
    assert_eq!(place(false, &layout, &small).unwrap().load_bias, 0x1_1000);
}

#[test]
fn the_layouts_differ_in_the_task_size() {
    assert_eq!(Layout::default(), Layout::FOUR_LEVEL);
    assert_eq!(Layout::FOUR_LEVEL.task_size(), 0x7fff_ffff_f000);
    assert_eq!(Layout::FIVE_LEVEL.task_size(), (1 << 56) - 0x1000);
    for layout in [Layout::FOUR_LEVEL, Layout::FIVE_LEVEL] {
        let limits = layout.load_limits();
        assert_eq!(
            (limits.task_size, limits.map_window),
            (layout.task_size(), layout.map_window)
        );
        let bounds = layout.bounds().unwrap();
        assert_eq!(bounds.usable().start(), 0x1_0000);
        assert_eq!(bounds.usable().end(), layout.task_size());
        assert_eq!(bounds.paging(), layout.paging);
    }
    // The minimum is rounded up, and it can leave nothing.
    let layout = |minimum_address| Layout {
        minimum_address,
        ..Layout::default()
    };
    assert_eq!(layout(1).bounds().unwrap().usable().start(), 0x1000);
    assert_eq!(layout(0x7fff_ffff_f000).bounds(), None);
    assert_eq!(layout(u64::MAX).bounds(), None);
    assert_eq!(Layout::FIVE_LEVEL.paging, Paging::FiveLevel);
}
