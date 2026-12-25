/*
 * @file report.rs
 * @brief The contents of an inspection and its serialized form.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief The contents of an inspection and its serialized form.

use std::collections::BTreeSet;

use serde_json::{Value as Json, json};
use tailjump::{Errno, FileText, Refusal, Rejected, Verdict, inspect};
use tailjump_elf::{Header, Segment};

use crate::build::{BASE, DATA, R, RWX, RX, accept, file, load, with_sections};

/// @brief A `PT_INTERP` that covers the contents of the file.
///
/// @param size Length of the path with its final NUL.
///
/// @return The program header.
fn interpreter(size: usize) -> Segment {
    Segment {
        p_type: 3,
        ..load(DATA, size as u64, R)
    }
}

#[test]
fn the_report_has_the_documented_form() {
    let path = b"/lib/ld.so\0";
    let segments = [load(0, DATA, RX), interpreter(path.len())];
    let inspection = accept(&file(with_sections(BASE + 0x200), &segments, path));
    assert_eq!(
        serde_json::to_value(&inspection).expect("it serializes"),
        json!({
            "schema": "tailjump.info/1",
            "format": "elf64",
            "os": "linux",
            "arch": "x86-64",
            "file_size": 4107,
            "header": {
                "type": "ET_EXEC",
                "entry": "0x400200",
                "program_headers": 2,
                "section_headers": 1
            },
            "segments": [
                {
                    "index": 0, "kind": "PT_LOAD", "flags": "r-x",
                    "offset": "0x0", "address": "0x400000",
                    "file_size": "0x1000", "memory_size": "0x1000",
                    "alignment": "0x1000", "entropy": inspection.segments[0].entropy
                },
                {
                    "index": 1, "kind": "PT_INTERP", "flags": "r--",
                    "offset": "0x1000", "address": "0x401000",
                    "file_size": "0xb", "memory_size": "0xb",
                    "alignment": "0x1000", "entropy": null
                }
            ],
            "interpreter": "/lib/ld.so",
            "verdict": {
                "result": "runs",
                "message": "the kernel would load the file and start it; whether the program works is not known"
            },
            "anomalies": [],
            "indicators": [],
            "packing": {
                "verdict": "not_packed",
                "message": inspection.packing.message,
                "evidence": [],
                "measured": {
                    "code_entropy": inspection.packing.measured.code_entropy,
                    "compressed_run": 0,
                    "reserved_memory": "0x0",
                    "address_gap": "0x0"
                },
                "attribution": null
            }
        })
    );
}

#[test]
fn a_file_that_dies_while_loading_says_why() {
    let segment = Segment {
        p_vaddr: BASE + 1,
        ..load(0, 0x100, RX)
    };
    let inspection = accept(&file(with_sections(BASE + 1), &[segment], b""));
    assert_eq!(
        serde_json::to_value(&inspection.verdict).expect("it serializes"),
        json!({
            "result": "killed_while_loading",
            "reason": {
                "kind": "misaligned",
                "values": { "segment": 0, "offset": "0x0", "address": "0x400001" },
                "message": "segment 0 has file offset 0x0 and address 0x400001, which differ within the page"
            }
        })
    );
}

#[test]
fn a_refused_file_keeps_the_error_of_the_parser() {
    let rejected = inspect(b"MZ").expect_err("it is not ELF");
    let refusal = Refusal::BadMagic { found: *b"MZ\0\0" };
    assert_eq!(rejected, Rejected::from(refusal.clone()));
    assert_eq!(rejected.refusal(), &refusal);
    assert_eq!(rejected.errno(), Errno::Enoexec);
    assert_eq!(rejected.to_string(), refusal.to_string());
    assert_eq!(
        serde_json::to_value(&rejected).expect("it serializes"),
        json!({
            "schema": "tailjump.error/1",
            "kind": "refused",
            "errno": "ENOEXEC",
            "message": refusal.to_string()
        })
    );
}

#[test]
fn text_of_the_file_is_escaped_everywhere() {
    let path = b"/\x1b[31m\n\"\\\xff\xc3\xb1\0";
    let segments = [load(0, DATA, RX), interpreter(path.len())];
    let inspection = accept(&file(with_sections(BASE), &segments, path));
    let text = inspection.interpreter.as_ref().expect("there is a path");
    let expected = "/\\x1b[31m\\x0a\"\\x5c\\xffñ";
    assert_eq!(text.as_bytes(), &path[..path.len() - 1]);
    assert_eq!(text, &FileText::new(&path[..path.len() - 1]));
    assert_eq!(text.to_string(), expected);
    let json = serde_json::to_string(&inspection).expect("it serializes");
    assert!(!json.chars().any(char::is_control));
    let json: Json = serde_json::from_str(&json).expect("it is JSON");
    assert_eq!(json["interpreter"], expected);
}

/// @brief Values at which some check of the parser changes its answer.
const BOUNDARIES: [u64; 13] = [
    0,
    1,
    3,
    0x20,
    0xfff,
    0x1_0000,
    BASE,
    BASE + DATA,
    0x7fff_ffff_e000,
    0x7fff_ffff_f000,
    1 << 62,
    1 << 63,
    u64::MAX,
];

/// @brief Every name of an anomaly.
const ANOMALIES: [&str; 22] = [
    "alignment_not_power_of_two",
    "entry_not_executable",
    "entry_outside_loads",
    "extra_interpreter",
    "header_size",
    "ident_class",
    "ident_data",
    "ident_version",
    "interpreter_truncated",
    "load_order",
    "load_overlap",
    "no_load",
    "no_section_table",
    "section_entry_size",
    "section_name_index",
    "section_table_outside_file",
    "segment_outside_file",
    "segment_table_not_loaded",
    "segment_table_overlaps_header",
    "short_header",
    "version",
    "writable_and_executable",
];

/// @brief Every name of a reason to be killed.
const FAILURES: [&str; 10] = [
    "address_above_task_size",
    "below_minimum_address",
    "empty_image",
    "end_above_task_size",
    "entry_above_task_size",
    "file_size_above_memory_size",
    "image_too_large",
    "misaligned",
    "offset_too_large",
    "zero_fill_outside_file",
];

/// @brief Names are part of the interface. This finds a variant that has none, and a
/// name that changed.
#[test]
fn every_finding_of_the_parser_has_a_name() {
    let mut anomalies = BTreeSet::new();
    let mut failures = BTreeSet::new();
    let mut observe = |file: &[u8]| {
        let Ok(inspection) = inspect(file) else {
            return;
        };
        for anomaly in inspection.anomalies {
            assert_ne!(anomaly.message, "");
            anomalies.insert(anomaly.kind);
        }
        if let Verdict::KilledWhileLoading { reason } = inspection.verdict {
            assert_ne!(reason.message, "");
            failures.insert(reason.kind);
        }
    };

    let path = b"/ld\0so\0";
    let interp = interpreter(path.len());
    let seeds = [
        vec![load(0, 0x200, R), load(DATA, 16, RWX)],
        vec![load(0, 0x200, R), load(DATA, 16, RX), interp, interp],
    ];
    for (segments, kind) in seeds
        .iter()
        .flat_map(|s| [(s, Header::ET_EXEC), (s, Header::ET_DYN)])
    {
        let header = Header {
            e_type: kind,
            ..with_sections(BASE + DATA)
        };
        let seed = file(header, segments, path);
        // Every byte and every 64-bit field of the headers.
        for at in 0..64 + 56 * segments.len() {
            for value in [0, 1, 6, 0xff] {
                let mut file = seed.clone();
                file[at] = value;
                observe(&file);
            }
            if at % 8 == 0 {
                for value in BOUNDARIES {
                    let mut file = seed.clone();
                    file[at..at + 8].copy_from_slice(&value.to_le_bytes());
                    observe(&file);
                }
            }
        }
    }
    // These need more than one field to be wrong.
    let nothing = Segment::default();
    observe(&file(Header::default(), &[nothing], b""));
    let empty = Header {
        e_type: Header::ET_DYN,
        ..Header::default()
    };
    observe(&file(
        empty,
        &[Segment {
            p_vaddr: 0,
            ..load(0, 0, R)
        }],
        b"",
    ));
    let cleared = Segment {
        p_flags: 6,
        p_memsz: 0x9000,
        ..load(0x5000, 0x10, R)
    };
    observe(&file(Header::default(), &[cleared], b""));
    // A program header table inside a header that is cut short.
    let mut short = Header {
        e_phoff: 0,
        e_phnum: 1,
        ..Header::default()
    }
    .to_bytes()
    .to_vec();
    short.truncate(60);
    observe(&short);

    assert_eq!(Vec::from_iter(anomalies), ANOMALIES);
    assert_eq!(Vec::from_iter(failures), FAILURES);
}
