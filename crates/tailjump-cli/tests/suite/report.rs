/*
 * @file report.rs
 * @brief The description of a valid file, as text and as JSON.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief The description of a valid file, as text and as JSON.

use std::process::Stdio;

use tailjump_elf::Segment;

use crate::support::{info, json, program, stdout, tailjump, write};

#[test]
fn a_program_is_described_in_json() {
    let path = write("report-json", &program(None));
    let report = json(&stdout(info(&path, &["--format", "json"]), 0));
    assert_eq!(report["schema"], "tailjump.info/1");
    assert_eq!(report["file_size"], 512);
    assert_eq!(report["header"]["entry"], "0x400100");
    assert_eq!(report["verdict"]["result"], "runs");
    assert_eq!(report["interpreter"], serde_json::Value::Null);
}

#[test]
fn a_program_is_described_in_text() {
    let path = write("report-text", &program(Some(b"/lib/ld.so\0")));
    let text = stdout(info(&path, &[]), 0);
    let expected = "\
format       elf64 linux x86-64
size         523 bytes
type         ET_EXEC
entry        0x400100
headers      2 program, 0 section
interpreter  /lib/ld.so
verdict      runs: the kernel would load the file and start it; whether the program works is not known
packing      not packed: there is neither compressed data next to code nor a place to unpack it; a packer that avoids both is not detected

segments
  #  kind       flags  offset   address   file  memory   align  entropy
  0  PT_LOAD    r-x       0x0  0x400000  0x200   0x200  0x1000     ENTROPY
  1  PT_INTERP  r--     0x200  0x400200    0xb     0xb     0x1        -

anomalies (malformed or unusual, ignored by the kernel)
  no_section_table  there is no section table (e_shnum is 0, e_shoff is 0x0)

signs of packing (what the answer is based on)
  none

indicators (evidence of packing, not proof)
  no_section_table  the file declares no sections, as packed files usually do
";
    let (first, rest) = text.split_once('\n').expect("there are lines");
    assert_eq!(first, format!("file         {}", path.display()));
    let entropy = rest
        .lines()
        .find(|line| line.contains("PT_LOAD"))
        .and_then(|line| line.split_whitespace().last())
        .expect("the segment is listed");
    assert_eq!(rest, expected.replace("ENTROPY", entropy));
}

/// @brief Appends a segment of memory without contents and compressed data to
/// the program, as UPX does, with a hostile version.
///
/// @param mark Text to add at the end of the code.
///
/// @return The bytes of the file.
fn packed(mark: &[u8]) -> Vec<u8> {
    let mut file = program(Some(b"/\0"));
    // The second program header becomes a PT_LOAD of a page without contents.
    let reserved = Segment {
        p_type: 1,
        p_flags: 6,
        p_vaddr: 0x40_1000,
        p_memsz: 0x1000,
        p_align: 4096,
        ..Segment::default()
    };
    file[64 + 56..64 + 112].copy_from_slice(&reserved.to_bytes());
    file.truncate(0x200);
    let mut state = 1_u32;
    file.extend(
        std::iter::repeat_with(|| {
            state = state.wrapping_mul(0x915f_77f5).wrapping_add(1);
            state.to_be_bytes()[0]
        })
        .take(0x800),
    );
    file.extend(mark);
    let size = file.len() as u64;
    // p_filesz and p_memsz of the first segment.
    file[64 + 32..64 + 40].copy_from_slice(&size.to_le_bytes());
    file[64 + 40..64 + 48].copy_from_slice(&size.to_le_bytes());
    file
}

#[test]
fn a_packed_program_is_described_with_its_reasons() {
    let path = write("report-packed", &packed(b"UPX!$Id: UPX 4.24 Copyright"));
    let text = stdout(info(&path, &[]), 0);
    let lines: Vec<_> = text
        .lines()
        .filter(|line| line.starts_with("pack"))
        .collect();
    assert_eq!(
        lines,
        [
            "packing      packed: there is compressed data next to code, and a place in memory to unpack it",
            "packer       UPX 4.24, by marks that anybody can forge or erase",
        ]
    );
    let (_, signs) = text
        .split_once("\nsigns of packing (what the answer is based on)\n")
        .expect("there is a list of signs");
    let mut signs = signs.lines();
    let code = signs.next().expect("there are signs");
    assert!(code.starts_with("  compressed_code  "), "{code}");
    assert!(
        code.contains("of the 2587 bytes in executable segments"),
        "{code}"
    );
    assert_eq!(
        signs.next(),
        Some(
            "  reserved_memory  segment 1 has 0x1000 bytes of memory without contents, and no bytes of the file that are only its own, as the place where a program is unpacked"
        )
    );
    assert_eq!(signs.next(), Some(""));

    let report = json(&stdout(info(&path, &["--format", "json"]), 0));
    assert_eq!(report["packing"]["verdict"], "packed");
    assert_eq!(report["packing"]["attribution"]["packer"], "UPX");
    assert_eq!(report["packing"]["attribution"]["version"], "4.24");
}

#[test]
fn the_name_of_the_packer_can_come_without_a_version() {
    // What follows the text is not a version, and must not be shown.
    let path = write("report-packed-2", &packed(b"UPX!$Id: UPX \x1b[31m9"));
    let text = stdout(info(&path, &[]), 0);
    assert!(text.contains("\npacker       UPX, by marks"), "{text}");
    let mut file = packed(b"");
    // The segment without contents is no longer loaded.
    file[64 + 56] = 0;
    let path = write("report-inconclusive", &file);
    let text = stdout(info(&path, &[]), 0);
    assert!(
        text.contains("\npacking      inconclusive: there is either"),
        "{text}"
    );
    assert!(!text.contains("\npacker "), "{text}");
}

#[test]
fn a_file_that_the_kernel_kills_is_described_too() {
    let mut file = program(None);
    // p_vaddr of the only segment.
    file[64 + 16] = 1;
    let path = write("report-killed", &file);
    let text = stdout(info(&path, &[]), 0);
    assert!(text.contains("\nverdict      killed while loading: segment 0 has"));
    let report = json(&stdout(info(&path, &["--format", "json"]), 0));
    assert_eq!(report["verdict"]["result"], "killed_while_loading");
    assert_eq!(report["verdict"]["reason"]["kind"], "misaligned");
}

#[test]
fn help_and_version_are_plain_text() {
    for arguments in [
        &["--help"][..],
        &["info", "--help"],
        &["info", "-h"],
        &["disasm", "--help"],
    ] {
        let output = tailjump().args(arguments).output().expect("it starts");
        let text = stdout(output, 0);
        assert!(text.contains("Usage: tailjump"), "{text}");
        // The tags of the source documentation do not belong in the help.
        assert!(!text.contains('@'), "{text}");
    }
    let output = tailjump().arg("--version").output().expect("it starts");
    let version = concat!("tailjump ", env!("CARGO_PKG_VERSION"), "\n");
    assert_eq!(stdout(output, 0), version);
}

#[test]
fn a_reader_that_closes_the_pipe_is_not_an_error() {
    let path = write("report-pipe", &program(None));
    // The reading end is closed before the program starts.
    let (reader, writer) = std::io::pipe().expect("there are descriptors");
    drop(reader);
    let output = tailjump()
        .arg("info")
        .arg(&path)
        .stdout(Stdio::from(writer))
        .output()
        .expect("it starts");
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stderr, b"");
}
