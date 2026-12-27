/*
 * @file errors.rs
 * @brief Exit codes and messages when there is nothing to describe.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Exit codes and messages when there is nothing to describe.

use crate::support::{complaint, info, json, program, stdout, tailjump, write};

#[test]
fn wrong_arguments_exit_with_2() {
    let output = tailjump().output().expect("it starts");
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stdout, b"");
    assert!(String::from_utf8_lossy(&output.stderr).contains("Usage: tailjump"));

    for (arguments, expected) in [
        (&["info"][..], "<FILE>"),
        (&["unpack"], "<FILE>"),
        (&["repack"], "'repack'"),
        (&["unpack", "x", "--oep", "0xg"], "'0xg'"),
        (&["info", "x", "--max-size", "many"], "'many'"),
        (&["info", "x", "--format", "xml"], "'xml'"),
    ] {
        let output = tailjump().args(arguments).output().expect("it starts");
        let line = complaint(&output, 2);
        assert!(line.contains(expected), "{line}");
    }
}

#[test]
fn unreadable_input_exits_with_1() {
    let directory = env!("CARGO_TARGET_TMPDIR").into();
    let missing = write("errors-missing", b"");
    std::fs::remove_file(&missing).expect("it was just written");
    for path in [&missing, &directory] {
        for format in ["text", "json"] {
            let line = complaint(&info(path, &["--format", format]), 1);
            assert!(line.contains("cannot read"), "{line}");
        }
    }
}

#[test]
fn refused_input_exits_with_3() {
    let path = write("errors-refused", b"#!/bin/sh\n");
    let line = complaint(&info(&path, &[]), 3);
    assert!(line.contains("ENOEXEC"), "{line}");

    let output = info(&path, &["--format", "json"]);
    assert_eq!(output.stderr, b"");
    let report = json(&stdout(output, 3));
    assert_eq!(report["schema"], "tailjump.error/1");
    assert_eq!(report["kind"], "refused");
    assert_eq!(report["errno"], "ENOEXEC");
    assert!(report["message"].is_string());
}

#[test]
fn input_above_the_limit_exits_with_4() {
    let file = program(None);
    let path = write("errors-large", &file);
    let line = complaint(&info(&path, &["--max-size", "10"]), 4);
    assert!(line.contains("more than 10 bytes"), "{line}");
    // The limit itself is allowed, and so is the largest number.
    complaint(&info(&path, &["--max-size", "511"]), 4);
    stdout(info(&path, &["--max-size", "512"]), 0);
    stdout(info(&path, &["--max-size", &u64::MAX.to_string()]), 0);
}

#[cfg(target_os = "linux")]
#[test]
fn devices_do_not_defeat_the_limit_or_hide_errors() {
    complaint(&info(&"/dev/zero".into(), &["--max-size", "65536"]), 4);

    let path = write("errors-full", &program(None));
    let full = std::fs::File::options()
        .write(true)
        .open("/dev/full")
        .expect("Linux has it");
    let output = tailjump()
        .arg("info")
        .arg(&path)
        .stdout(full)
        .output()
        .expect("it starts");
    let line = complaint(&output, 1);
    assert!(line.contains("cannot write the output"), "{line}");
}
