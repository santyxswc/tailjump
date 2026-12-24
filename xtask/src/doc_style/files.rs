/*
 * @file files.rs
 * @brief Lists the files of the repository.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Lists the files of the repository, with git or without it.

use std::path::Path;
use std::process::Command;

/// @brief Lists the files that belong to the repository.
///
/// Git knows which ones do. Where it cannot be used, as in the development
/// container, the directory tree is walked instead.
///
/// @param root Root of the repository.
///
/// @return Paths from the root, sorted, with `/` as the separator.
///
/// @retval `Err(_)` A directory cannot be read.
pub fn list(root: &Path) -> Result<Vec<String>, String> {
    let mut files = match with_git(root) {
        Some(files) => files,
        None => walk(root)?,
    };
    files.sort();
    files.dedup();
    Ok(files)
}

/// @brief Lists the tracked files and the new ones that are not ignored.
///
/// @param root Root of the repository.
///
/// @return The paths, or `None` if git is missing or fails.
fn with_git(root: &Path) -> Option<Vec<String>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    Some(
        output
            .stdout
            .split(|byte| *byte == 0)
            .map(|path| String::from_utf8_lossy(path).into_owned())
            // Leaves out symbolic links, submodules and files that are deleted
            // and still tracked.
            .filter(|path| {
                !path.is_empty()
                    && root
                        .join(path)
                        .symlink_metadata()
                        .map_or_else(|error| !is_missing(&error), |metadata| metadata.is_file())
            })
            .collect(),
    )
}

/// @brief Tells whether an error means that the file does not exist.
///
/// @param error The error.
///
/// @return `false` for any other reason, which has to be reported.
fn is_missing(error: &std::io::Error) -> bool {
    error.kind() == std::io::ErrorKind::NotFound
}

/// @brief Lists the files by walking the tree.
///
/// Skips build output, git metadata, other checkouts inside this one and the
/// directories that the `.gitignore` of the root names.
///
/// @param root Root of the repository.
///
/// @return The paths, in no particular order.
///
/// @retval `Err(_)` A directory cannot be read.
fn walk(root: &Path) -> Result<Vec<String>, String> {
    let ignored = std::fs::read_to_string(root.join(".gitignore"))
        .map_or_default(|text| ignored_directories(&text));
    let mut files = Vec::new();
    let mut pending = vec![String::new()];
    while let Some(directory) = pending.pop() {
        let full = root.join(&directory);
        let failed = |error: std::io::Error| format!("{}: {error}", full.display());
        for entry in std::fs::read_dir(&full).map_err(failed)? {
            let entry = entry.map_err(failed)?;
            let kind = entry.file_type().map_err(failed)?;
            let path = format!("{directory}{}", entry.file_name().to_string_lossy());
            if kind.is_file() {
                files.push(path);
            } else if kind.is_dir()
                && !is_ignored(&path, &ignored)
                && !entry.path().join(".git").exists()
            {
                pending.push(path + "/");
            }
        }
    }
    Ok(files)
}

/// @brief Reads the names of directories from a `.gitignore`.
///
/// @param text Contents of the file.
///
/// @return The patterns that end with a slash, without it. Those with
/// wildcards are left out.
fn ignored_directories(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| line.trim().strip_suffix('/'))
        .filter(|pattern| !pattern.starts_with(['#', '!']) && !pattern.contains(['*', '?', '[']))
        .map(str::to_owned)
        .collect()
}

/// @brief Tells whether the walk skips a directory.
///
/// @param path Path from the root, without a final slash.
///
/// @param ignored Patterns of the `.gitignore`.
///
/// @return Whether it is skipped with everything inside.
fn is_ignored(path: &str, ignored: &[String]) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    ["target", ".git"].contains(&name)
        || ignored.iter().any(|pattern| {
            // A slash that is not the last character ties the pattern to the root.
            if pattern.contains('/') {
                pattern.trim_start_matches('/') == path
            } else {
                pattern == name
            }
        })
}

#[cfg(test)]
mod tests {
    use super::{ignored_directories, is_ignored};

    #[test]
    fn patterns_are_anchored_as_git_does() {
        let ignored = ignored_directories("# a/\n/out/\n/fuzz/corpus/\n.idea/\n*.swp\nx*/\n!keep/");
        assert_eq!(ignored, ["/out", "/fuzz/corpus", ".idea"]);
        for path in [
            "out",
            "fuzz/corpus",
            "a/.idea",
            "target",
            "a/target",
            ".git",
        ] {
            assert!(is_ignored(path, &ignored), "{path}");
        }
        for path in ["a/out", "a/fuzz/corpus", "corpus", "src", "targets"] {
            assert!(!is_ignored(path, &ignored), "{path}");
        }
    }
}
