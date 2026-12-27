/*
 * @file support.rs
 * @brief Builds input files and runs the program.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Builds input files and runs the program.

use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::Value;
use tailjump_elf::{Header, Segment};

/// @brief Address of the first page of the test programs.
const BASE: u64 = 0x40_0000;

/// @brief Writes a file for one test.
///
/// The name must be unique, because the tests run at the same time.
///
/// @param name Name of the file in the directory of the tests.
///
/// @param contents Bytes of the file.
///
/// @return Path of the file.
pub fn write(name: impl AsRef<OsStr>, contents: &[u8]) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name.as_ref());
    std::fs::write(&path, contents).expect("the directory of the tests is writable");
    path
}

/// @brief The program, ready to receive arguments.
///
/// @return The command, without arguments.
pub fn tailjump() -> Command {
    Command::new(env!("CARGO_BIN_EXE_tailjump"))
}

/// @brief Runs `tailjump info` with a file and more arguments.
///
/// @param path The file to describe.
///
/// @param arguments What follows the path, such as `--format json`.
///
/// @return The exit status and everything that was written.
pub fn info(path: &PathBuf, arguments: &[&str]) -> Output {
    command("info", path, arguments)
}

/// @brief Runs a command of the program with a file and more arguments.
///
/// @param name Name of the command.
///
/// @param path The file.
///
/// @param arguments What follows the path.
///
/// @return The exit status and everything that was written.
pub fn command(name: &str, path: &PathBuf, arguments: &[&str]) -> Output {
    tailjump()
        .arg(name)
        .arg(path)
        .args(arguments)
        .output()
        .expect("the program starts")
}

/// @brief Checks the exit code and gives the standard output.
///
/// A program that a signal ended has no code, so it fails here too.
///
/// @param output Result of running the program.
///
/// @param code The exit code it must have.
///
/// @return The standard output, which must be UTF-8.
pub fn stdout(output: Output, code: i32) -> String {
    let errors = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(code), "{errors}");
    String::from_utf8(output.stdout).expect("the output is UTF-8")
}

/// @brief Checks the exit code and gives the only line of the standard error.
///
/// @param output Result of running the program. Its standard output must be empty.
///
/// @param code The exit code it must have.
///
/// @return The line, without its line feed.
pub fn complaint(output: &Output, code: i32) -> String {
    assert_eq!(output.status.code(), Some(code));
    assert_eq!(output.stdout, b"");
    let text = String::from_utf8(output.stderr.clone()).expect("the output is UTF-8");
    let line = text.strip_suffix('\n').expect("the line is complete");
    assert!(line.starts_with("tailjump: "), "{line}");
    assert!(!line.contains(char::is_control), "{line:?}");
    line.to_owned()
}

/// @brief Reads a JSON report, which must end in a line feed.
///
/// @param text Standard output of the program.
///
/// @return The parsed report.
pub fn json(text: &str) -> Value {
    assert!(text.ends_with("}\n"), "{text}");
    serde_json::from_str(text).expect("the output is JSON")
}

/// @brief A static program of one segment, which is readable, writable and
/// executable.
///
/// @param code Its instructions. The first one is at 0x400100.
///
/// @param memory Size of the segment in memory, not less than 0x200.
///
/// @return The bytes of the file.
pub fn program_with(code: &[u8], memory: u64) -> Vec<u8> {
    let segment = Segment {
        p_type: 1,
        p_flags: 7,
        p_vaddr: BASE,
        p_filesz: 0x200,
        p_memsz: memory,
        p_align: 4096,
        ..Segment::default()
    };
    let header = Header {
        e_entry: BASE + 0x100,
        e_phnum: 1,
        ..Header::default()
    };
    let mut file = [&header.to_bytes()[..], &segment.to_bytes()].concat();
    file.resize(0x100, 0);
    file.extend(code);
    assert!(file.len() <= 0x200, "the code is too long");
    file.resize(0x200, 0);
    file
}

/// @brief A static program that says hello, with an optional interpreter.
///
/// Its headers and its code are in the same readable and executable segment.
///
/// @param interpreter Contents of `PT_INTERP`, with the final NUL, or `None` for
/// a file without that program header.
///
/// @return The bytes of the file.
pub fn program(interpreter: Option<&[u8]>) -> Vec<u8> {
    let path = interpreter.unwrap_or_default();
    let mut segments = vec![Segment {
        p_type: 1,
        p_flags: 5,
        p_vaddr: BASE,
        p_filesz: 0x200,
        p_memsz: 0x200,
        p_align: 4096,
        ..Segment::default()
    }];
    if interpreter.is_some() {
        segments.push(Segment {
            p_type: 3,
            p_flags: 4,
            p_offset: 0x200,
            p_vaddr: BASE + 0x200,
            p_filesz: path.len() as u64,
            p_memsz: path.len() as u64,
            p_align: 1,
            ..Segment::default()
        });
    }
    let header = Header {
        e_entry: BASE + 0x100,
        e_phnum: u16::try_from(segments.len()).expect("one or two"),
        ..Header::default()
    };
    let mut file = header.to_bytes().to_vec();
    for segment in segments {
        file.extend(segment.to_bytes());
    }
    file.resize(0x100, 0);
    // write(1, message, 6), then exit(0).
    file.extend(b"\xb8\x01\0\0\0\xbf\x01\0\0\0\xbe\x22\x01\x40\0\xba\x06\0\0\0\x0f\x05");
    file.extend(b"\xb8\x3c\0\0\0\x31\xff\x0f\x05\0\0\0hello\n");
    file.resize(0x200, 0);
    file.extend(path);
    file
}
