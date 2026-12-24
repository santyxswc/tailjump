/*
 * @file tests.rs
 * @brief Tests of the rules about items and of the check as a whole.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Tests of the rules about items and of the check as a whole.

use std::collections::BTreeMap;

use super::check;

/// @brief Checks files without header and formats the violations, leaving out
/// those about the header.
fn violations(files: &[(&str, &str)]) -> Vec<String> {
    let contents: BTreeMap<String, Vec<u8>> = files
        .iter()
        .map(|(path, text)| ((*path).to_owned(), text.as_bytes().to_vec()))
        .collect();
    check(&contents)
        .1
        .iter()
        .filter(|violation| violation.message != "does not start with a header comment")
        .map(ToString::to_string)
        .collect()
}

/// @brief Checks one file, `a.rs`, and leaves its name out of the result.
fn problems(source: &str) -> Vec<String> {
    violations(&[("a.rs", source)])
        .iter()
        .map(|violation| violation.trim_start_matches("a.rs:").to_owned())
        .collect()
}

/// @brief No problems.
const NONE: [&str; 0] = [];

#[test]
fn files_that_cannot_be_checked_are_reported() {
    let contents = BTreeMap::from([
        ("a.md".to_owned(), b"text".to_vec()),
        ("b.rs".to_owned(), vec![0xff]),
        ("c.rs".to_owned(), b"/* */\n\nfn (".to_vec()),
        ("d.sh".to_owned(), b"true\n".to_vec()),
    ]);
    let (checked, violations) = check(&contents);
    assert_eq!(checked, 3);
    let lines: Vec<String> = violations.iter().map(ToString::to_string).collect();
    assert_eq!(lines[0], "b.rs:1: is not valid UTF-8");
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("c.rs:3: cannot be parsed: "))
    );
    assert_eq!(
        lines.last().unwrap(),
        "d.sh:1: does not start with a header comment"
    );
}

#[test]
fn visible_items_need_a_comment() {
    let source = "
pub const A: u8 = 1;
pub(crate) static B: u8 = 1;
pub(super) type C = u8;
pub struct D { pub x: u8, y: u8 }
pub struct E(pub u8);
pub(crate) enum F { V { z: u8 } }
pub trait G { const H: u8; type I; fn j(); }
pub union K { pub l: u8 }
pub mod m { pub fn n() {} }
impl E { pub const O: u8 = 1; pub fn p() {} fn q() {} }
#[macro_export]
macro_rules! r { () => {} }
unsafe extern \"C\" { pub fn s(); pub static T: u8; pub type U; }
";
    let expected = [
        "2: constant `A`",
        "3: static `B`",
        "4: type `C`",
        "5: field `x`",
        "5: struct `D`",
        "6: struct `E`",
        "7: enum `F`",
        "7: field `z`",
        "7: variant `V`",
        "8: constant `H`",
        "8: method `j`",
        "8: trait `G`",
        "8: type `I`",
        "9: field `l`",
        "9: union `K`",
        "10: function `n`",
        "10: module `m`",
        "11: constant `O`",
        "11: method `p`",
        "13: macro `r`",
        "14: function `s`",
        "14: static `T`",
        "14: type `U`",
    ]
    .map(|item| format!("{item} has no doc comment"));
    assert_eq!(problems(source), expected);
}

#[test]
fn hidden_items_need_no_comment() {
    let source = "
use std::fmt;
pub use std::io;
extern crate alloc;
struct A { pub x: u8 }
enum B { V { z: u8 } }
trait C { fn d(); }
macro_rules! e { () => {} }
fn f() { pub struct Local; }
impl C for A { fn d() {} }
#[cfg(test)]
pub fn g() {}
#[cfg(all(unix, test))]
mod tests { pub fn h() {} }
";
    assert_eq!(problems(source), NONE);
    // This one is compiled into the crate.
    assert_eq!(
        problems("#[cfg(not(test))]\npub fn a() {}"),
        ["2: function `a` has no doc comment"]
    );
}

#[test]
fn a_comment_is_checked_wherever_it_is() {
    let source = "//! Text.
/// Text.
use std::fmt;
/// Text.
struct A {
    /// Text.
    x: u8,
}
/// Text.
impl A {
    /// Text.
    const B: u8 = 1;
}
/// Text.
enum C {
    /// Text.
    D,
}
fn e() {
    /// Text.
    struct F;
}
";
    let expected = [1, 2, 4, 6, 9, 11, 14, 16, 20]
        .map(|line| format!("{line}: the doc comment does not start with `@brief `"));
    assert_eq!(problems(source), expected);
}

#[test]
fn a_function_with_everything_documented() {
    let source = "
/// @brief Text.
///
/// @param first Text.
///
/// @param\\[out\\] r#type Text.
///
/// @return Text.
///
/// @retval `Err(_)` Text.
fn a(mut first: u8, second: &mut u8) -> io::Result<u8> {}
/// @brief Text.
fn b() -> () {}
/// @brief Text.
fn c() -> ! {}
/// @brief Text.
///
/// @param type Text.
///
/// @param pair Text.
fn d(r#type: u8, (x, y): (u8, u8), _: u8) {}
";
    assert_eq!(
        problems(source),
        [
            "6: `@param r#type` names no parameter",
            "11: `a` has no `@param second`",
        ]
    );
}

#[test]
fn parameters() {
    let source = "
/// @brief Text.
///
/// @param b Text.
///
/// @param a Text.
///
/// @param a Text.
///
/// @param c
fn f(a: u8, b: u8, c: u8, d: u8) {}
";
    assert_eq!(
        problems(source),
        [
            "6: `@param a` is not in the order of the parameters",
            "8: `@param a` is repeated",
            "10: `@param c` has no description",
            "11: `f` has no `@param d`",
        ]
    );
}

#[test]
fn returned_values() {
    let source = "
/// @brief Text.
fn a() -> &'static u8 {}
/// @brief Text.
fn b() -> Result<(), ()> {}
/// @brief Text.
///
/// @return
///
/// @retval Err Text.
///
/// @retval `` Text.
fn c() -> Result<(), ()> {}
";
    assert_eq!(
        problems(source),
        [
            "3: `a` has no `@return`",
            "5: `b` has no `@return`",
            "5: `b` returns a Result and has no `@retval`",
            "8: `@return` has no text",
            "10: `@retval` does not start with an expression in backticks",
            "12: `@retval` does not start with an expression in backticks",
        ]
    );
}

#[test]
fn methods_of_a_trait() {
    let source = "
/// @brief Text.
trait T {
    /// @brief Text.
    fn a(&self, x: u8) -> Result<(), ()>;
}
/// @brief Text.
impl T for () {
    /// @brief Text.
    fn a(&self, x: u8) -> Result<(), ()> {}
}
";
    assert_eq!(
        problems(source),
        [
            "5: `a` has no `@param x`",
            "5: `a` has no `@return`",
            "5: `a` returns a Result and has no `@retval`",
            "10: `a` has no `@param x`",
            "10: `a` has no `@return`",
        ]
    );
}

#[test]
fn tests_only_need_a_brief() {
    let source = "
/// @brief Text.
#[test]
fn a() -> Result<(), ()> {}
#[cfg(test)]
mod tests {
    /// @brief Text.
    fn b(x: u8) -> u8 {}
    /// Text.
    fn c() {}
}
";
    assert_eq!(
        problems(source),
        ["9: the doc comment does not start with `@brief `"]
    );
}

#[test]
fn modules_in_other_files() {
    let documented = "//! @brief Text.\n";
    let found = violations(&[
        (
            "src/lib.rs",
            "pub mod a;\npub mod b;\n/// @brief Text.\npub mod c;\npub mod gone;\nmod d;\n\
             /// @brief Text.\npub mod e { pub mod f; }\n#[path = \"other.rs\"]\npub mod g;\n",
        ),
        ("src/a.rs", documented),
        ("src/b/mod.rs", "pub mod inner;\n"),
        ("src/b/inner.rs", documented),
        ("src/c.rs", ""),
        ("src/d.rs", ""),
        ("src/e/f.rs", documented),
        ("src/other.rs", documented),
    ]);
    assert_eq!(
        found,
        [
            "src/lib.rs:2: module `b` has no doc comment, here or in its file",
            "src/lib.rs:5: module `gone` has no doc comment, here or in its file",
        ]
    );
}

#[test]
fn files_of_test_modules_are_test_code() {
    let helper = "/// @brief Text.\npub fn a(x: u8) {}\npub fn b() {}\n";
    let found = violations(&[
        ("src/lib.rs", "#[cfg(test)]\nmod tests;\nmod used;\n"),
        ("src/tests.rs", "pub mod deep;\n"),
        ("src/tests/deep.rs", helper),
        ("src/used.rs", helper),
        ("src/whole.rs", &format!("#![cfg(test)]\n{helper}")),
    ]);
    assert_eq!(
        found,
        [
            "src/used.rs:2: `a` has no `@param x`",
            "src/used.rs:3: function `b` has no doc comment",
        ]
    );
}
