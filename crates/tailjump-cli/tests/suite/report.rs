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

segments
  #  kind       flags  offset   address   file  memory   align  entropy
  0  PT_LOAD    r-x       0x0  0x400000  0x200   0x200  0x1000     ENTROPY
  1  PT_INTERP  r--     0x200  0x400200    0xb     0xb     0x1        -

anomalies (malformed or unusual, ignored by the kernel)
  no_section_table  there is no section table (e_shnum is 0, e_shoff is 0x0)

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
    for arguments in [&["--help"][..], &["info", "--help"], &["info", "-h"]] {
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
