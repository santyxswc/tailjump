/*
 * @file disasm.rs
 * @brief The disasm command: listing, exit codes and hostile files.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief The `disasm` command: listing, exit codes and hostile files.

use std::process::{Output, Stdio};

use serde_json::Value;
use tailjump_elf::Segment;

use crate::mutation::mutate;
use crate::random::Random;
use crate::support::{command, complaint, json, program, stdout, tailjump, write};

/// @brief Runs `tailjump disasm`.
///
/// @param path The file to disassemble.
///
/// @param arguments What follows the path.
///
/// @return The exit status and everything that was written.
fn disasm(path: &std::path::PathBuf, arguments: &[&str]) -> Output {
    command("disasm", path, arguments)
}

/// @brief Reads a listing in JSON, one object in each line.
///
/// @param text Standard output of the program.
///
/// @return The records.
fn records(text: &str) -> Vec<Value> {
    text.split_inclusive('\n').map(json).collect()
}

#[test]
fn a_program_is_listed_in_text() {
    let path = write("disasm-text", &program(None));
    let range = ["--entry", "--stop-address", "0x400125"];
    let text = stdout(disasm(&path, &range), 0);
    let expected = format!(
        "\
file         {}
entry        0x400100
load bias    0x0 (added to the addresses of the file)

memory 0x400100-0x400125 r-x, 37 bytes from offset 0x100 of the file
  0x400100  b8 01 00 00 00                   mov eax,0x1
  0x400105  bf 01 00 00 00                   mov edi,0x1
  0x40010a  be 22 01 40 00                   mov esi,0x400122
  0x40010f  ba 06 00 00 00                   mov edx,0x6
  0x400114  0f 05                            syscall
  0x400116  b8 3c 00 00 00                   mov eax,0x3c
  0x40011b  31 ff                            xor edi,edi
  0x40011d  0f 05                            syscall
  0x40011f  00 00                            add byte ptr [rax],al
  0x400121  00 68 65                         add byte ptr [rax+0x65],ch
  0x400124  6c                             ! insb byte ptr [rdi],dx

summary
  instructions  11
  unsupported   1 (marked with !, the emulator does not execute them)
  undecodable   0 bytes
  skipped       0 bytes

unsupported instructions
         1  insb
",
        path.display()
    );
    assert_eq!(text, expected);
}

#[test]
fn data_and_skipped_bytes_have_their_own_lines() {
    let mut file = program(None);
    file[0x100] = 0x06;
    // The segment ends in memory without contents, and is writable.
    let segment = Segment {
        p_type: 1,
        p_flags: 7,
        p_vaddr: 0x40_0000,
        p_filesz: 0x200,
        p_memsz: 1 << 40,
        p_align: 4096,
        ..Segment::default()
    };
    file[64..64 + 56].copy_from_slice(&segment.to_bytes());
    let path = write("disasm-lines", &file);
    let text = stdout(disasm(&path, &["--entry"]), 0);
    for line in [
        "\n  0x400100  06                               .byte 0x06\n",
        "\nmemory 0x401000-0x10000400000 rwx, not from the file\n",
        "\n  0x401000  ... 1099511623680 bytes of zeros skipped\n",
        "\n  undecodable   ",
    ] {
        assert!(text.contains(line), "{line}");
    }

    // The same segment without permission to write, and longer than the file.
    let segment = Segment {
        p_flags: 5,
        p_filesz: 0x3000,
        p_memsz: 0x3000,
        ..segment
    };
    file[64..64 + 56].copy_from_slice(&segment.to_bytes());
    let path = write("disasm-beyond", &file);
    let text = stdout(disasm(&path, &[]), 0);
    assert!(text.contains("\n  0x401000  ... 8192 bytes skipped: the file ends before them\n"));
}

#[test]
fn a_program_is_listed_in_json_lines() {
    let path = write("disasm-json", &program(None));
    let output = disasm(&path, &["--format", "json", "--stop-address", "4194564"]);
    assert_eq!(output.stderr, b"");
    let records = records(&stdout(output, 0));
    let first = records.first().expect("there are records");
    assert_eq!(first["schema"], "tailjump.disasm/1");
    assert_eq!(first["entry"], "0x400100");
    let last = records.last().expect("there are records");
    assert_eq!(last["record"], "summary");
    assert_eq!(last["stopped_by"], Value::Null);
    let count = |record: &str| {
        records
            .iter()
            .filter(|line| line["record"] == record)
            .count()
    };
    assert_eq!(last["instructions"], count("instruction"));
    assert_eq!(last["undecodable"], count("data"));
    assert_eq!(count("mapping"), 1);
}

#[test]
fn a_listing_that_reaches_the_limit_exits_with_5() {
    let path = write("disasm-limit", &program(None));
    let output = disasm(&path, &["--entry", "--max-instructions", "2"]);
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(errors.contains("--max-instructions"), "{errors}");
    assert_eq!(errors.lines().count(), 1);
    let text = stdout(output, 5);
    assert_eq!(
        text.lines().filter(|line| line.contains(" mov ")).count(),
        2
    );
    assert!(text.contains("\n  NOT COMPLETE  it reached the limit set by --max-instructions\n"));

    let arguments = ["--max-instructions", "0", "--format", "json"];
    let records = records(&stdout(disasm(&path, &arguments), 5));
    assert_eq!(records.len(), 3);
    assert_eq!(records[2]["stopped_by"], "max_instructions");
}

#[test]
fn wrong_ranges_exit_with_2() {
    let path = write("disasm-usage", &program(None));
    for (arguments, expected) in [
        (&["--start-address", "0xzz"][..], "'0xzz'"),
        (&["--stop-address", "0x10000000000000000"], "too large"),
        (&["--start-address", "-1"], "'-1'"),
        (&["--entry", "--start-address", "0"], "--entry"),
        (&["--start-address", "2", "--stop-address", "0X2"], "above"),
        (&["--max-instructions", "all"], "'all'"),
    ] {
        let line = complaint(&disasm(&path, arguments), 2);
        assert!(line.contains(expected), "{line}");
    }
}

#[test]
fn a_file_without_a_listing_has_an_exit_code_for_each_reason() {
    let missing = write("disasm-missing", b"");
    std::fs::remove_file(&missing).expect("it was just written");
    assert!(complaint(&disasm(&missing, &[]), 1).contains("cannot read"));

    let good = write("disasm-large", &program(None));
    assert!(complaint(&disasm(&good, &["--max-size", "9"]), 4).contains("--max-size"));

    let mut killed = program(None);
    // p_vaddr of the only segment.
    killed[64 + 16] = 1;
    let mut lost = program(None);
    // e_entry.
    lost[24..32].copy_from_slice(&0x50_0000_u64.to_le_bytes());
    for (name, file, arguments, kind, expected) in [
        (
            "disasm-script",
            b"#!/bin/sh\n".to_vec(),
            &[][..],
            "refused",
            "ENOEXEC",
        ),
        (
            "disasm-killed",
            killed,
            &[],
            "killed_while_loading",
            "killed by Linux",
        ),
        (
            "disasm-entry",
            lost,
            &["--entry"],
            "entry_not_executable",
            "0x500000",
        ),
    ] {
        let path = write(name, &file);
        let line = complaint(&disasm(&path, arguments), 3);
        assert!(line.contains(expected), "{line}");
        let arguments = [arguments, &["--format", "json"]].concat();
        let output = disasm(&path, &arguments);
        assert_eq!(output.stderr, b"");
        let report = json(&stdout(output, 3));
        assert_eq!(report["schema"], "tailjump.error/1");
        assert_eq!(report["kind"], kind);
    }
}

#[test]
fn a_reader_that_closes_the_pipe_ends_the_listing_quietly() {
    let mut file = program(None);
    // Enough lines to fill the buffer several times.
    file.resize(0x20_0000, 0x90);
    for field in [32, 40] {
        file[64 + field..64 + field + 8].copy_from_slice(&0x20_0000_u64.to_le_bytes());
    }
    let path = write("disasm-pipe", &file);
    for format in ["text", "json"] {
        let (reader, writer) = std::io::pipe().expect("there are descriptors");
        drop(reader);
        let output = tailjump()
            .arg("disasm")
            .arg(&path)
            .args(["--format", format])
            .stdout(Stdio::from(writer))
            .output()
            .expect("it starts");
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(output.stderr, b"");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_full_disk_is_reported() {
    let path = write("disasm-full", &program(None));
    let full = std::fs::File::options()
        .write(true)
        .open("/dev/full")
        .expect("Linux has it");
    let output = tailjump()
        .arg("disasm")
        .arg(&path)
        .stdout(full)
        .output()
        .expect("it starts");
    assert!(complaint(&output, 1).contains("cannot write the output"));
}

#[cfg(unix)]
#[test]
fn a_file_name_is_escaped_in_the_listing() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let name = OsStr::from_bytes(b"disasm-\x1b[2J\nsummary\xff");
    let shown = r"disasm-\x1b[2J\x0asummary\xff";
    let path = write(name, &program(None));
    let text = stdout(disasm(&path, &[]), 0);
    assert!(
        text.lines()
            .next()
            .is_some_and(|line| line.ends_with(shown))
    );
    assert_eq!(text.matches("\nsummary\n").count(), 1);
}

#[test]
fn mutated_files_are_listed_or_refused_within_the_limit() {
    let seeds = [program(None), program(Some(b"/lib/ld-musl-x86_64.so.1\0"))];
    let mut random = Random::new(0x2026_1225_0000_0003);
    let mut codes = [0; 6];
    for round in 0..1000 {
        let mut file = seeds[round % seeds.len()].clone();
        for _ in 0..=random.below(4) {
            mutate(&mut file, &mut random);
        }
        let path = write("disasm-mutation", &file);
        let arguments = ["--format", "json", "--max-instructions", "200"];
        let output = disasm(&path, &arguments);
        let code = output.status.code().expect("no signal ended it");
        codes[usize::try_from(code).expect("it is not negative")] += 1;
        let records = records(&stdout(output, code));
        let last = records.last().expect("there is a record");
        match code {
            0 | 5 => {
                assert_eq!(records[0]["schema"], "tailjump.disasm/1", "round {round}");
                assert_eq!(last["stopped_by"].is_null(), code == 0, "round {round}");
                assert!(records.len() < 220, "round {round}");
            }
            3 => assert_eq!(last["schema"], "tailjump.error/1", "round {round}"),
            _ => panic!("round {round} ended with {code}"),
        }
    }
    println!("rounds by exit code: {codes:?}");
    // The mutator is only useful if it reaches every result.
    assert!(
        codes[3] > 100 && codes[5] > 100 && codes[0] > 10,
        "{codes:?}"
    );
}
