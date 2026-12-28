/*
 * @file hand_off.rs
 * @brief Tests of unpacking a dynamic program.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

//! @brief Tests of unpacking a dynamic program.
//!
//! Each test about a false hand-off changes one thing of a packer that does all
//! of them right.

use serde_json::{Value, json};
use tailjump::{Outcome, RunOptions, UnpackOptions, UnpackVerdict, Unpacking, run, unpack};
use tailjump_elf::Header;

use crate::build::{RX, file, load};
use crate::packer::{ENTRY, LINKER, PROGRAM, Packer, dynamic};

/// @brief Unpacks what the packer makes.
///
/// @param packer The packer.
///
/// @param change Changes the options.
///
/// @return What was found.
fn result(packer: &Packer, change: impl FnOnce(&mut UnpackOptions)) -> Unpacking {
    let mut options = UnpackOptions {
        run: RunOptions {
            environment: Vec::new(),
            ..RunOptions::default()
        },
        ..UnpackOptions::default()
    };
    change(&mut options);
    unpack(&packer.pack(), &options).expect("it starts")
}

/// @brief Makes a dynamic linker that ends with code 5, at 0x90.
///
/// @return The file, of a page and a bit.
fn linker() -> Vec<u8> {
    let header = Header {
        e_type: 3,
        e_entry: 0x1000,
        ..Header::default()
    };
    // mov edi, 5; mov eax, 60; syscall
    let code = b"\xbf\x05\0\0\0\xb8\x3c\0\0\0\x0f\x05";
    let mut segment = load(0x1000, code.len() as u64, RX);
    segment.p_vaddr = 0x1000;
    file(header, &[segment], code)
}

/// @brief Gives a dynamic linker to the program, with the path that it asks for.
///
/// @param contents The file.
///
/// @return The change in the options.
fn give(contents: Vec<u8>) -> impl FnOnce(&mut UnpackOptions) {
    let path = LINKER.strip_suffix(b"\0").expect("a string").to_vec();
    |options| options.run.files = vec![(path, contents)]
}

/// @brief Checks that the start of the dynamic linker says nothing about a
/// program, and is not taken for one.
///
/// @param packer The packer.
fn unrecognized(packer: &Packer) {
    let found = result(packer, |_| {});
    assert_eq!(found.outcome, Outcome::HandedOff);
    let hand_off = found.hand_off.expect("the linker starts");
    assert_eq!((hand_off.program_entry, hand_off.interpreter), (None, None));
    assert!(!found.accepted && found.file.is_none());
    assert_eq!(found.verdict, UnpackVerdict::NothingGenerated);
    let reason = found.no_file.expect("a reason");
    assert!(reason.contains("dynamic linker"), "{reason}");
}

#[test]
fn the_program_is_rebuilt_before_its_dynamic_linker_starts() {
    let packer = Packer::honest();
    let found = result(&packer, |_| {});
    let report = serde_json::to_value(&found).expect("plain data");
    let verdict = json!({ "kind": "hand_off", "address": "0x500140" });
    assert_eq!(report["verdict"], verdict);
    assert_eq!(report["outcome"], json!({ "kind": "handed_off" }));
    let hand_off = &report["hand_off"];
    assert_eq!(hand_off["program_entry"], "0x500140");
    assert_eq!(hand_off["interpreter"], "/lib64/ld-linux-x86-64.so.2");
    assert_eq!(hand_off["source"], "stand_in");
    assert_eq!(hand_off["branch"]["kind"], "jump");
    assert_eq!(hand_off["instructions"], report["instructions"]);
    let number = |name: &str| {
        let text = hand_off[name].as_str().expect("an address");
        u64::from_str_radix(&text[2..], 16).expect("hexadecimal")
    };
    assert_eq!(number("linker_entry") - number("linker_base"), 0x78);
    assert_eq!(report["packer_type"], Value::Null);
    assert_eq!(report["missing_files"]["total"], 0);
    assert!(found.accepted);

    let rebuilt = found.file.expect("a file");
    assert_eq!(rebuilt.header, "original");
    assert_eq!(rebuilt.entry.0, u64::from(PROGRAM + ENTRY));
    assert_eq!(rebuilt.contents, packer.program);
}

/// @brief The code of the dynamic linker is in its second page, so the test
/// also shows that offsets and addresses are not confused.
#[test]
fn a_dynamic_linker_that_was_given_goes_before_the_stand_in() {
    let mut packer = Packer::honest();
    packer.jump = 0x1000;
    packer.touched = 0xfff;
    let found = result(&packer, give(linker()));
    let hand_off = found.hand_off.expect("a hand-off");
    assert_eq!(hand_off.source, "given");
    assert_eq!(hand_off.linker_entry.0 - hand_off.linker_base.0, 0x1000);
    assert_eq!(found.file.expect("a file").contents, packer.program);

    // If it starts anywhere else, the program only goes on.
    packer.jump = 0x1005;
    let found = result(&packer, give(linker()));
    assert_eq!(found.hand_off, None);
    assert!(matches!(found.outcome, Outcome::Exited { .. }));
}

#[test]
fn a_file_that_the_program_changed_is_not_the_dynamic_linker() {
    let mut packer = Packer::honest();
    // The code that ends the process is `mov edi, 127`, and now it is another.
    (packer.touched, packer.byte) = (0x79, 9);
    let found = result(&packer, |_| {});
    assert_eq!(found.hand_off, None);
    assert_eq!(found.outcome, Outcome::Exited { code: 9 });
}

#[test]
fn the_vector_and_the_header_have_to_agree() {
    let mut packer = Packer::honest();
    packer.entry += 1;
    unrecognized(&packer);

    // The two agree, and the program asks for no dynamic linker.
    let mut packer = Packer::honest();
    packer.program[64] = 4;
    unrecognized(&packer);

    // The path has no end, or there is none.
    for size in [0, 1, 5, 0x2000, u64::MAX] {
        let mut packer = Packer::honest();
        packer.program[64 + 32..][..8].copy_from_slice(&size.to_le_bytes());
        unrecognized(&packer);
    }
}

#[test]
fn a_segment_that_is_not_in_memory_gives_no_file() {
    let mut packer = Packer::honest();
    // The size in memory of the only loaded segment.
    let size = 64 + 56 + 40;
    packer.program[size..][..8].copy_from_slice(&(1_u64 << 40).to_le_bytes());
    let found = result(&packer, |_| {});
    let address = found.hand_off.expect("a hand-off").program_entry;
    let address = address.expect("it is recognized");
    assert_eq!(found.verdict, UnpackVerdict::HandOff { address });
    // There is no file with a new header, which would have the linker in it.
    assert_eq!(found.file, None);
    let reason = found.no_file.expect("a reason");
    assert!(reason.contains("segment 1"), "{reason}");
}

#[test]
fn the_address_of_the_analyst_is_not_replaced() {
    let packer = Packer::honest();
    let entry = u64::from(PROGRAM + ENTRY);
    let found = result(&packer, |options| options.entry = Some(entry));
    assert!(found.accepted && found.file.is_some());

    let found = result(&packer, |options| options.entry = Some(entry + 1));
    assert!(!found.accepted && found.file.is_none());
    // The report still says what happened.
    assert!(found.hand_off.is_some());
    assert!(!matches!(found.verdict, UnpackVerdict::HandOff { .. }));
}

#[test]
fn there_is_a_stand_in_only_for_a_dynamic_linker_and_only_here() {
    for (path, there) in [
        (&b"/lib/ld-musl-x86_64.so.1\0"[..], true),
        (b"/lib/ld64-uClibc.so.0\0", true),
        (b"/system/bin/linker64\0", true),
        (b"/lib/libc.so.6\0", false),
        (b"/bin/ld-linux\0", false),
        (b"/lib/old-ld.so\0", false),
    ] {
        let mut packer = Packer::honest();
        packer.program = dynamic(path);
        let found = result(&packer, |_| {});
        assert_eq!(found.hand_off.is_some(), there, "{path:?}");
        assert_eq!(found.missing_files.total, u64::from(!there), "{path:?}");
    }
    // A program that only runs is told the truth: there is none.
    let options = RunOptions {
        environment: Vec::new(),
        ..RunOptions::default()
    };
    let ran = run(&Packer::honest().pack(), &options).expect("it starts");
    assert_eq!(ran.missing_files.total, 1);
}
