/*
 * @file comment.rs
 * @brief Reads a doc comment and checks the form of its tags.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Reads a doc comment and checks the form of its tags.

use syn::{Attribute, Expr, ExprLit, Lit, Meta};

use super::Problem;

/// @brief The tags that a doc comment may use.
const TAGS: [&str; 15] = [
    "brief",
    "details",
    "param",
    "tparam",
    "return",
    "retval",
    "pre",
    "post",
    "invariant",
    "note",
    "warning",
    "see",
    "example",
    "deprecated",
    "todo",
];

/// @brief One line of a doc comment.
#[derive(Debug)]
struct Line {
    /// @brief Line of the file, counted from 1.
    number: usize,
    /// @brief The text without the comment marker and the spaces around it.
    text: String,
    /// @brief Whether it is part of a fenced code block, fences included.
    code: bool,
}

/// @brief One tag with the paragraph that follows it.
#[derive(Debug, PartialEq, Eq)]
pub struct Tag {
    /// @brief Line of the file, counted from 1.
    pub line: usize,
    /// @brief Name without the at sign.
    pub name: String,
    /// @brief The rest of the paragraph, in one line.
    pub text: String,
}

impl Tag {
    /// @brief Splits the text of a `@param` tag.
    ///
    /// @return Name of the parameter and its description. A direction in
    /// brackets is left out.
    pub fn parameter(&self) -> (&str, &str) {
        let text = ["\\[", "["]
            .iter()
            .find_map(|bracket| self.text.strip_prefix(bracket))
            .and_then(|rest| rest.split_once(']'))
            .map_or(self.text.as_str(), |(_, rest)| rest.trim_start());
        text.split_once(' ').unwrap_or((text, ""))
    }
}

/// @brief The doc comment of one item.
#[derive(Debug)]
pub struct Comment {
    /// @brief Its lines.
    lines: Vec<Line>,
}

impl Comment {
    /// @brief Joins the doc comments among the attributes of an item.
    ///
    /// @param attributes Attributes of the item.
    ///
    /// @return `None` if there is no doc comment. Text taken from another file
    /// with `include_str!` does not count as one.
    pub fn new(attributes: &[Attribute]) -> Option<Self> {
        let mut lines = Vec::new();
        for attribute in attributes {
            if let Meta::NameValue(pair) = &attribute.meta
                && pair.path.is_ident("doc")
                && let Expr::Lit(ExprLit {
                    lit: Lit::Str(text),
                    ..
                }) = &pair.value
            {
                let first = attribute.pound_token.span.start().line;
                let text = text.value();
                // Only the lines of a block comment can start with an asterisk
                // that is not part of the text.
                let block = text.contains('\n');
                for (index, line) in text.split('\n').enumerate() {
                    let line = line.trim();
                    let line = line.strip_prefix('*').filter(|_| block).unwrap_or(line);
                    lines.push(Line {
                        number: first + index,
                        text: line.trim().to_owned(),
                        code: false,
                    });
                }
            }
        }
        mark_code(&mut lines);
        (!lines.is_empty()).then_some(Self { lines })
    }

    /// @brief Splits the comment into its tags.
    ///
    /// A tag in the middle of a paragraph counts too. It is reported once, by
    /// [`Self::check`], and not a second time as a missing tag.
    ///
    /// @return The tags in their order.
    pub fn tags(&self) -> Vec<Tag> {
        let mut tags: Vec<Tag> = Vec::new();
        let mut open = false;
        for line in &self.lines {
            if line.code || line.text.is_empty() {
                open = false;
            } else if let Some((name, rest)) = split_tag(&line.text) {
                open = true;
                tags.push(Tag {
                    line: line.number,
                    name: name.to_owned(),
                    text: rest.trim().to_owned(),
                });
            } else if open && let Some(tag) = tags.last_mut() {
                if !tag.text.is_empty() {
                    tag.text.push(' ');
                }
                tag.text.push_str(&line.text);
            }
        }
        tags
    }

    /// @brief Checks what holds for the comment of any item.
    ///
    /// @return The problems.
    pub fn check(&self) -> Vec<Problem> {
        let mut problems = Vec::new();

        let first = self.lines.iter().find(|line| !line.text.is_empty());
        let number = first.or(self.lines.first()).map_or(1, |line| line.number);
        if first.is_none_or(|line| line.text != "@brief" && !line.text.starts_with("@brief ")) {
            problems.push(Problem::new(
                number,
                "the doc comment does not start with `@brief `",
            ));
        }

        let mut in_paragraph = false;
        for line in &self.lines {
            if let Some((name, rest)) = split_tag(&line.text)
                && !line.code
            {
                if !TAGS.contains(&name) {
                    problems.push(Problem::new(
                        line.number,
                        format!("`@{name}` is not a tag of the convention"),
                    ));
                } else if !rest.is_empty()
                    && !rest.starts_with([' ', '['])
                    && !is_escaped(name, rest)
                {
                    problems.push(Problem::new(
                        line.number,
                        format!("`@{name}` is not followed by a space"),
                    ));
                }
                if in_paragraph {
                    problems.push(Problem::new(
                        line.number,
                        format!(
                            "`@{name}` is in the middle of a paragraph, put a blank line before it"
                        ),
                    ));
                }
            }
            if !line.code && has_open_bracket(&line.text) {
                problems.push(Problem::new(
                    line.number,
                    "`@param[` needs a backslash before the bracket",
                ));
            }
            in_paragraph = !line.text.is_empty();
        }

        for tag in self.tags() {
            if tag.name == "brief" && tag.text.is_empty() {
                problems.push(Problem::new(tag.line, "`@brief` has no text"));
            }
        }
        problems
    }
}

/// @brief Marks the lines of fenced code blocks.
///
/// @param lines Lines of one comment.
fn mark_code(lines: &mut [Line]) {
    let mut open: Option<(char, usize)> = None;
    for line in lines {
        let fence = ['`', '~'].into_iter().find_map(|mark| {
            let rest = line.text.trim_start_matches(mark);
            let length = line.text.len() - rest.len();
            (length >= 3).then_some((mark, length, rest))
        });
        line.code = open.is_some();
        match (open, fence) {
            // A line with a backtick after the fence is inline code.
            (None, Some((mark, length, rest))) if !(mark == '`' && rest.contains('`')) => {
                open = Some((mark, length));
                line.code = true;
            }
            (Some((mark, length)), Some((other, longer, "")))
                if mark == other && longer >= length =>
            {
                open = None;
            }
            _ => {}
        }
    }
}

/// @brief Splits a line that starts with a tag.
///
/// @param text The line.
///
/// @return Name of the tag and what follows it, or `None` if the line does not
/// start with one.
fn split_tag(text: &str) -> Option<(&str, &str)> {
    let tag = text.strip_prefix('@')?;
    let end = tag
        .find(|character: char| !character.is_ascii_alphanumeric() && character != '_')
        .unwrap_or(tag.len());
    (end > 0).then(|| tag.split_at(end))
}

/// @brief Tells whether a tag is followed by a direction written correctly.
///
/// @param name Name of the tag.
///
/// @param rest What follows it.
///
/// @return Whether it is `@param` with a bracket after a backslash.
fn is_escaped(name: &str, rest: &str) -> bool {
    name == "param" && rest.starts_with("\\[")
}

/// @brief Looks for a direction whose bracket rustdoc would read as a link.
///
/// @param text One line.
///
/// @return Whether there is one outside inline code.
fn has_open_bracket(text: &str) -> bool {
    text.split('`')
        .step_by(2)
        .any(|part| part.contains("@param["))
}

#[cfg(test)]
mod tests;
