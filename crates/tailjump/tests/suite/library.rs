/*
 * @file library.rs
 * @brief Unpacks shared libraries.
 * @author Santiago Caicedo
 * @date 2026-12-29
 * @since 1.1.0
 * @copyright Apache-2.0
 */

//! @brief Unpacks shared libraries.

use tailjump::{
    Doubt, NoRun, Observation, Outcome, StartAs, UnpackOptions, UnpackVerdict, Unpacking, unpack,
    unpack_as,
};

use crate::library_packer::{INIT, LibraryPacker, STUB, headers, library};

/// @brief Unpacks a file with the options by default.
///
/// @param file The file.
///
/// @return What was found.
fn find(file: &[u8]) -> Unpacking {
    unpack(file, &UnpackOptions::default()).expect("it starts")
}

/// @brief Checks that nothing was confirmed and there is no file.
///
/// @param packer The packer.
///
/// @return What is missing.
fn doubt(packer: &LibraryPacker) -> Doubt {
    let found = find(&packer.pack());
    assert!(!found.accepted && found.file.is_none(), "{found:#?}");
    match found.verdict {
        UnpackVerdict::Inconclusive { reason, .. } => reason,
        other => panic!("it is {other:?}"),
    }
}

#[test]
fn the_library_is_the_original_one() {
    for way_out in [None, Some(3)] {
        let packer = LibraryPacker {
            way_out,
            ..LibraryPacker::honest()
        };
        let found = find(&packer.pack());
        let record = found.library.as_ref().expect("it is a library");
        assert_eq!(record.decided_by, "file");
        assert!(record.returned);
        assert_eq!(record.init.0, record.base.0 + u64::from(STUB));
        assert_eq!(found.outcome, Outcome::HandedOff);
        assert_eq!(found.packer_type.as_deref(), Some("IV"));
        let UnpackVerdict::Confirmed { address, .. } = found.verdict else {
            panic!("{found:#?}");
        };
        assert_eq!(address.0, record.base.0 + u64::from(INIT));
        let file = found.file.expect("there is one");
        assert_eq!(file.init.map(|init| init.0), Some(INIT.into()));
        assert_eq!((file.entry.0, file.header), (0, "original"));
        assert_eq!(file.contents, library(&packer.code));
    }
}

#[test]
fn a_library_that_is_not_packed_generates_nothing() {
    let found = find(&library(b"\x31\xc0\xc3"));
    assert!(found.library.expect("it is one").returned);
    assert_eq!(found.verdict, UnpackVerdict::NothingGenerated);
}

#[test]
fn both_the_arguments_and_the_headers_are_needed() {
    let honest = LibraryPacker::honest();
    let mut silent = honest.clone();
    silent.arguments = false;
    assert_eq!(doubt(&silent), Doubt::LittleEvidence);

    let mut blind = honest.clone();
    blind.headers.fill(0);
    assert_eq!(doubt(&blind), Doubt::LittleEvidence);

    // Headers of a library whose code does not reach the address.
    let mut empty = honest.clone();
    empty.headers = headers(b"");
    assert_eq!(doubt(&empty), Doubt::LittleEvidence);

    // Two that are not the same.
    let mut torn = honest;
    torn.headers.extend(headers(b"\x31\xc0\xc3"));
    assert_eq!(doubt(&torn), Doubt::LittleEvidence);
}

#[test]
fn the_headers_can_be_there_twice() {
    let mut packer = LibraryPacker::honest();
    packer.headers.extend(packer.headers.clone());
    let found = find(&packer.pack());
    let file = found.file.expect("there is one");
    assert_eq!(file.contents, library(&packer.code));
}

#[test]
fn an_initialization_that_makes_more_code_is_not_confirmed() {
    let mut packer = LibraryPacker::honest();
    // lea rax, [rip + 0x100]; mov byte [rax], 0xc3; jmp rax
    packer.code = b"\x48\x8d\x05\0\x01\0\0\xc6\0\xc3\xff\xe0".to_vec();
    packer.headers = headers(&packer.code);
    assert_eq!(doubt(&packer), Doubt::Contradicted);
}

#[test]
fn a_way_out_that_does_something_is_a_doubt() {
    let mut packer = LibraryPacker::honest();
    packer.code = [&b"\x31\xc0\xc3"[..], &[0x90; 20], b"\xc3"].concat();
    packer.headers = headers(&packer.code);
    packer.way_out = Some(3);
    assert_eq!(doubt(&packer), Doubt::Contradicted);
}

#[test]
fn the_analyst_decides_how_a_file_starts() {
    let packed = LibraryPacker::honest().pack();
    let options = UnpackOptions::default();
    let start = |file: &[u8], start_as| unpack_as(file, start_as, &options, Observation::default());
    let found = start(&packed, StartAs::Program).expect("it starts");
    assert_eq!(found.library, None);

    // Without DT_NEEDED it could be a static program.
    let mut unclear = packed;
    unclear[0x180] = 0x15;
    assert_eq!(find(&unclear).library, None);
    let found = start(&unclear, StartAs::Library).expect("it starts");
    assert_eq!(found.library.expect("it was asked").decided_by, "analyst");
    assert!(found.accepted);

    unclear[0x190] = 0x15;
    let error = start(&unclear, StartAs::Library).expect_err("it has no DT_INIT");
    assert_eq!(error, NoRun::NoInitialization);
    assert_eq!(error.kind(), "no_initialization");
}

#[test]
fn a_chosen_start_has_a_file_if_the_headers_are_there() {
    let mut packer = LibraryPacker::honest();
    packer.arguments = false;
    let base = find(&packer.pack()).library.expect("it is one").base.0;
    let options = UnpackOptions {
        entry: Some(base + u64::from(INIT)),
        ..UnpackOptions::default()
    };
    let found = unpack(&packer.pack(), &options).expect("it starts");
    assert!(matches!(found.verdict, UnpackVerdict::Chosen { .. }));
    let file = found.file.expect("there is one");
    assert_eq!(file.contents, library(&packer.code));

    packer.headers.extend(headers(b"\x31\xc0\xc3"));
    let found = unpack(&packer.pack(), &options).expect("it starts");
    let reason = found.no_file.expect("there is no file");
    assert!(reason.contains("several different ELF headers"), "{reason}");
    packer.headers.fill(0);
    let found = unpack(&packer.pack(), &options).expect("it starts");
    let reason = found.no_file.expect("there is no file");
    assert!(reason.contains("no ELF header"), "{reason}");
}

/// @brief Eight bytes that start like an ELF header and are not one.
const DECOY: &[u8] = b"\x7fELF\0\0\0\0";

#[test]
fn a_packer_cannot_make_the_search_for_the_headers_long() {
    let decoys = |count: usize| {
        let mut packer = LibraryPacker::honest();
        packer.headers = [DECOY.repeat(count), packer.headers].concat();
        packer
    };
    // The real ones are the sixteenth place that is looked at, and the last.
    let packer = decoys(15);
    let file = find(&packer.pack()).file.expect("there is one");
    assert_eq!(file.contents, library(&packer.code));
    let packer = decoys(16);
    assert_eq!(doubt(&packer), Doubt::LittleEvidence);

    let base = find(&packer.pack()).library.expect("it is one").base.0;
    let options = UnpackOptions {
        entry: Some(base + u64::from(INIT)),
        ..UnpackOptions::default()
    };
    let found = unpack(&packer.pack(), &options).expect("it starts");
    assert!(found.file.is_none());
    let reason = found.no_file.expect("there is no file");
    assert!(reason.contains("several different ELF headers"), "{reason}");
}

#[test]
fn an_initialization_that_gives_its_arguments_to_another_is_not_confirmed() {
    let calling = |call: &[u8]| {
        let mut packer = LibraryPacker::honest();
        // What it calls is after its own end: xor eax, eax; ret
        packer.code = [call, b"\xc3\x31\xc0\xc3"].concat();
        packer.headers = headers(&packer.code);
        packer
    };
    // lea rax, [rip + 3]; call rax. Both have the arguments and the headers.
    let indirect = calling(b"\x48\x8d\x05\x03\0\0\0\xff\xd0");
    assert_eq!(doubt(&indirect), Doubt::Tie);
    let found = find(&indirect.pack());
    let evidence = found.candidates[0].evidence.iter();
    let names: Vec<_> = evidence.map(|evidence| evidence.name).collect();
    assert!(names.contains(&"overtaken"), "{names:?}");

    // A direct call to its own code is a part of it.
    let direct = calling(b"\xe8\x01\0\0\0");
    let file = find(&direct.pack()).file.expect("there is one");
    assert_eq!(file.contents, library(&direct.code));
}
