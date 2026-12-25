/*
 * @file image.rs
 * @brief What is mapped, with which permissions and with which bytes.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief What is mapped, with which permissions and with which bytes.

use tailjump_elf::{Header, Segment};
use tailjump_linux::binfmt::Extent;

use crate::build::{
    BASE, INTERPRETER, R, RW, RX, SIZE, W, X, bytes, file, fixed, loaded, maps, segment, stack,
};

/// @brief The text of the test programs.
///
/// @return The program header.
fn text() -> Segment {
    segment(RX, 0, BASE, (0x1800, 0x1800))
}

#[test]
fn contents_are_mapped_in_whole_pages() {
    let file = fixed(&[text(), segment(RW, 0x2345, BASE + 0x3345, (0x10, 0x10))]);
    let (space, image) = loaded(&file);
    assert_eq!(
        maps(&space),
        ["400000-402000 r-x 0", "403000-404000 rw- 2000"]
    );
    // The rest of the pages is what the file has there.
    assert_eq!(bytes(&space, BASE, 0x2000), file[..0x2000]);
    assert_eq!(bytes(&space, BASE + 0x3000, 0x1000), file[0x2000..0x3000]);
    assert_eq!(image.load_bias, 0);
    assert_eq!(image.entry, BASE + 0x200);
    assert_eq!(image.program_headers, BASE + 64);
    assert_eq!(
        image.code,
        Extent {
            start: BASE,
            end: BASE + 0x1800
        }
    );
    assert_eq!(
        image.data,
        Extent {
            start: BASE + 0x3345,
            end: BASE + 0x3355
        }
    );
    assert_eq!(image.program_break, BASE + 0x4000);
    assert_eq!(image.interpreter, None);
    assert_eq!(image.parts.len(), 2);
    // Nothing was written, so there is no copy of any page.
    assert_eq!(space.pages_in_use(), SIZE.div_ceil(4096));
}

#[test]
fn the_rest_of_a_writable_page_is_cleared() {
    let file = fixed(&[text(), segment(RW, 0x2000, BASE + 0x2000, (0x123, 0x2123))]);
    let (space, image) = loaded(&file);
    assert_eq!(
        maps(&space),
        [
            "400000-402000 r-x 0",
            "402000-403000 rw- 2000",
            "403000-405000 rw-"
        ]
    );
    assert_eq!(bytes(&space, BASE + 0x2000, 0x123), file[0x2000..0x2123]);
    assert_eq!(bytes(&space, BASE + 0x2123, 0x2edd), vec![0; 0x2edd]);
    assert_eq!(image.program_break, BASE + 0x5000);
    assert_eq!(image.data.end, BASE + 0x2123);
}

#[test]
fn zeros_inside_the_last_page_need_no_mapping() {
    let file = fixed(&[text(), segment(RW, 0x2000, BASE + 0x2000, (0x123, 0x200))]);
    let (space, _) = loaded(&file);
    assert_eq!(maps(&space).len(), 2);
    // The whole page is cleared, not only up to p_memsz.
    assert_eq!(bytes(&space, BASE + 0x2123, 0xedd), vec![0; 0xedd]);
}

#[test]
fn a_read_only_segment_keeps_the_bytes_of_the_file_and_gets_writable_zeros() {
    let file = fixed(&[text(), segment(R, 0x2000, BASE + 0x2000, (0x123, 0x2000))]);
    let (space, _) = loaded(&file);
    assert_eq!(
        maps(&space),
        [
            "400000-402000 r-x 0",
            "402000-403000 r-- 2000",
            "403000-404000 rw-"
        ]
    );
    assert_eq!(bytes(&space, BASE + 0x2000, 0x1000), file[0x2000..0x3000]);
}

#[test]
fn permissions_get_read_and_zeros_only_keep_execute() {
    for (flags, contents, zeros) in [
        (0, "---", "rw-"),
        (R, "r--", "rw-"),
        (W, "rw-", "rw-"),
        (X, "r-x", "rwx"),
        (RX, "r-x", "rwx"),
        (RW, "rw-", "rw-"),
        (W | X, "rwx", "rwx"),
    ] {
        let file = fixed(&[segment(flags, 0, BASE, (0x1000, 0x2000))]);
        let (_, image) = loaded(&file);
        let found: Vec<String> = image
            .parts
            .iter()
            .map(|part| part.mapping.permissions.to_string())
            .collect();
        assert_eq!(found, [contents, zeros], "{flags}");
    }
}

#[test]
fn a_segment_without_contents_starts_at_its_page() {
    let file = fixed(&[text(), segment(R, 7, BASE + 0x2345, (0, 0x1800))]);
    let (space, _) = loaded(&file);
    assert_eq!(maps(&space), ["400000-402000 r-x 0", "402000-404000 rw-"]);
    // Without contents and without memory it only has to be an address.
    let nothing = segment(R, 7, 0x10, (0, 0));
    let (space, image) = loaded(&fixed(&[text(), nothing]));
    assert_eq!(maps(&space), ["400000-402000 r-x 0"]);
    assert_eq!(image.parts.len(), 1);
}

#[test]
fn later_segments_replace_earlier_ones() {
    let mut second = segment(RW, 0x1800, BASE + 0x1800, (0x900, 0x900));
    second.p_align = 1;
    let file = fixed(&[text(), second]);
    let (space, _) = loaded(&file);
    assert_eq!(
        maps(&space),
        ["400000-401000 r-x 0", "401000-403000 rw- 1000"]
    );

    let file = fixed(&[second, text()]);
    let (space, _) = loaded(&file);
    assert_eq!(
        maps(&space),
        ["400000-402000 r-x 0", "402000-403000 rw- 2000"]
    );

    // Zeros replace contents too.
    let whole = segment(RX, 0, BASE, (0x5000, 0x5000));
    let zeros = segment(RW, 0x4000, BASE + 0x1000, (0x100, 0x2100));
    let (space, _) = loaded(&fixed(&[whole, zeros]));
    assert_eq!(
        maps(&space),
        [
            "400000-401000 r-x 0",
            "401000-402000 rw- 4000",
            "402000-404000 rw-",
            "404000-405000 r-x 4000"
        ]
    );
}

#[test]
fn pages_past_the_end_of_the_file_are_mapped_and_not_readable() {
    let file = fixed(&[segment(R, 0, BASE, (0x8000, 0x8000))]);
    let (space, _) = loaded(&file);
    assert_eq!(maps(&space), ["400000-408000 r-- 0"]);
    // The last page of the file is completed with zeros.
    assert_eq!(bytes(&space, BASE + SIZE as u64, 0xf80), vec![0; 0xf80]);
    assert!(space.peek(BASE + 0x6000, &mut [0]).is_err());
}

#[test]
fn the_last_segment_with_the_table_gives_its_address() {
    let far = BASE + 0x20_0000;
    let (_, image) = loaded(&fixed(&[text(), segment(R, 0, far, (0x400, 0x400))]));
    assert_eq!(image.program_headers, far + 64);
    // If no segment has it, the kernel gives the bias.
    let (_, image) = loaded(&fixed(&[segment(R, 0x1000, BASE, (0x10, 0x10))]));
    assert_eq!(image.program_headers, 0);
    assert_eq!(
        image.code,
        Extent {
            start: u64::MAX,
            end: 0
        }
    );
}

#[test]
fn the_last_stack_header_decides() {
    for (headers, executable) in [
        (vec![], false),
        (vec![stack(RW)], false),
        (vec![stack(X)], true),
        (vec![stack(X), stack(RW)], false),
        (vec![stack(RW), stack(RX)], true),
    ] {
        let mut segments = vec![text()];
        segments.extend(headers);
        let (_, image) = loaded(&fixed(&segments));
        assert_eq!(image.executable_stack, executable);
    }
}

#[test]
fn the_interpreter_is_named_and_not_loaded() {
    let (space, image) = loaded(&file(Header::ET_EXEC, true, &[text()]));
    assert_eq!(image.interpreter.as_deref(), Some(INTERPRETER));
    assert_eq!(maps(&space).len(), 1);
}

#[test]
fn a_file_without_segments_maps_nothing() {
    let (space, image) = loaded(&fixed(&[stack(RW)]));
    assert_eq!(space.mappings().count(), 0);
    assert_eq!(image.parts, []);
    assert_eq!(image.program_break, 0);
}

#[test]
fn the_section_table_is_not_read() {
    let original = fixed(&[text()]);
    let (space, image) = loaded(&original);
    for value in [0, 0xff] {
        let mut copy = original.clone();
        copy[40..48].fill(value);
        copy[58..64].fill(value);
        let (other, same) = loaded(&copy);
        assert_eq!(image, same);
        assert_eq!(maps(&space), maps(&other));
        assert_eq!(bytes(&other, BASE, 0x2000), copy[..0x2000]);
    }
}

#[test]
fn a_terabyte_of_zeros_is_free() {
    for flags in [R, RW] {
        let zeros = segment(flags, 0x2000, BASE + 0x2000, (0x123, 1 << 40));
        let (space, image) = loaded(&fixed(&[text(), zeros]));
        // The file and at most the page that was cleared in part.
        assert!(space.pages_in_use() <= SIZE.div_ceil(4096) + 1);
        assert_eq!(bytes(&space, BASE + (1 << 39), 64), [0; 64]);
        assert_eq!(image.program_break, BASE + 0x2000 + (1 << 40));
    }
}
