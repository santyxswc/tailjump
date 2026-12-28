/*
 * @file mutants.rs
 * @brief Judges the changes that no test noticed with the list of those known.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 0.7.0
 * @copyright Apache-2.0
 */

//! @brief Judges the changes that no test noticed with the list of those known.
//!
//! `xtask/mutants/run.sh` makes the changes with cargo-mutants. What survives
//! is a hole in the tests, or a change that makes no difference. The second ones
//! are in a list with the reason of each one, and the task fails if there is any
//! other.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::workspace;

/// @brief The list of the known ones.
const LIST: &str = "xtask/mutants/survivors.txt";

/// @brief How many times each change is in a list. Two operators of one line give
/// the same text when the column is not in it.
type Changes = BTreeMap<String, usize>;

/// @brief Takes the line and the column out of a change, because any edit of the
/// file moves them.
///
/// @param line `path:line:column: what changes`.
///
/// @return `path: what changes`, or `None` if the line is not like that.
fn name(line: &str) -> Option<String> {
    let (path, rest) = line.split_once(':')?;
    let (row, rest) = rest.split_once(':')?;
    let (column, what) = rest.split_once(": ")?;
    let numbers = [row, column].iter().all(|text| text.parse::<u32>().is_ok());
    numbers.then(|| format!("{path}: {what}"))
}

/// @brief Reads what cargo-mutants wrote.
///
/// @param text Its `missed.txt`.
///
/// @return The changes.
///
/// @retval `Err(_)` A line is not a change.
fn survivors(text: &str) -> Result<Changes, String> {
    let mut changes = Changes::new();
    for line in text.lines().filter(|line| !line.is_empty()) {
        let name = name(line).ok_or_else(|| format!("this is not a change: {line}"))?;
        *changes.entry(name).or_default() += 1;
    }
    Ok(changes)
}

/// @brief Reads the list.
///
/// A line with `#` is the reason of the changes below it, until an empty line.
///
/// @param text The list.
///
/// @return The changes.
///
/// @retval `Err(_)` A change has no reason.
fn known(text: &str) -> Result<Changes, String> {
    let mut changes = Changes::new();
    let mut reason = false;
    for line in text.lines() {
        if line.is_empty() {
            reason = false;
        } else if line.starts_with('#') {
            reason = true;
        } else if reason {
            *changes.entry(line.to_owned()).or_default() += 1;
        } else {
            return Err(format!("{LIST}: this change has no reason: {line}"));
        }
    }
    Ok(changes)
}

/// @brief Finds the changes that are more times in one list than in another.
///
/// @param one The first list.
///
/// @param other The second one.
///
/// @return A line for each change, with how many are left over.
fn left_over(one: &Changes, other: &Changes) -> Vec<String> {
    let extra = one.iter().filter_map(|(name, count)| {
        let extra = count.saturating_sub(other.get(name).copied().unwrap_or(0));
        (extra > 0).then(|| format!("{extra} x {name}"))
    });
    extra.collect()
}

/// @brief Finds the `missed.txt` below a directory.
///
/// @param directory Where to look.
///
/// @param found Where to put their text.
///
/// @return Nothing.
///
/// @retval `Err(_)` Something cannot be read.
fn collect(directory: &Path, found: &mut Vec<String>) -> Result<(), String> {
    let explain = |error| format!("{}: {error}", directory.display());
    for entry in fs::read_dir(directory).map_err(explain)? {
        let path = entry.map_err(explain)?.path();
        if path.is_dir() {
            collect(&path, found)?;
        } else if path.file_name().is_some_and(|name| name == "missed.txt") {
            found.push(fs::read_to_string(&path).map_err(explain)?);
        }
    }
    Ok(())
}

/// @brief Runs `cargo xtask mutants`.
///
/// @param args The number of outputs that there must be, and the directory that
/// has them.
///
/// @return Nothing. What is only in the list is printed.
///
/// @retval `Err(_)` An output is missing, or a change survived that is not in the
/// list.
pub fn run(args: &[String]) -> Result<(), String> {
    let [number, directory] = args else {
        return Err("usage: cargo xtask mutants OUTPUTS DIR".to_owned());
    };
    let expected: usize = number
        .parse()
        .map_err(|_| format!("{number} is not a number of outputs"))?;
    let mut texts = Vec::new();
    collect(Path::new(directory), &mut texts)?;
    if texts.len() != expected {
        return Err(format!(
            "{directory} has {} outputs of cargo-mutants, and not {expected}",
            texts.len()
        ));
    }
    let found = survivors(&texts.join("\n"))?;
    let list = workspace::root()?.join(LIST);
    let list = fs::read_to_string(&list).map_err(|error| format!("{LIST}: {error}"))?;
    let known = known(&list)?;

    println!("{} changes survived", found.values().sum::<usize>());
    for line in left_over(&known, &found) {
        println!("in the list, and it did not survive: {line}");
    }
    let new = left_over(&found, &known);
    if new.is_empty() {
        return Ok(());
    }
    Err(format!(
        "no test notices these changes, and they are not in {LIST}:\n{}",
        new.join("\n")
    ))
}

#[cfg(test)]
mod tests {
    use super::{known, left_over, survivors};

    /// @brief What cargo-mutants writes.
    const MISSED: &str = "a/b.rs:1:2: replace + with - in f\n\
                          a/b.rs:1:9: replace + with - in f\n\
                          a/b.rs:7:1: replace g -> u64 with 0\n";

    #[test]
    fn the_place_of_a_change_does_not_matter() {
        let found = survivors(MISSED).unwrap();
        assert_eq!(found["a/b.rs: replace + with - in f"], 2);
        assert_eq!(found.len(), 2);
        assert!(survivors("a/b.rs: replace").is_err());
    }

    #[test]
    fn only_what_is_not_in_the_list_is_new() {
        let found = survivors(MISSED).unwrap();
        let one = "# Why.\na/b.rs: replace + with - in f\na/b.rs: replace g -> u64 with 0\n";
        let one = known(one).unwrap();
        assert_eq!(
            left_over(&found, &one),
            ["1 x a/b.rs: replace + with - in f"]
        );
        assert_eq!(left_over(&one, &found), [""; 0]);
        assert_eq!(left_over(&found, &found), [""; 0]);
    }

    #[test]
    fn a_change_of_the_list_needs_a_reason() {
        assert!(known("a\n").is_err());
        assert!(known("# Why.\n\na\n").is_err());
        assert_eq!(known("# Why.\na\nb\n\n# Other.\nc\n").unwrap().len(), 3);
    }
}
