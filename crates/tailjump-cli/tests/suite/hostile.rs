/*
 * @file hostile.rs
 * @brief Text chosen by the author of a sample cannot control the terminal.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Text chosen by the author of a sample cannot control the terminal.

use crate::support::{info, json, program, stdout, write};

/// @brief An interpreter path with a colour, a forged line and invalid UTF-8.
const PATH: &[u8] = b"/lib\x1b[31m\nverdict      harmless\r\x07\xff\xfe\0";

/// @brief The same path as it must be shown.
const SHOWN: &str = r"/lib\x1b[31m\x0averdict      harmless\x0d\x07\xff\xfe";

/// @brief Checks that a terminal would interpret nothing but line feeds.
///
/// @param bytes What the program wrote.
fn assert_harmless(bytes: &[u8]) {
    let bad = bytes
        .iter()
        .find(|b| (**b < 0x20 && **b != b'\n') || **b == 0x7f);
    assert_eq!(bad, None, "{}", String::from_utf8_lossy(bytes));
}

#[test]
fn an_interpreter_path_is_escaped_in_text() {
    let path = write("hostile-text", &program(Some(PATH)));
    let output = info(&path, &[]);
    assert_harmless(&output.stdout);
    let text = stdout(output, 0);
    assert!(
        text.contains(&format!("\ninterpreter  {SHOWN}\n")),
        "{text}"
    );
    let verdicts = text.lines().filter(|line| line.starts_with("verdict"));
    assert_eq!(verdicts.count(), 1);
}

#[test]
fn an_interpreter_path_is_escaped_in_json() {
    let path = write("hostile-json", &program(Some(PATH)));
    let output = info(&path, &["--format", "json"]);
    assert_harmless(&output.stdout);
    assert_eq!(json(&stdout(output, 0))["interpreter"], SHOWN);
}

/// @brief A sample also reaches the terminal through its name, for example in
/// `tailjump info *`.
#[cfg(unix)]
#[test]
fn a_file_name_is_escaped_in_every_message() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    use crate::support::{complaint, tailjump};

    let name = OsStr::from_bytes(b"hostile-\x1b[2J\nverdict\xff");
    let shown = r"hostile-\x1b[2J\x0averdict\xff";

    let path = write(name, &program(None));
    let output = info(&path, &[]);
    assert_harmless(&output.stdout);
    let text = stdout(output, 0);
    let first = text.lines().next().expect("there are lines");
    assert!(first.ends_with(shown), "{first}");

    assert!(complaint(&info(&path, &["--max-size", "1"]), 4).contains(shown));
    write(name, b"text");
    assert!(complaint(&info(&path, &[]), 3).contains(shown));
    std::fs::remove_file(&path).expect("it was just written");
    assert!(complaint(&info(&path, &[]), 1).contains(shown));

    // As an extra argument it is the argument parser that repeats it.
    let output = tailjump().args(["info", "x"]).arg(name).output();
    complaint(&output.expect("it starts"), 2);
}
