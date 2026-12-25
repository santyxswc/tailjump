/*
 * @file packing.rs
 * @brief The two signs of packing, their limits, and the answer they give.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief The two signs of packing, their limits, and the answer they give.

use tailjump::PackingVerdict::{Inconclusive, NotPacked, Packed};
use tailjump::{COMPRESSED_RUN, COMPRESSED_WINDOW, Hex, Packing, RESERVED_MEMORY, Value};
use tailjump_elf::{Header, Segment};

use crate::build::{BASE, DATA, R, RX, accept, file, kinds, load, noise, with_sections};

/// @brief Readable and writable, as a `p_flags` value.
const RW: u32 = 6;

/// @brief A program whose entry point is in a segment with these contents.
///
/// @param contents Bytes of the executable segment.
///
/// @param others More program headers. They go before that of the code.
///
/// @return What is said about packing.
fn triage(contents: &[u8], others: &[Segment]) -> Packing {
    let mut segments = others.to_vec();
    segments.push(load(DATA, contents.len() as u64, RX));
    accept(&file(with_sections(BASE + DATA), &segments, contents)).packing
}

/// @brief A segment with memory and without bytes in the file.
///
/// It starts at [`BASE`], so that there is no hole before the other segments.
///
/// @param size Its size in memory.
///
/// @return The program header.
fn empty(size: u64) -> Segment {
    Segment {
        p_offset: 0,
        p_vaddr: BASE,
        p_filesz: 0,
        p_memsz: size,
        ..load(0, 0, RW)
    }
}

#[test]
fn an_ordinary_program_has_no_sign() {
    let packing = triage(&[0x90; 0x1000], &[load(0, 0x100, R)]);
    assert_eq!(packing.verdict, NotPacked);
    assert_eq!(packing.evidence, []);
    assert_eq!(packing.attribution, None);
    assert_eq!(packing.measured.code_entropy, Some(0.0));
    assert_eq!(packing.measured.compressed_run, 0);
    assert_eq!(packing.measured.reserved_memory, Hex(0));
}

#[test]
fn compressed_code_is_a_sign_from_its_limit_on() {
    // A window starts every 64 bytes, so 1023 bytes hold a run of 960.
    for (size, run, verdict) in [
        (COMPRESSED_WINDOW - 1, 0, NotPacked),
        (COMPRESSED_WINDOW, COMPRESSED_WINDOW, NotPacked),
        (COMPRESSED_RUN - 1, 960, NotPacked),
        (COMPRESSED_RUN, COMPRESSED_RUN, Inconclusive),
    ] {
        let packing = triage(&noise(size), &[]);
        assert_eq!(packing.measured.compressed_run, run, "{size} bytes");
        assert_eq!(packing.verdict, verdict, "{size} bytes");
        assert_eq!(
            packing.measured.code_entropy.is_some(),
            size >= COMPRESSED_WINDOW
        );
    }
}

#[test]
fn the_longest_run_is_located() {
    let code = [0x90; 1024];
    let contents = [&code[..], &noise(1024), &code, &noise(2048), &code].concat();
    let packing = triage(&contents, &[]);
    assert_eq!(kinds(&packing.evidence), ["compressed_code"]);
    let values = &packing.evidence[0].values;
    assert_eq!(values[0], ("segment", Value::Number(0)));
    let Value::Hex(Hex(offset)) = values[1].1 else {
        panic!("the offset is hexadecimal");
    };
    // Windows that are mostly noise count too, so the run starts a bit earlier.
    let start = DATA + 3072;
    assert!((start - 256..=start).contains(&offset), "{offset:#x}");
    assert!((2048..2560).contains(&packing.measured.compressed_run));
    assert_eq!(values[3], ("executable_size", Value::Number(6144)));
}

#[test]
fn the_entropy_of_a_window_is_that_of_its_bytes() {
    let contents = noise(COMPRESSED_WINDOW);
    let segments = [load(DATA, contents.len() as u64, RX)];
    let inspection = accept(&file(with_sections(BASE + DATA), &segments, &contents));
    assert_eq!(
        inspection.packing.measured.code_entropy,
        inspection.segments[0].entropy
    );
}

#[test]
fn only_executable_segments_are_measured() {
    let contents = noise(4096);
    let code = load(0, 0x200, RX);
    // The constants and the variables of a program.
    for flags in [R, RW] {
        let segments = [code, load(DATA, 4096, flags)];
        let packing = accept(&file(with_sections(BASE), &segments, &contents)).packing;
        assert_eq!(packing.verdict, NotPacked);
    }
    // The entry point of a library is 0, and that of a program can lie.
    for entry in [0, BASE, BASE + DATA] {
        let segments = [load(0, 0x200, R), load(DATA, 4096, RX)];
        let packing = accept(&file(with_sections(entry), &segments, &contents)).packing;
        assert_eq!(packing.verdict, Inconclusive);
    }
    let library = [load(DATA, 4096, R)];
    let packing = accept(&file(with_sections(0), &library, &contents)).packing;
    assert_eq!(packing.measured.code_entropy, None);
}

#[test]
fn the_ranges_of_the_code_are_joined() {
    let contents = noise(4096);
    // Each half is too short, and one of them is loaded twice.
    let segments = [
        load(DATA + 800, 800, RX),
        load(DATA, 800, RX),
        load(DATA + 100, 600, RX),
        load(DATA + 3072, 900, RX),
    ];
    let packing = accept(&file(with_sections(0), &segments, &contents)).packing;
    assert_eq!(packing.measured.compressed_run, 1600);
    let values = &packing.evidence[0].values;
    assert_eq!(values[0], ("segment", Value::Number(1)));
    assert_eq!(values[1], ("offset", Value::Hex(Hex(DATA))));
    assert_eq!(values[3], ("executable_size", Value::Number(2500)));
}

#[test]
fn memory_without_contents_is_a_sign_from_its_limit_on() {
    for (size, verdict) in [
        (RESERVED_MEMORY - 1, NotPacked),
        (RESERVED_MEMORY, Inconclusive),
        (0x10_0000, Inconclusive),
    ] {
        let packing = triage(&[0x90; 64], &[empty(size)]);
        assert_eq!(packing.verdict, verdict, "{size:#x} bytes");
        assert_eq!(packing.measured.reserved_memory, Hex(size));
    }
    let packing = triage(&[0x90; 64], &[empty(0x2000), empty(0x3000), empty(0x3000)]);
    assert_eq!(kinds(&packing.evidence), ["reserved_memory"]);
    assert_eq!(
        packing.evidence[0].values,
        [
            ("segment", Value::Number(1)),
            ("size", Value::Hex(Hex(0x3000))),
            ("threshold", Value::Hex(Hex(RESERVED_MEMORY)))
        ]
    );
}

#[test]
fn a_large_bss_is_not_reserved_memory() {
    let data = Segment {
        p_vaddr: BASE + 2 * DATA,
        p_memsz: 0x40_0000,
        ..load(0x800, 0x800, RW)
    };
    // The bytes of the file end where those of the next segment start.
    let packing = triage(&[0x90; 64], &[load(0, 0x800, R), data]);
    assert_eq!(packing.verdict, NotPacked);
    assert_eq!(packing.measured.reserved_memory, Hex(0));
    // One byte more and it shares it.
    let packing = triage(&[0x90; 64], &[load(0, 0x801, R), data]);
    assert_eq!(packing.verdict, Inconclusive);
    assert_eq!(packing.measured.reserved_memory, Hex(0x40_0000 - 0x800));
}

#[test]
fn a_hole_that_the_alignment_does_not_explain_is_a_sign() {
    let code = load(DATA, 64, RX);
    let after = |distance: u64, alignment: u64| Segment {
        p_vaddr: code.p_vaddr + 64 + distance,
        p_align: alignment,
        ..load(0, 0x100, RW)
    };
    for (distance, alignment, gap) in [
        (0x2fff, 0x1000, 0),
        (0x3000, 0x1000, 0x3000),
        // The layout of older linkers, with segments of 2 MiB.
        (0x40_0fff, 0x20_0000, 0),
        (0x40_1000, 0x20_0000, 0x40_1000),
        // An alignment of zero means none, and this one means anything.
        (0x3000, 0, 0x3000),
        (0x10_0000, u64::MAX, 0),
    ] {
        // The order of the table does not matter.
        for segments in [
            [code, after(distance, alignment)],
            [after(distance, alignment), code],
        ] {
            let packing = accept(&file(with_sections(0), &segments, &[0; 64])).packing;
            assert_eq!(packing.measured.address_gap, Hex(gap), "{distance:#x}");
            assert_eq!(packing.verdict == NotPacked, gap == 0);
        }
    }
    // The largest one is reported, and a segment in the middle closes a hole.
    let middle = Segment {
        p_memsz: 0x8000,
        ..after(0, 0x1000)
    };
    let segments = [code, middle, after(0xb000, 0), after(0x1_0000, 0)];
    let packing = accept(&file(with_sections(0), &segments, &[0; 64])).packing;
    assert_eq!(packing.measured.address_gap, Hex(0x4f00));
    let segments = [code, middle, after(0xa000, 0)];
    let packing = accept(&file(with_sections(0), &segments, &[0; 64])).packing;
    assert_eq!(packing.measured.address_gap, Hex(0));
}

#[test]
fn both_signs_together_mean_packed() {
    let packing = triage(&noise(2048), &[empty(0x10_0000)]);
    assert_eq!(packing.verdict, Packed);
    assert_eq!(
        kinds(&packing.evidence),
        ["compressed_code", "reserved_memory"]
    );
    // The form of a library.
    let data = Segment {
        p_vaddr: BASE + 0x10_0000,
        ..load(0x800, 0x100, RW)
    };
    let packing = triage(&noise(2048), &[data]);
    assert_eq!(packing.verdict, Packed);
    assert_eq!(kinds(&packing.evidence), ["compressed_code", "address_gap"]);
    // Two places to unpack to and nothing to unpack.
    let far = Segment {
        p_vaddr: BASE + 0x10_0000,
        ..empty(0x10_0000)
    };
    let packing = triage(&[0x90; 64], &[far]);
    assert_eq!(kinds(&packing.evidence), ["reserved_memory", "address_gap"]);
    assert_eq!(packing.verdict, Inconclusive);
    // The form of UPX 4 and later: the first page of the file is loaded twice.
    let contents = noise(2048);
    let size = DATA + 2048;
    let reserved = Segment {
        p_memsz: 0x10_0000,
        ..load(0, DATA, RW)
    };
    let code = Segment {
        p_vaddr: BASE + 0x10_0000,
        ..load(0, size, RX)
    };
    let entry = with_sections(BASE + 0x10_0000 + size - 1);
    let packing = accept(&file(entry, &[reserved, code], &contents)).packing;
    assert_eq!(packing.verdict, Packed);
}

/// @brief A known limit. This program could be one that has its data next to its
/// code and no initialized variables, and nothing in the headers tells it apart.
#[test]
fn a_program_with_the_structure_of_a_packed_one_is_a_false_positive() {
    let contents = [&[0x90; 64][..], &noise(0x1_0000)].concat();
    assert_eq!(triage(&contents, &[empty(0x1_0000)]).verdict, Packed);
}

#[test]
fn neither_the_marks_nor_the_sections_change_the_answer() {
    let marks = b"UPX!$Info: This file is packed$Id: UPX 5.31 Copyright";
    let plain = [&[0x90; 1024][..], marks].concat();
    let packing = triage(&plain, &[]);
    assert_eq!(packing.verdict, NotPacked);
    assert_eq!(packing.attribution, None);

    for header in [with_sections(BASE + DATA), Header::default()] {
        let header = Header {
            e_entry: BASE + DATA,
            ..header
        };
        let contents = noise(2048);
        let segments = [empty(0x1000), load(DATA, 2048, RX)];
        let packing = accept(&file(header, &segments, &contents)).packing;
        assert_eq!(packing.verdict, Packed);
        assert_eq!(packing.attribution, None);
    }
}

#[test]
fn the_marks_name_the_packer() {
    /// @brief The marks, the version and the names of the evidence.
    type Case = (&'static [u8], Option<&'static str>, &'static [&'static str]);
    let both = &["upx_magic", "upx_version"][..];
    let cases: [Case; 7] = [
        (b"UPX!", None, &["upx_magic"]),
        (b"UPX!$Id: UPX 5.31 Copyright", Some("5.31"), both),
        (b"$Id: UPX 3.96 Copyright", Some("3.96"), &["upx_version"]),
        // The first one that has a version.
        (
            b"$Id: UPX (C)$Id: UPX 4.24 C",
            Some("4.24"),
            &["upx_version"],
        ),
        (b"UPX!$Id: UPX \x1b[31m", None, &["upx_magic"]),
        (b"UPX!$Id: UPX ..", None, &["upx_magic"]),
        // Hostile: neither other bytes nor any length.
        (b"UPX!$Id: UPX 1.234567890\n", Some("1.234567"), both),
    ];
    for (marks, version, evidence) in cases {
        let contents = [&noise(2048), marks].concat();
        let packing = triage(&contents, &[]);
        let attribution = packing.attribution.expect("there are marks");
        assert_eq!(attribution.packer, "UPX");
        assert_eq!(attribution.version.as_deref(), version);
        assert_eq!(kinds(&attribution.evidence), evidence);
        assert_eq!(
            attribution.evidence[0].values[0],
            (
                "offset",
                Value::Hex(Hex(DATA
                    + 2048
                    + if version == Some("4.24") { 12 } else { 0 }))
            )
        );
    }
}

/// @brief Headers with any value end in an answer, and in a short time.
#[test]
fn hostile_segments_are_measured_once() {
    let size = 4 << 20;
    let header = Header {
        e_entry: BASE + 0x2000,
        e_phnum: 1170,
        ..Header::default()
    };
    let mut contents = header.to_bytes().to_vec();
    for start in 0..1170 {
        contents.extend(load(start, size - start, RX).to_bytes());
    }
    contents.resize(usize::try_from(size).expect("small"), 0);
    assert_eq!(accept(&contents).packing.verdict, NotPacked);

    let wild = Segment {
        p_offset: u64::MAX,
        p_vaddr: u64::MAX,
        p_filesz: u64::MAX,
        p_memsz: u64::MAX,
        ..load(0, 0, RX)
    };
    let packing = accept(&file(with_sections(u64::MAX), &[wild, wild], b"")).packing;
    assert_eq!(packing.verdict, NotPacked);
    let packing = accept(&file(with_sections(0), &[empty(u64::MAX)], b"")).packing;
    assert_eq!(packing.measured.reserved_memory, Hex(u64::MAX));
}
