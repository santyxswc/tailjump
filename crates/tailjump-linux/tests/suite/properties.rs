/*
 * @file properties.rs
 * @brief What holds for every file that loads.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief What holds for every file that loads.

use std::collections::BTreeMap;

use tailjump_core::mem::PAGE_SIZE;
use tailjump_elf::{Elf, Header, Segment, SegmentKind, parse};
use tailjump_linux::binfmt::{Layout, LoadError, load};

use crate::build::{BASE, LIMITS, SIZE, file, space, stack};
use crate::random::Random;

/// @brief Files that are generated.
const FILES: usize = 6_000;

/// @brief Values that sit at the edge of something.
const EDGES: [u64; 16] = [
    0,
    1,
    0xaaa,
    0xfff,
    0x1000,
    0x1001,
    0x1_0000,
    BASE,
    1 << 40,
    0x5555_5555_4000,
    0x7fff_f7ff_e000,
    0x7fff_ffff_e000,
    0x7fff_ffff_f000,
    1 << 55,
    1 << 63,
    u64::MAX,
];

/// @brief Makes a `PT_LOAD` that is often valid.
///
/// @param random Source of the numbers.
///
/// @return The program header.
fn random_segment(random: &mut Random) -> Segment {
    let page = random.below(6) as u64 * PAGE_SIZE;
    let inside = random.pick(&[0, 0, 0x80, 0xfff]);
    let sizes = [0, 1, 0x80, 0xf80, 0x1000, 0x1800, 0x3000];
    let contents = random.pick(&sizes);
    let mut segment = Segment {
        p_type: SegmentKind::Load.to_raw(),
        p_flags: u32::try_from(random.below(8)).expect("three bits"),
        p_offset: page + inside,
        p_vaddr: BASE + random.below(12) as u64 * PAGE_SIZE + inside,
        p_filesz: contents,
        p_memsz: contents + random.pick(&[0, 0, 1, 0x1000, 0x2345, 1 << 40]),
        p_align: random.pick(&[0, 1, 3, 0x1000, 0x4000, 0x6_0000, 1 << 46, 1 << 62]),
        ..Segment::default()
    };
    // One in four has a value from the edges.
    let value = random.pick(&EDGES);
    match random.below(16) {
        0 => segment.p_vaddr = value,
        1 => segment.p_memsz = value,
        2 => segment.p_filesz = value,
        3 => segment.p_offset = value,
        _ => {}
    }
    segment
}

/// @brief Asserts what holds for every image, and that the file is where its
/// headers say.
///
/// @param data The file.
///
/// @param elf Its headers.
///
/// @param layout The layout.
///
/// @return Nothing if it loads.
///
/// @retval `Err` The error of the loader, which has left nothing behind.
fn check(data: &[u8], elf: &Elf<'_>, layout: &Layout) -> Result<(), LoadError> {
    let mut memory = space(layout);
    let image = match load(data, elf, &mut memory, layout) {
        Ok(image) => image,
        Err(error) => {
            assert_eq!((memory.mappings().count(), memory.pages_in_use()), (0, 0));
            assert_ne!(error.to_string(), "");
            return Err(error);
        }
    };
    let usable = memory.bounds().usable();
    let mut end = 0;
    for mapping in memory.mappings() {
        let range = mapping.range;
        assert!(range.start().is_multiple_of(PAGE_SIZE) && range.size().is_multiple_of(PAGE_SIZE));
        assert_eq!(usable.intersection(&range), Some(range));
        assert!(end <= range.start(), "mappings overlap");
        end = range.end();
    }
    // At most the file and one copied page for each segment.
    assert!(memory.pages_in_use() <= data.len().div_ceil(4096) + elf.segments().len());

    // The last part that covers an address says what is there.
    let segments = elf.segments();
    for address in image.parts.iter().flat_map(|part| {
        let range = part.mapping.range;
        [
            range.start(),
            range.start() + 0x7f,
            range.start() + 0xffe,
            range.end() - 1,
        ]
    }) {
        let part = image
            .parts
            .iter()
            .rfind(|part| part.mapping.range.contains(address))
            .expect("the address is of a part");
        let segment = &segments[part.segment];
        let inside = address.wrapping_sub(segment.p_vaddr.wrapping_add(image.load_bias));
        let mut found = [0];
        let readable = memory.peek(address, &mut found).is_ok();
        if part.mapping.backing.object().is_none() {
            assert_eq!((readable, found), (true, [0]));
        } else if inside < segment.p_filesz {
            let offset = segment.p_offset + inside;
            let pages = (data.len() as u64).next_multiple_of(PAGE_SIZE);
            assert_eq!(readable, offset < pages, "{address:#x}");
            let expected = usize::try_from(offset).ok().and_then(|at| data.get(at));
            assert_eq!(found[0], expected.copied().unwrap_or(0), "{address:#x}");
        }
    }
    Ok(())
}

#[test]
fn random_files_load_as_their_headers_say() {
    let mut random = Random::new(0x2026_1225_0000_0001);
    let mut results: BTreeMap<String, usize> = BTreeMap::new();
    for _ in 0..FILES {
        let mut segments: Vec<Segment> = (0..=random.below(4))
            .map(|_| random_segment(&mut random))
            .collect();
        if random.below(4) == 0 {
            segments.push(stack(1));
        }
        let kind = random.pick(&[Header::ET_EXEC, Header::ET_DYN]);
        let mut data = file(kind, random.below(2) == 0, &segments);
        if random.below(8) == 0 {
            data.truncate(0x1000 + random.below(SIZE - 0x1000));
        }
        let elf = parse(&data).expect("the headers are complete");
        let layout = random.pick(&[Layout::FOUR_LEVEL, Layout::FIVE_LEVEL]);
        let name = match check(&data, &elf, &layout) {
            Ok(()) => "loads".to_owned(),
            Err(error) => format!("{error:?}")
                .chars()
                .take_while(char::is_ascii_alphanumeric)
                .collect(),
        };
        *results.entry(name).or_default() += 1;
    }
    println!("{results:#?}");
    // The generator is only useful if it reaches everything.
    assert!(results["loads"] > FILES / 4, "{results:?}");
    for name in ["Failure", "Unmappable"] {
        assert!(results[name] >= 10, "{results:?}");
    }
    assert!(
        !results.contains_key("Limit"),
        "{results:?} with {LIMITS:?}"
    );
}
