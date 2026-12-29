/*
 * @file dynamic.rs
 * @brief Reads dynamic sections, honest and not.
 * @author Santiago Caicedo
 * @date 2026-12-29
 * @since 1.1.0
 * @copyright Apache-2.0
 */

//! @brief Reads dynamic sections, honest and not.

use tailjump_elf::{Dynamic, Header, Segment, SegmentKind, parse};

use crate::build::{Image, R, RW, RX, load};

/// @brief Where the dynamic section is in the file.
const OFFSET: usize = 0x1100;
/// @brief Where it is in memory.
const ADDRESS: u64 = 0x5100;
/// @brief Where the initialization is.
const INIT: u64 = 0x40;

/// @brief Writes entries.
///
/// @param entries The tags and the values.
///
/// @return The bytes, without `DT_NULL`.
fn table(entries: &[(u64, u64)]) -> Vec<u8> {
    let words = entries.iter().flat_map(|(tag, value)| [*tag, *value]);
    words.flat_map(u64::to_le_bytes).collect()
}

/// @brief A library whose dynamic section has some entries. Its offset in
/// `PT_DYNAMIC` is wrong.
///
/// @param entries The entries.
///
/// @return The file.
fn library(entries: &[(u64, u64)]) -> Image {
    let mut image = Image::new(vec![
        load(0, 0, 0x200, RX),
        load(0x1000, 0x5000, 0x800, RW),
        Segment {
            p_type: SegmentKind::Dynamic.to_raw(),
            p_flags: R,
            p_offset: 0x10,
            p_vaddr: ADDRESS,
            ..Segment::default()
        },
    ]);
    image.header.e_type = Header::ET_DYN;
    image.header.e_entry = 0;
    image.data.push((OFFSET, table(entries)));
    image
}

/// @brief Reads the dynamic section of a file and says whether it is a library.
///
/// @param image The file.
///
/// @return Both, or `None` if there is no section.
fn read(image: &Image) -> Option<(Dynamic, bool)> {
    let file = image.bytes();
    let elf = parse(&file).expect("the file should be accepted");
    let dynamic = Dynamic::read(&file, &elf)?;
    let library = dynamic.is_library(&elf);
    Some((dynamic, library))
}

#[test]
fn the_section_is_found_by_its_address() {
    let (dynamic, library) =
        read(&library(&[(Dynamic::NEEDED, 1), (Dynamic::INIT, INIT)])).expect("it has one");
    assert!(library);
    assert_eq!(dynamic.value(Dynamic::INIT), Some(INIT));
    assert_eq!(dynamic.position(Dynamic::INIT), Some(1));
    assert_eq!(dynamic.value(Dynamic::SONAME), None);
}

#[test]
fn the_last_of_two_entries_counts_and_nothing_after_the_end_does() {
    let entries = [
        (Dynamic::INIT, 1),
        (Dynamic::INIT, 2),
        (0, 0),
        (Dynamic::INIT, 3),
    ];
    let dynamic = Dynamic::from_bytes(&table(&entries));
    assert_eq!(dynamic.value(Dynamic::INIT), Some(2));
    // Half an entry is none, and the end is not needed.
    let bytes = table(&entries);
    assert_eq!(
        Dynamic::from_bytes(&bytes[..31]).value(Dynamic::INIT),
        Some(1)
    );
    assert_eq!(Dynamic::from_bytes(&[]).value(Dynamic::INIT), None);
}

#[test]
fn a_section_outside_the_contents_is_not_read() {
    let mut nowhere = library(&[(Dynamic::INIT, INIT)]);
    for address in [0x4fff, 0x5800, u64::MAX] {
        nowhere.segments[2].p_vaddr = address;
        assert_eq!(read(&nowhere), None, "{address:#x}");
    }
    let mut none = library(&[(Dynamic::INIT, INIT)]);
    none.segments[2].p_type = SegmentKind::Note.to_raw();
    assert_eq!(read(&none), None);
}

#[test]
fn only_what_nobody_could_start_as_a_program_is_a_library() {
    let init = (Dynamic::INIT, INIT);
    let named = library(&[(Dynamic::SONAME, 1), init]);
    let is_library = |image: &Image| read(image).expect("it has a section").1;
    assert!(is_library(&named));

    let mut at_init = named.clone();
    at_init.header.e_entry = INIT;
    assert!(is_library(&at_init));

    let mut elsewhere = named.clone();
    elsewhere.header.e_entry = INIT + 1;
    assert!(!is_library(&elsewhere), "it has another place to start");

    let mut fixed = named.clone();
    fixed.header.e_type = Header::ET_EXEC;
    assert!(!is_library(&fixed));

    let mut interpreter = named;
    interpreter.push(Segment {
        p_type: SegmentKind::Interp.to_raw(),
        p_offset: 0x1700,
        p_filesz: 4,
        ..Segment::default()
    });
    interpreter.data.push((0x1700, b"/ld\0".to_vec()));
    assert!(!is_library(&interpreter));

    // A static program that is position independent has no name and no needs.
    assert!(!is_library(&library(&[init])));
    assert!(!is_library(&library(&[(Dynamic::NEEDED, 1)])));
    let flag = (Dynamic::FLAGS_1, Dynamic::PIE);
    assert!(!is_library(&library(&[(Dynamic::NEEDED, 1), init, flag])));
}
