/*
 * @file modules.rs
 * @brief Follows the module declarations between the files of a crate.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Follows the module declarations between the files of a crate.
//!
//! Two rules need more than one file: the documentation of `pub mod name;` can
//! be at the top of the other file, and a file is test code if the declaration
//! that names it is.

use std::collections::{BTreeMap, BTreeSet};

use syn::{Attribute, Expr, ExprLit, File, Item, Lit, Meta};

use super::Problem;
use super::comment::Comment;
use super::items::{is_test, is_visible};

/// @brief A module whose contents are in another file.
struct Declaration {
    /// @brief Name, after the names of the inline modules around it.
    path: Vec<String>,
    /// @brief Value of its `path` attribute.
    file: Option<String>,
    /// @brief Line of the declaration.
    line: usize,
    /// @brief Whether it is visible outside the module that has it.
    visible: bool,
    /// @brief Whether the declaration has a doc comment.
    documented: bool,
    /// @brief Whether it is only compiled for tests.
    test: bool,
}

/// @brief Finds the files that are only compiled for tests.
///
/// @param files The parsed files, by path.
///
/// @return Their paths.
pub fn test_files(files: &BTreeMap<String, File>) -> BTreeSet<String> {
    let mut tests = BTreeSet::new();
    let mut pending: Vec<&str> = Vec::new();
    for (path, file) in files {
        if is_test(&file.attrs) {
            pending.push(path);
        }
        for declaration in declarations(&file.items) {
            if declaration.test {
                pending.extend(find(path, &declaration, files));
            }
        }
    }
    while let Some(path) = pending.pop() {
        if tests.insert(path.to_owned())
            && let Some(file) = files.get(path)
        {
            for declaration in declarations(&file.items) {
                pending.extend(find(path, &declaration, files));
            }
        }
    }
    tests
}

/// @brief Finds the visible modules without documentation in either file.
///
/// @param path Path of the file with the declarations.
///
/// @param file The file.
///
/// @param files All parsed files, by path.
///
/// @return One problem for each declaration.
pub fn undocumented(path: &str, file: &File, files: &BTreeMap<String, File>) -> Vec<Problem> {
    declarations(&file.items)
        .iter()
        .filter(|declaration| {
            declaration.visible
                && !declaration.test
                && !declaration.documented
                && find(path, declaration, files)
                    .and_then(|path| files.get(path))
                    .is_none_or(|file| Comment::new(&file.attrs).is_none())
        })
        .map(|declaration| {
            let name = declaration.path.join("::");
            Problem::new(
                declaration.line,
                format!("module `{name}` has no doc comment, here or in its file"),
            )
        })
        .collect()
}

/// @brief Collects the declarations of a list of items.
///
/// @param items The items. Inline modules are searched too.
///
/// @return The declarations.
fn declarations(items: &[Item]) -> Vec<Declaration> {
    let mut found = Vec::new();
    for item in items {
        let Item::Mod(module) = item else {
            continue;
        };
        let name = module.ident.to_string();
        let name = name.trim_start_matches("r#").to_owned();
        let test = is_test(&module.attrs);
        if let Some((_, items)) = &module.content {
            found.extend(declarations(items).into_iter().map(|mut inner| {
                inner.path.insert(0, name.clone());
                inner.test |= test;
                inner
            }));
        } else {
            found.push(Declaration {
                path: vec![name],
                file: module.attrs.iter().find_map(path_attribute),
                line: module.ident.span().start().line,
                visible: is_visible(&module.vis),
                documented: Comment::new(&module.attrs).is_some(),
                test,
            });
        }
    }
    found
}

/// @brief Reads a `path` attribute.
///
/// @param attribute Any attribute.
///
/// @return Its value, or `None` if it is another attribute.
fn path_attribute(attribute: &Attribute) -> Option<String> {
    match &attribute.meta {
        Meta::NameValue(pair) if pair.path.is_ident("path") => match &pair.value {
            Expr::Lit(ExprLit {
                lit: Lit::Str(value),
                ..
            }) => Some(value.value()),
            _ => None,
        },
        _ => None,
    }
}

/// @brief Finds the file that a declaration names.
///
/// @param from Path of the file with the declaration.
///
/// @param declaration The declaration.
///
/// @param files The parsed files, by path.
///
/// @return Its path, or `None` if it is not among them.
fn find<'a>(
    from: &str,
    declaration: &Declaration,
    files: &'a BTreeMap<String, File>,
) -> Option<&'a str> {
    let (directory, name) = from
        .rsplit_once('/')
        .map_or((String::new(), from), |(directory, name)| {
            (format!("{directory}/"), name)
        });
    let stem = name.trim_end_matches(".rs");
    let module = declaration.path.join("/");
    // The second directory is right for the roots of crates and for mod.rs.
    let candidates = match &declaration.file {
        Some(file) => vec![format!("{directory}{file}")],
        None => [format!("{directory}{stem}/"), directory]
            .iter()
            .flat_map(|base| {
                [
                    format!("{base}{module}.rs"),
                    format!("{base}{module}/mod.rs"),
                ]
            })
            .collect(),
    };
    candidates
        .iter()
        .find_map(|path| files.get_key_value(path))
        .map(|(path, _)| path.as_str())
}
