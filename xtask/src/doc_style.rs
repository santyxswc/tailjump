/*
 * @file doc_style.rs
 * @brief Checks the documentation convention of ADR 0007.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Checks the documentation convention of ADR 0007.
//!
//! The rules look at the source text. What a macro generates, and what is
//! written inside the invocation of one, is not checked.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::workspace;

mod comment;
pub mod files;
mod header;
mod items;
mod modules;

/// @brief One place where a file does not follow the convention.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Violation {
    /// @brief Path from the root of the repository.
    path: String,
    /// @brief Line, counted from 1.
    line: usize,
    /// @brief What is wrong.
    message: String,
}

impl fmt::Display for Violation {
    /// @brief Writes `path:line: message`.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.path, self.line, self.message)
    }
}

/// @brief A problem in a file that the caller knows.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Problem {
    /// @brief Line, counted from 1.
    line: usize,
    /// @brief What is wrong.
    message: String,
}

impl Problem {
    /// @brief Describes a problem.
    ///
    /// @param line Line, counted from 1.
    ///
    /// @param message What is wrong.
    ///
    /// @return The problem.
    fn new(line: usize, message: impl Into<String>) -> Self {
        Self {
            line,
            message: message.into(),
        }
    }
}

/// @brief Runs `cargo xtask doc-style`.
///
/// @param args Arguments after the subcommand. There are none.
///
/// @return Nothing. The violations are printed.
///
/// @retval `Err(_)` A file does not follow the convention, or the files cannot
/// be listed.
pub fn run(args: &[String]) -> Result<(), String> {
    if !args.is_empty() {
        return Err("doc-style takes no arguments".to_owned());
    }
    let root = workspace::root()?;
    let mut contents = BTreeMap::new();
    let mut violations = Vec::new();
    for path in files::list(&root)? {
        match std::fs::read(root.join(&path)) {
            Ok(bytes) => {
                contents.insert(path, bytes);
            }
            Err(error) => violations.push(Violation {
                path,
                line: 1,
                message: format!("cannot be read: {error}"),
            }),
        }
    }
    let (checked, found) = check(&contents);
    violations.extend(found);
    violations.sort();
    for violation in &violations {
        eprintln!("{violation}");
    }
    if !violations.is_empty() {
        Err(format!("doc-style: {} violations", violations.len()))
    } else if checked == 0 {
        // A listing that went wrong must not look like a clean repository.
        Err("doc-style: found no code files".to_owned())
    } else {
        println!("doc-style: {checked} files checked");
        Ok(())
    }
}

/// @brief Checks a set of files.
///
/// @param contents Contents of every file, by path from the root. Those that
/// are not code are ignored.
///
/// @return How many files are code, and the violations in them.
fn check(contents: &BTreeMap<String, Vec<u8>>) -> (usize, Vec<Violation>) {
    let mut checked = 0;
    let mut violations = Vec::new();
    let mut parsed = BTreeMap::new();
    let mut add = |path: &str, problems: Vec<Problem>| {
        violations.extend(
            problems
                .into_iter()
                .map(|Problem { line, message }| Violation {
                    path: path.to_owned(),
                    line,
                    message,
                }),
        );
    };

    for (path, bytes) in contents {
        let Some(syntax) = header::syntax(path, bytes) else {
            continue;
        };
        checked += 1;
        let Ok(text) = std::str::from_utf8(bytes) else {
            add(path, vec![Problem::new(1, "is not valid UTF-8")]);
            continue;
        };
        add(path, header::check(path, text, syntax));
        if syntax == header::Syntax::Rust {
            match syn::parse_file(text) {
                Ok(file) => {
                    parsed.insert(path.clone(), file);
                }
                Err(error) => {
                    let line = error.span().start().line.max(1);
                    let message = format!("cannot be parsed: {error}");
                    add(path, vec![Problem::new(line, message)]);
                }
            }
        }
    }

    let tests: BTreeSet<String> = modules::test_files(&parsed);
    for (path, file) in &parsed {
        let test = tests.contains(path);
        add(path, items::check(file, test));
        if !test {
            add(path, modules::undocumented(path, file, &parsed));
        }
    }
    violations.sort();
    (checked, violations)
}

#[cfg(test)]
mod tests;
