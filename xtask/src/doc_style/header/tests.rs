/*
 * @file tests.rs
 * @brief Tests of the header rule.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Tests of the header rule.

use super::{Syntax, check, syntax};

/// @brief The tags of a correct header, one per line.
const TAGS: [&str; 6] = [
    "@file a.x",
    "@brief Text.",
    "@author Somebody",
    "@date 2026-12-24",
    "@since 0.1.0",
    "@copyright Apache-2.0",
];

/// @brief Writes a header as a block comment.
fn block(tags: &[&str]) -> String {
    format!("/*\n * {}\n */\n", tags.join("\n * "))
}

/// @brief Checks a text and formats the problems.
fn problems(text: &str, syntax: Syntax) -> Vec<String> {
    check("dir/a.x", text, syntax)
        .iter()
        .map(|problem| format!("{}: {}", problem.line, problem.message))
        .collect()
}

#[test]
fn the_kind_of_a_file() {
    for (path, expected) in [
        ("a/b.rs", Some(Syntax::Rust)),
        ("b.c", Some(Syntax::C)),
        ("b.h", Some(Syntax::C)),
        ("b.sh", Some(Syntax::Hash)),
        ("b.py", Some(Syntax::Hash)),
        ("a/Dockerfile", Some(Syntax::Hash)),
        ("a/dev.Dockerfile", Some(Syntax::Hash)),
        ("Makefile", Some(Syntax::Hash)),
        ("b.asm", Some(Syntax::Semicolon)),
        ("b.s", Some(Syntax::Semicolon)),
        ("README.md", None),
        ("Cargo.lock", None),
        ("LICENSE", None),
        (".gitignore", None),
    ] {
        assert_eq!(syntax(path, b"text"), expected, "{path}");
    }
    assert_eq!(syntax("bin/tool", b"#!/bin/sh\n"), Some(Syntax::Hash));
    assert_eq!(syntax("a.md", b"#!/bin/sh\n"), None);
}

#[test]
fn correct_headers() {
    let none: [&str; 0] = [];
    assert_eq!(problems(&block(&TAGS), Syntax::Rust), none);
    assert_eq!(problems(&block(&TAGS), Syntax::C), none);
    let hash = format!("# {}\n", TAGS.join("\n# "));
    assert_eq!(problems(&hash, Syntax::Hash), none);
    assert_eq!(problems(&format!("#!/bin/sh\n{hash}"), Syntax::Hash), none);
    let semicolon = format!("; {}\nbits 64\n", TAGS.join("\n; "));
    assert_eq!(problems(&semicolon, Syntax::Semicolon), none);

    let mut tags = TAGS.to_vec();
    tags.insert(2, "@details\n *   More, on\n *   two lines.");
    assert_eq!(problems(&block(&tags), Syntax::Rust), none);
}

#[test]
fn a_header_must_be_there() {
    let missing = ["1: does not start with a header comment"];
    assert_eq!(problems("", Syntax::Rust), missing);
    assert_eq!(problems("/* open", Syntax::Rust), missing);
    assert_eq!(
        problems(&format!("\n{}", block(&TAGS)), Syntax::Rust),
        missing
    );
    assert_eq!(problems("#!/bin/sh\nset -eu\n", Syntax::Hash), missing);
    for start in ["/** x */", "/*! x */"] {
        assert_eq!(
            problems(start, Syntax::Rust),
            ["1: the header is a doc comment, use `/*`"]
        );
    }
}

#[test]
fn every_required_tag_is_needed() {
    for (index, tag) in TAGS.iter().enumerate() {
        let mut tags = TAGS.to_vec();
        tags.remove(index);
        let name = tag.split(' ').next().unwrap();
        assert_eq!(
            problems(&block(&tags), Syntax::Rust),
            [format!("1: the header has no `{name}`")]
        );
    }
    assert_eq!(
        problems(
            &format!("#!/bin/sh\n# {}\n", TAGS[1..].join("\n# ")),
            Syntax::Hash
        ),
        ["2: the header has no `@file`"]
    );
}

#[test]
fn order_repetition_and_other_tags() {
    let mut tags = TAGS.to_vec();
    tags.swap(0, 1);
    assert_eq!(
        problems(&block(&tags), Syntax::Rust),
        ["3: `@file` is out of order"]
    );
    let mut tags = TAGS.to_vec();
    tags.insert(3, "@author Another");
    tags.push("@version 1.0.0");
    assert_eq!(
        problems(&block(&tags), Syntax::Rust),
        [
            "5: `@author` is repeated",
            "9: `@version` does not belong in a header",
        ]
    );
}

#[test]
fn values() {
    for (index, value, message) in [
        (0, "@file b.x", "`@file` is `b.x` and the file is `a.x`"),
        (1, "@brief", "`@brief` has no value"),
        (
            3,
            "@date 24-12-2026",
            "`@date` is `24-12-2026` and not YYYY-MM-DD",
        ),
        (
            3,
            "@date 2026-13-01",
            "`@date` is `2026-13-01` and not YYYY-MM-DD",
        ),
        (
            3,
            "@date 2026-12-00",
            "`@date` is `2026-12-00` and not YYYY-MM-DD",
        ),
        (
            3,
            "@date 2026-12",
            "`@date` is `2026-12` and not YYYY-MM-DD",
        ),
        (
            4,
            "@since 0.1",
            "`@since` is `0.1` and not a version like 0.1.0",
        ),
        (
            4,
            "@since 0.1.x",
            "`@since` is `0.1.x` and not a version like 0.1.0",
        ),
    ] {
        let mut tags = TAGS.to_vec();
        tags[index] = value;
        assert_eq!(
            problems(&block(&tags), Syntax::Rust),
            [format!("{}: {message}", index + 2)]
        );
    }
}
