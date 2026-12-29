/*
 * @file rebuilding.rs
 * @brief Dumps that cannot be rebuilt, and those that barely can.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Dumps that cannot be rebuilt, and those that barely can.

use tailjump_core::inst::Gpr;
use tailjump_core::mem::{PageRange, Permissions};
use tailjump_elf::{Header, Segment, SegmentKind, WriteError, parse};
use tailjump_unpack::{Dump, Piece, Rebuilder, Region};
use tailjump_unpack_elf::{RebuildError, ReuseHeader, SynthesizeHeader};

use crate::packed::{INNER, dumped, hidden, load};

/// @brief The largest file of these tests.
const LIMIT: u64 = 1 << 20;

/// @brief Rebuilds with the header that is in the dump.
///
/// @param dump The dump.
///
/// @return The file.
///
/// @retval `Err(RebuildError)` It cannot be done.
fn reuse(dump: &Dump) -> Result<Vec<u8>, RebuildError> {
    ReuseHeader { limit: LIMIT }.rebuild(dump)
}

/// @brief The mapping of the hidden program.
///
/// @param dump The dump.
///
/// @return The region.
fn region(dump: &mut Dump) -> &mut Region {
    let regions = &mut dump.regions;
    let found = regions
        .iter_mut()
        .find(|region| region.range.start() == INNER);
    found.expect("it was mapped")
}

/// @brief Changes the bytes of the hidden program.
///
/// @param offset Where, from its start.
///
/// @param bytes The new ones.
///
/// @return The dump.
fn patched(offset: usize, bytes: &[u8]) -> Dump {
    let mut dump = dumped();
    let page = &mut region(&mut dump).pieces[0].bytes;
    page[offset..offset + bytes.len()].copy_from_slice(bytes);
    dump
}

/// @brief Changes the program header of the hidden program.
///
/// @param segment The new one.
///
/// @return What rebuilding with it gives.
///
/// @retval `Err(RebuildError)` It cannot be done.
fn with_segment(segment: Segment) -> Result<Vec<u8>, RebuildError> {
    reuse(&patched(64, &segment.to_bytes()))
}

#[test]
fn a_header_has_to_be_the_one_of_the_program() {
    assert_eq!(reuse(&dumped()), Ok(hidden()));
    for (offset, bytes) in [
        (0, &[0][..]),         // the magic
        (16, &[1]),            // e_type
        (18, &[3]),            // e_machine
        (24, &[0]),            // e_entry
        (32, &[0xff; 8]),      // e_phoff
        (54, &[1]),            // e_phentsize
        (56, &[0xff, 0xff]),   // e_phnum
        (56, &[0, 4]),         // more than there are, and outside
        (64, &[2]),            // p_type: no loaded segment
        (64 + 16, &[0, 0x10]), // p_vaddr of a program that cannot move
    ] {
        let result = reuse(&patched(offset, bytes));
        assert_eq!(result, Err(RebuildError::NoHeader), "{offset}");
    }
}

#[test]
fn a_program_that_can_move_is_where_it_is() {
    let bias = 0x1000_0000;
    let mut file = hidden();
    let mut header = Header::from_bytes(file[..64].try_into().expect("64 bytes"));
    header.e_type = Header::ET_DYN;
    header.e_entry -= bias / 0x100;
    let mut segment = Segment::from_bytes(file[64..120].try_into().expect("56 bytes"));
    segment.p_vaddr -= bias / 0x100;
    file[..64].copy_from_slice(&header.to_bytes());
    file[64..120].copy_from_slice(&segment.to_bytes());
    assert_eq!(reuse(&patched(0, &file[..120])), Ok(file));
}

#[test]
fn a_header_has_to_describe_the_memory() {
    let size = hidden().len() as u64;
    let missing = Err(RebuildError::NotMapped { segment: 0 });
    // The region has two pages.
    assert_eq!(with_segment(load(INNER, size, 0x2001, 5)), missing);
    assert_eq!(with_segment(load(INNER, size, u64::MAX, 5)), missing);
    assert_eq!(with_segment(load(INNER, size + 1, size, 5)), missing);
    // The program has a code byte at 127, the first one after a zero.
    let address = INNER + 127;
    assert_eq!(
        with_segment(load(INNER, 124, 0x2000, 5)),
        Err(RebuildError::NotZero {
            segment: 0,
            address
        })
    );

    let mut dump = dumped();
    region(&mut dump).permissions = Permissions::READ;
    assert_eq!(reuse(&dump), Err(RebuildError::Permissions { segment: 0 }));
}

#[test]
fn the_size_of_a_file_is_limited() {
    let size = hidden().len() as u64;
    let far = Segment {
        p_offset: 1 << 40,
        ..load(INNER + 0x1000, 16, 16, 5)
    };
    // The second program header does not exist in the original.
    let mut headers = load(INNER, size, size, 5).to_bytes().to_vec();
    headers.extend(far.to_bytes());
    let mut dump = patched(64, &headers);
    let page = &mut region(&mut dump).pieces[0].bytes;
    page[56] = 2;
    assert_eq!(
        reuse(&dump),
        Err(RebuildError::Write(WriteError::TooLarge {
            size: (1 << 40) + 16,
            limit: LIMIT
        }))
    );
    for result in [
        ReuseHeader { limit: 100 }.rebuild(&dumped()),
        SynthesizeHeader { limit: 100 }.rebuild(&dumped()),
        SynthesizeHeader { limit: 8200 }.rebuild(&dumped()),
    ] {
        let error = result.expect_err("too small");
        assert!(matches!(
            error,
            RebuildError::Write(WriteError::TooLarge { .. })
        ));
    }
}

#[test]
fn the_trampoline_is_erased_from_the_page_of_the_program() {
    let size = hidden().len();
    // Two instructions after the program, where there were zeros.
    let mut dump = patched(size, &[0xff, 0xe2]);
    let zeros = reuse(&dump).expect_err("the header says zeros");
    assert!(zeros.to_string().contains("zeros"), "{zeros}");
    let start = INNER + size as u64;
    dump.trampoline = Some(start..start + 2);
    assert_eq!(reuse(&dump), Ok(hidden()));

    let synthesized = SynthesizeHeader { limit: LIMIT }
        .rebuild(&dump)
        .expect("it fits");
    let expected = SynthesizeHeader { limit: LIMIT }.rebuild(&dumped());
    assert_eq!(Ok(synthesized), expected);
}

/// @brief A mapping with one page of a value.
///
/// @param start Its address.
///
/// @param pages Its size.
///
/// @param page Which one has the value.
///
/// @param value The value.
///
/// @return The region.
fn filled(start: u64, pages: u64, page: u64, value: u8) -> Region {
    Region {
        range: PageRange::new(start, pages * 4096).expect("valid"),
        permissions: Permissions::READ | Permissions::EXECUTE,
        pieces: vec![Piece {
            address: start + page * 4096,
            bytes: vec![value; 4096],
        }],
    }
}

#[test]
fn a_page_that_was_only_the_trampoline_is_left_out() {
    let mut dump = dumped();
    let rip = dump.cpu.rip();
    // One of its own, and two at the ends of others.
    for (region, trampoline, expected) in [
        (filled(0x10_0000, 1, 0, 7), 0x10_0000..0x10_1000, None),
        (
            filled(0x10_0000, 2, 0, 7),
            0x10_0000..0x10_1000,
            Some((0x10_1000, 0, 4096)),
        ),
        (
            filled(0x10_0000, 2, 1, 7),
            0x10_1000..0x10_2000,
            Some((0x10_0000, 0, 4096)),
        ),
        // Not all of it was the trampoline.
        (
            filled(0x10_0000, 1, 0, 7),
            0x10_0000..0x10_0004,
            Some((0x10_0000, 4096, 4096)),
        ),
    ] {
        dump.regions
            .retain(|region| region.range.start() != 0x10_0000);
        dump.regions.insert(0, region);
        dump.trampoline = Some(trampoline);
        let file = SynthesizeHeader { limit: LIMIT }
            .rebuild(&dump)
            .expect("it fits");
        let elf = parse(&file).expect("valid");
        assert_eq!(elf.header().e_entry, rip);
        let first = elf.segments()[0];
        let found =
            (first.p_vaddr < 0x20_0000).then_some((first.p_vaddr, first.p_filesz, first.p_memsz));
        assert_eq!(found, expected);
        let stack = elf.segments().last().expect("the stack");
        assert_eq!((stack.kind(), stack.p_flags), (SegmentKind::GnuStack, 6));
    }
}

#[test]
fn a_file_has_a_limit_of_segments() {
    let mut dump = dumped();
    dump.cpu.set_gpr(Gpr::Rsp, 0);
    dump.regions = (0..1170)
        .map(|index| filled(0x100_0000 + index * 0x2000, 1, 0, 0))
        .collect();
    let rebuilder = SynthesizeHeader { limit: LIMIT };
    assert_eq!(rebuilder.rebuild(&dump), Err(RebuildError::TooManyMappings));
    dump.regions.pop();
    let file = rebuilder.rebuild(&dump).expect("the most that Linux takes");
    assert_eq!(parse(&file).expect("valid").segments().len(), 1170);
}

#[test]
fn every_error_has_a_text() {
    for error in [
        RebuildError::NoHeader,
        RebuildError::SeveralHeaders,
        RebuildError::Initialization,
        RebuildError::NotMapped { segment: 1 },
        RebuildError::Permissions { segment: 1 },
        RebuildError::TooManyMappings,
        RebuildError::Write(WriteError::TooLarge { size: 2, limit: 1 }),
    ] {
        assert!(error.to_string().len() > 20, "{error}");
    }
}
