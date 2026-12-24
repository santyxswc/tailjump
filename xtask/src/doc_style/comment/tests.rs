/*
 * @file tests.rs
 * @brief Tests of the form of doc comments.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Tests of the form of doc comments.

use super::Comment;

/// @brief Reads the comment of the only item of a source text.
fn comment(source: &str) -> Option<Comment> {
    let item: syn::ItemStruct = syn::parse_str(source).unwrap();
    Comment::new(&item.attrs)
}

/// @brief Checks the lines of a comment and formats the problems.
fn problems(lines: &[&str]) -> Vec<String> {
    let source = format!("/// {}\nstruct S;", lines.join("\n/// "));
    comment(&source)
        .unwrap()
        .check()
        .iter()
        .map(|problem| format!("{}: {}", problem.line, problem.message))
        .collect()
}

#[test]
fn a_correct_comment() {
    let lines = [
        "@brief Text on",
        "two lines, by a@b.",
        "",
        "Inline `@param[in]` is text.",
        "",
        "@param\\[out\\] name Text.",
        "",
        "@todo",
    ];
    assert_eq!(problems(&lines), [""; 0]);
}

#[test]
fn the_first_paragraph_is_the_brief() {
    let message = "1: the doc comment does not start with `@brief `";
    assert_eq!(problems(&["Text."]), [message]);
    assert_eq!(problems(&["@note Text.", "", "@brief Text."]), [message]);
    assert_eq!(
        problems(&["", "Text."]),
        ["2: the doc comment does not start with `@brief `"]
    );
    assert_eq!(problems(&[""]), [message]);
    assert_eq!(problems(&["@brief"]), ["1: `@brief` has no text"]);
}

#[test]
fn a_tag_starts_its_paragraph() {
    assert_eq!(
        problems(&["@brief Text.", "@note Text.", "", "Text", "@see Text."]),
        [
            "2: `@note` is in the middle of a paragraph, put a blank line before it",
            "5: `@see` is in the middle of a paragraph, put a blank line before it",
        ]
    );
}

#[test]
fn tags_that_are_not_in_the_convention() {
    assert_eq!(
        problems(&[
            "@brief Text.",
            "",
            "@throws Text.",
            "",
            "@param[in] name Text.",
            "",
            "@note: Text.",
        ]),
        [
            "3: `@throws` is not a tag of the convention",
            "5: `@param[` needs a backslash before the bracket",
            "7: `@note` is not followed by a space",
        ]
    );
}

#[test]
fn code_blocks_are_not_examined() {
    let lines = [
        "@brief Text.",
        "",
        "````text",
        "@throws",
        "```",
        "@param[in]",
        "````",
        "",
        "~~~",
        "@throws",
        "```",
        "~~~",
        "",
        "```inline```",
        "",
        "@throws Text.",
    ];
    assert_eq!(
        problems(&lines),
        ["16: `@throws` is not a tag of the convention"]
    );
}

#[test]
fn every_way_to_write_a_comment() {
    let block = comment("\n/**\n * @brief Text.\n *\n * @throws\n */\nstruct S;").unwrap();
    assert_eq!(block.check()[0].line, 5);
    assert_eq!(block.tags()[0].text, "Text.");
    let attribute = comment("#[doc = \"@brief Text.\"]\nstruct S;").unwrap();
    assert_eq!(attribute.check(), []);

    assert!(comment("#[doc = include_str!(\"a\")]\nstruct S;").is_none());
    assert!(comment("#[doc(hidden)]\nstruct S;").is_none());
}

#[test]
fn tags_have_the_text_of_their_paragraph() {
    let source = "/// @brief One\n/// two.\n///\n/// Text.\n///\n/// @param\\[out\\] a Three\n/// four.\nstruct S;";
    let tags = comment(source).unwrap().tags();
    let found: Vec<_> = tags
        .iter()
        .map(|tag| (tag.line, tag.name.as_str(), tag.text.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (1, "brief", "One two."),
            (6, "param", "\\[out\\] a Three four.")
        ]
    );
    assert_eq!(tags[1].parameter(), ("a", "Three four."));
}
