/*
 * @file links.rs
 * @brief Checks that the links between the documents lead somewhere.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 1.0.0
 * @copyright Apache-2.0
 */

//! @brief Checks that the links between the documents lead somewhere.
//!
//! It looks at every Markdown file, without network: a link to a file of the
//! repository, to a heading, or to the page of a file in GitHub. Links to other
//! sites are not looked at. It knows the forms of links that the documents use,
//! `[text](target)` and `[name]: target`, and not all of Markdown.

use std::collections::{BTreeMap, BTreeSet};

use crate::doc_style::files;
use crate::workspace;

/// @brief Where GitHub shows the files of the main branch.
const PAGES: [&str; 2] = [
    "https://github.com/santyxswc/tailjump/blob/main/",
    "https://github.com/santyxswc/tailjump/tree/main/",
];

/// @brief A link that a document has.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Link {
    /// @brief Line, counted from 1.
    line: usize,
    /// @brief Where it leads, as it is written.
    target: String,
}

/// @brief Runs `cargo xtask links`.
///
/// @param args Arguments after the subcommand. There are none.
///
/// @return Nothing. The broken links are printed.
///
/// @retval `Err(_)` A link leads nowhere, or a file cannot be read.
pub fn run(args: &[String]) -> Result<(), String> {
    if !args.is_empty() {
        return Err("links takes no arguments".to_owned());
    }
    let root = workspace::root()?;
    let paths = files::list(&root)?;
    let mut documents = BTreeMap::new();
    for path in paths.iter().filter(|path| is_document(path)) {
        let text = std::fs::read_to_string(root.join(path));
        let text = text.map_err(|error| format!("{path}: {error}"))?;
        documents.insert(path.clone(), text);
    }
    let (checked, broken) = check(&paths, &documents);
    for line in &broken {
        eprintln!("{line}");
    }
    if !broken.is_empty() {
        Err(format!("links: {} lead nowhere", broken.len()))
    } else if checked == 0 {
        // A listing that went wrong must not look like good documents.
        Err("links: found no links".to_owned())
    } else {
        println!("links: {checked} in {} documents", documents.len());
        Ok(())
    }
}

/// @brief Tells whether a file is a document.
///
/// @param path Its path.
///
/// @return `true` if it is Markdown.
fn is_document(path: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("md"))
}

/// @brief Checks the links of all the documents.
///
/// @param paths Every file of the repository, from its root.
///
/// @param documents The text of each document, by its path.
///
/// @return How many links to the repository there are, and a line for each one
/// that leads nowhere.
fn check(paths: &[String], documents: &BTreeMap<String, String>) -> (usize, Vec<String>) {
    let mut places: BTreeSet<&str> = paths.iter().map(String::as_str).collect();
    // The directories are places too.
    for path in paths {
        let mut rest = path.as_str();
        while let Some((directory, _)) = rest.rsplit_once('/') {
            places.insert(directory);
            rest = directory;
        }
    }
    let anchors: BTreeMap<&str, BTreeSet<String>> = documents
        .iter()
        .map(|(path, text)| (path.as_str(), anchors(text)))
        .collect();

    let mut checked = 0;
    let mut broken = Vec::new();
    for (path, text) in documents {
        for Link { line, target } in links(text) {
            let page = PAGES.iter().find_map(|page| target.strip_prefix(page));
            if page.is_none() && is_elsewhere(&target) {
                continue;
            }
            checked += 1;
            let (file, anchor) = page.unwrap_or(&target).split_once('#').map_or_else(
                || (page.unwrap_or(&target), None),
                |(file, anchor)| (file, Some(anchor)),
            );
            let place = if file.is_empty() {
                Some(path.clone())
            } else {
                resolve(if page.is_some() { "" } else { path }, file)
            };
            let problem = match place {
                None => Some("is outside of the repository"),
                Some(place) if !place.is_empty() && !places.contains(place.as_str()) => {
                    Some("does not exist")
                }
                Some(place) => match (anchor, anchors.get(place.as_str())) {
                    (Some(anchor), Some(known)) if !known.contains(anchor) => {
                        Some("has no such heading")
                    }
                    _ => None,
                },
            };
            if let Some(problem) = problem {
                broken.push(format!("{path}:{line}: {target} {problem}"));
            }
        }
    }
    (checked, broken)
}

/// @brief Tells whether a link leaves the repository.
///
/// @param target Where it leads.
///
/// @return `true` if it starts with a scheme, such as `https:`.
fn is_elsewhere(target: &str) -> bool {
    target.split_once(':').is_some_and(|(scheme, _)| {
        !scheme.is_empty() && scheme.chars().all(|it| it.is_ascii_alphanumeric())
    })
}

/// @brief Finds the file that a relative link leads to.
///
/// @param from The document that has the link, from the root.
///
/// @param target The path of the link.
///
/// @return The path from the root, empty for the root itself, or `None` if it is
/// outside of the repository or does not start from the document.
fn resolve(from: &str, target: &str) -> Option<String> {
    if target.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            name => parts.push(name),
        }
    }
    Some(parts.join("/"))
}

/// @brief Gives the lines of a document that are text, and not blocks of code.
///
/// @param text The document.
///
/// @return The number of each line, from 1, and its text.
fn prose(text: &str) -> Vec<(usize, &str)> {
    let mut fence: Option<&str> = None;
    let mut lines = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let start = line.trim_start();
        let mark = ["```", "~~~"]
            .into_iter()
            .find(|mark| start.starts_with(mark));
        match (fence, mark) {
            (None, Some(mark)) => fence = Some(mark),
            (Some(open), Some(mark)) if open == mark => fence = None,
            (None, None) => lines.push((index + 1, line)),
            _ => {}
        }
    }
    lines
}

/// @brief Takes the pieces of code out of a line.
///
/// @param line The line.
///
/// @param keep Whether their text stays, without the marks around it.
///
/// @return The rest.
fn without_code(line: &str, keep: bool) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(start) = rest.find('`') {
        let (before, code) = rest.split_at(start);
        let ticks = code.len() - code.trim_start_matches('`').len();
        let (mark, code) = code.split_at(ticks);
        out.push_str(before);
        let Some(end) = code.find(mark) else {
            // It opens nothing.
            out.push_str(mark);
            rest = code;
            continue;
        };
        if keep {
            out.push_str(&code[..end]);
        }
        rest = &code[end + ticks..];
    }
    out + rest
}

/// @brief Finds the links of a document.
///
/// @param text The document.
///
/// @return The links, in order.
fn links(text: &str) -> Vec<Link> {
    let mut found = Vec::new();
    for (line, text) in prose(text) {
        let text = without_code(text, false);
        let mut add = |target: &str| {
            // A title can follow, and a target can be between angle brackets.
            let target = target.split_whitespace().next().unwrap_or_default();
            let target = target.trim_start_matches('<').trim_end_matches('>');
            found.push(Link {
                line,
                target: target.to_owned(),
            });
        };
        for piece in text.split("](").skip(1) {
            if let Some((target, _)) = piece.split_once(')') {
                add(target);
            }
        }
        if text.starts_with('[')
            && let Some((name, target)) = text.split_once("]: ")
            && !name.contains(']')
        {
            add(target);
        }
    }
    found
}

/// @brief Finds the names that GitHub gives to the headings of a document.
///
/// @param text The document.
///
/// @return The names, as they are after the `#` of a link.
fn anchors(text: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for (_, line) in prose(text) {
        let title = line.trim_start_matches('#');
        let level = line.len() - title.len();
        if !(1..=6).contains(&level) || !title.starts_with(' ') {
            continue;
        }
        let name = slug(title.trim());
        // The second one with a name has a number.
        let mut unique = name.clone();
        let mut count = 0;
        while !found.insert(unique.clone()) {
            count += 1;
            unique = format!("{name}-{count}");
        }
    }
    found
}

/// @brief Makes the name of a heading, as GitHub does.
///
/// @param title The text of the heading.
///
/// @return The letters, digits, hyphens and underscores in lower case, with a
/// hyphen for each space.
fn slug(title: &str) -> String {
    let mut text = without_code(title, true);
    // Of a link, only its text counts.
    while let Some(middle) = text.find("](") {
        let Some(end) = text[middle..].find(')') else {
            break;
        };
        text.replace_range(middle..=middle + end, "");
    }
    text.to_lowercase()
        .chars()
        .filter_map(|it| match it {
            ' ' => Some('-'),
            '-' | '_' => Some(it),
            _ => it.is_alphanumeric().then_some(it),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// @brief Checks two documents, `README.md` and `docs/a.md`, next to a
    /// file `src/main.rs`.
    fn broken(readme: &str, other: &str) -> Vec<String> {
        let documents = BTreeMap::from([
            ("README.md".to_owned(), readme.to_owned()),
            ("docs/a.md".to_owned(), other.to_owned()),
        ]);
        let mut paths: Vec<String> = documents.keys().cloned().collect();
        paths.push("src/main.rs".to_owned());
        check(&paths, &documents).1
    }

    #[test]
    fn good_links_are_accepted() {
        let readme = "# One\n[a](docs/a.md#two-words) [b](docs) [c](#one) [`d`](src/main.rs)\n\
            [e](https://example.org/x) [f](docs/a.md \"title\")\n[g]: docs/a.md\n\
            [h](https://github.com/santyxswc/tailjump/blob/main/docs/a.md#two-words)";
        assert_eq!(
            broken(readme, "## Two `words`\n[a](../README.md#one) [b](../)"),
            [""; 0]
        );
    }

    #[test]
    fn broken_links_are_found_with_their_line() {
        let readme = "x\n[a](docs/b.md)\n[b](docs/a.md#no)\n[c](../x)\n[d](/docs/a.md)\n[e]: none\n\
            [f](https://github.com/santyxswc/tailjump/tree/main/none)";
        let found = broken(readme, "");
        let lines: Vec<_> = found
            .iter()
            .filter_map(|line| line.split(' ').next())
            .collect();
        assert_eq!(
            lines,
            [
                "README.md:2:",
                "README.md:3:",
                "README.md:4:",
                "README.md:5:",
                "README.md:6:",
                "README.md:7:"
            ]
        );
    }

    #[test]
    fn code_has_no_links_and_no_headings() {
        let text = "```sh\n# title\n[a](none)\n```\n`[a](none)` ``a ` [b](none)`` and ` alone";
        assert_eq!(links(text), []);
        assert!(anchors(text).is_empty());
    }

    #[test]
    fn headings_have_the_names_of_github() {
        let text =
            "# What \"real\" means, on `x86-64`\n## Same\n## Same\n### [A](b.md) and é_b\n####no";
        let expected = ["a-and-é_b", "same", "same-1", "what-real-means-on-x86-64"];
        assert_eq!(anchors(text), expected.map(str::to_owned).into());
    }
}
