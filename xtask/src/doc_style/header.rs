/*
 * @file header.rs
 * @brief Checks the comment at the start of every code file.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Checks the comment at the start of every code file.

use super::Problem;

/// @brief How a language writes the header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Syntax {
    /// @brief A block comment that is not a doc comment.
    Rust,
    /// @brief A block comment.
    C,
    /// @brief Lines that start with `#`, after the shebang if there is one.
    Hash,
    /// @brief Lines that start with `;`.
    Semicolon,
}

/// @brief The tags of a header in their order, and whether each is required.
const TAGS: [(&str, bool); 7] = [
    ("file", true),
    ("brief", true),
    ("details", false),
    ("author", true),
    ("date", true),
    ("since", true),
    ("copyright", true),
];

/// @brief Directory whose YAML files are programs that GitHub runs, not
/// configuration.
const WORKFLOWS: &str = ".github/workflows/";

/// @brief Extensions of documentation, configuration and data.
const NOT_CODE: [&str; 8] = ["md", "toml", "yml", "yaml", "json", "lock", "txt", "csv"];

/// @brief Decides whether a file is code, and in which syntax.
///
/// @param path Path of the file.
///
/// @param bytes Its contents. A shebang marks a script without extension.
///
/// @return `None` if the file carries no header.
pub fn syntax(path: &str, bytes: &[u8]) -> Option<Syntax> {
    let name = file_name(path);
    if matches!(name, "Dockerfile" | "Makefile" | "makefile" | "GNUmakefile") {
        return Some(Syntax::Hash);
    }
    let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
    match extension {
        "rs" => Some(Syntax::Rust),
        // Assembly with the capital letter goes through the C preprocessor.
        "c" | "h" | "S" => Some(Syntax::C),
        "sh" | "py" | "mk" | "Dockerfile" => Some(Syntax::Hash),
        "asm" | "s" => Some(Syntax::Semicolon),
        "yml" | "yaml" if path.starts_with(WORKFLOWS) => Some(Syntax::Hash),
        _ if NOT_CODE.contains(&extension) => None,
        _ => bytes.starts_with(b"#!").then_some(Syntax::Hash),
    }
}

/// @brief Takes the last component of a path.
///
/// @param path The path.
///
/// @return The name of the file.
fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// @brief Checks the header of a file.
///
/// @param path Path of the file.
///
/// @param text Its contents.
///
/// @param syntax How it writes comments.
///
/// @return The problems.
pub fn check(path: &str, text: &str, syntax: Syntax) -> Vec<Problem> {
    let lines = match syntax {
        Syntax::Rust if text.starts_with("/**") || text.starts_with("/*!") => {
            return vec![Problem::new(1, "the header is a doc comment, use `/*`")];
        }
        Syntax::Rust | Syntax::C => block(text),
        Syntax::Hash => prefixed(text, '#'),
        Syntax::Semicolon => prefixed(text, ';'),
    };
    let Some(&(first, _)) = lines.first() else {
        return vec![Problem::new(1, "does not start with a header comment")];
    };

    let mut problems = Vec::new();
    let mut seen = [false; TAGS.len()];
    let mut next = 0;
    for (line, name, value) in tags(&lines) {
        let Some(position) = TAGS.iter().position(|(tag, _)| *tag == name) else {
            problems.push(Problem::new(
                line,
                format!("`@{name}` does not belong in a header"),
            ));
            continue;
        };
        if seen[position] {
            problems.push(Problem::new(line, format!("`@{name}` is repeated")));
        } else if position < next {
            problems.push(Problem::new(line, format!("`@{name}` is out of order")));
        }
        seen[position] = true;
        next = next.max(position + 1);
        if let Some(message) = wrong_value(name, &value, file_name(path)) {
            problems.push(Problem::new(line, message));
        }
    }
    for ((tag, required), seen) in TAGS.iter().zip(seen) {
        if *required && !seen {
            problems.push(Problem::new(first, format!("the header has no `@{tag}`")));
        }
    }
    problems
}

/// @brief Takes the lines of the block comment at the start of a text.
///
/// @param text The text.
///
/// @return Number and contents of each line, without the leading asterisk.
/// Nothing if there is no complete comment.
fn block(text: &str) -> Vec<(usize, &str)> {
    let Some((comment, _)) = text
        .strip_prefix("/*")
        .and_then(|rest| rest.split_once("*/"))
    else {
        return Vec::new();
    };
    comment
        .lines()
        .enumerate()
        .map(|(index, line)| {
            let line = line.trim();
            (index + 1, line.strip_prefix('*').unwrap_or(line).trim())
        })
        .collect()
}

/// @brief Takes the first lines of a text as long as they are comments.
///
/// @param text The text. A shebang is skipped.
///
/// @param marker Character that starts a comment.
///
/// @return Number and contents of each line, without the marker.
fn prefixed(text: &str, marker: char) -> Vec<(usize, &str)> {
    text.lines()
        .enumerate()
        .skip(usize::from(text.starts_with("#!")))
        .map_while(|(index, line)| {
            let line = line.strip_prefix(marker)?;
            Some((index + 1, line.trim_start_matches(marker).trim()))
        })
        .collect()
}

/// @brief Splits a header into its tags.
///
/// @param lines Lines of the comment.
///
/// @return Line, name and value of each tag. The value includes the lines that
/// continue it.
fn tags<'a>(lines: &[(usize, &'a str)]) -> Vec<(usize, &'a str, String)> {
    let mut tags: Vec<(usize, &str, String)> = Vec::new();
    for &(number, line) in lines {
        if let Some(tag) = line.strip_prefix('@') {
            let (name, value) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
            tags.push((number, name, value.trim().to_owned()));
        } else if let Some((_, _, value)) = tags.last_mut()
            && !line.is_empty()
        {
            if !value.is_empty() {
                value.push(' ');
            }
            value.push_str(line);
        }
    }
    tags
}

/// @brief Checks the value of a tag.
///
/// @param tag Name of the tag.
///
/// @param value Its value.
///
/// @param name Name of the file.
///
/// @return What is wrong with the value, or `None` if it is right.
fn wrong_value(tag: &str, value: &str, name: &str) -> Option<String> {
    if value.is_empty() {
        return Some(format!("`@{tag}` has no value"));
    }
    match tag {
        "file" if value != name => Some(format!("`@file` is `{value}` and the file is `{name}`")),
        "date" if !is_date(value) => Some(format!("`@date` is `{value}` and not YYYY-MM-DD")),
        "since" if !is_version(value) => Some(format!(
            "`@since` is `{value}` and not a version like 0.1.0"
        )),
        _ => None,
    }
}

/// @brief Tells whether a text is a date.
///
/// @param text The text.
///
/// @return Whether it has the form YYYY-MM-DD, with a possible month and day.
fn is_date(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    let number = |part: &str, digits: usize| {
        (part.len() == digits && is_number(part))
            .then(|| part.parse::<u32>().ok())
            .flatten()
    };
    let [year, month, day] = parts[..] else {
        return false;
    };
    number(year, 4).is_some()
        && number(month, 2).is_some_and(|month| (1..=12).contains(&month))
        && number(day, 2).is_some_and(|day| (1..=31).contains(&day))
}

/// @brief Tells whether a text is a version.
///
/// @param text The text.
///
/// @return Whether it is three numbers separated by dots.
fn is_version(text: &str) -> bool {
    text.split('.').count() == 3 && text.split('.').all(is_number)
}

/// @brief Tells whether a text consists of digits.
///
/// @param text The text.
///
/// @return `false` also if it is empty.
fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests;
