/*
 * @file cli.rs
 * @brief Runs the xtask binary on small repositories.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Runs the xtask binary on small repositories.
//!
//! They are created outside this repository, so that git, where it is
//! installed, does not list the files of this one.

use std::path::{Path, PathBuf};
use std::process::Command;

/// @brief A directory that is removed at the end of the test.
struct Repository(PathBuf);

impl Repository {
    /// @brief Creates a directory with files.
    ///
    /// @param name Name that no other test uses.
    ///
    /// @param files Path and contents of each file.
    ///
    /// @return The directory.
    fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let root = std::env::temp_dir().join(format!("xtask-{}-{name}", std::process::id()));
        for (path, text) in files {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Self(root)
    }

    /// @brief Runs the binary as cargo would from the root of the directory.
    ///
    /// @param args The arguments.
    ///
    /// @return Exit code, standard output and standard error.
    fn run(&self, args: &[&str]) -> (Option<i32>, String, String) {
        run(&self.0, args)
    }
}

impl Drop for Repository {
    /// @brief Removes the directory.
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// @brief Runs the binary.
///
/// @param root Root of the repository to check.
///
/// @param args The arguments.
///
/// @return Exit code, standard output and standard error.
fn run(root: &Path, args: &[&str]) -> (Option<i32>, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(args)
        .env("CARGO_MANIFEST_DIR", root.join("xtask"))
        .output()
        .unwrap();
    (
        output.status.code(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

/// @brief A header for a shell script.
const HEADER: &str = "# @file a.sh\n# @brief Text.\n# @author Somebody\n# @date 2026-12-24\n\
                      # @since 0.1.0\n# @copyright Apache-2.0\n";

#[test]
fn an_unknown_subcommand_prints_the_usage() {
    for args in [&[][..], &["other"]] {
        let (code, _, errors) = run(Path::new("/"), args);
        assert_eq!(code, Some(2));
        assert!(errors.starts_with("usage: cargo xtask <subcommand>"));
    }
}

#[test]
fn the_subcommands_take_no_arguments() {
    for command in ["layers", "doc-style"] {
        let (code, _, errors) = run(Path::new("/"), &[command, "x"]);
        assert_eq!(code, Some(1));
        assert_eq!(errors, format!("xtask: {command} takes no arguments\n"));
    }
}

#[test]
fn doc_style_accepts_and_rejects() {
    let good = Repository::new("good", &[("a.sh", HEADER), ("README.md", "text")]);
    let (code, output, errors) = good.run(&["doc-style"]);
    assert_eq!((code, errors.as_str()), (Some(0), ""));
    assert_eq!(output, "doc-style: 1 files checked\n");

    let bad = Repository::new(
        "bad",
        &[
            ("dir/a.sh", "true\n"),
            (".gitignore", "/out/\n"),
            ("out/a.sh", "true\n"),
            ("target/a.sh", "true\n"),
            ("checkout/.git", "gitdir: x\n"),
            ("checkout/a.sh", "true\n"),
        ],
    );
    let (code, _, errors) = bad.run(&["doc-style"]);
    assert_eq!(code, Some(1));
    assert_eq!(
        errors,
        "dir/a.sh:1: does not start with a header comment\nxtask: doc-style: 1 violations\n"
    );
}

#[test]
fn doc_style_checks_workflows_and_not_other_configuration() {
    let workflow = HEADER.replace("a.sh", "a.yml");
    let good = Repository::new(
        "workflow",
        &[
            (".github/workflows/a.yml", &workflow),
            (".github/dependabot.yml", "version: 2\n"),
        ],
    );
    let (code, output, errors) = good.run(&["doc-style"]);
    assert_eq!((code, errors.as_str()), (Some(0), ""));
    assert_eq!(output, "doc-style: 1 files checked\n");

    let bad = Repository::new(
        "bad-workflow",
        &[
            (
                ".github/workflows/b.yaml",
                "# Says what it does.\nname: B\n",
            ),
            (".github/workflows/c.yml", &workflow),
        ],
    );
    let (code, _, errors) = bad.run(&["doc-style"]);
    assert_eq!(code, Some(1));
    let missing: String = ["author", "brief", "copyright", "date", "file", "since"]
        .map(|tag| format!(".github/workflows/b.yaml:1: the header has no `@{tag}`\n"))
        .concat();
    assert_eq!(
        errors,
        format!(
            "{missing}.github/workflows/c.yml:1: `@file` is `a.yml` and the file is `c.yml`\n\
             xtask: doc-style: 7 violations\n"
        )
    );
}

#[test]
fn doc_style_needs_files() {
    let empty = Repository::new("empty", &[("README.md", "text")]);
    let (code, _, errors) = empty.run(&["doc-style"]);
    assert_eq!(code, Some(1));
    assert_eq!(errors, "xtask: doc-style: found no code files\n");

    let (code, _, errors) = run(&empty.0.join("missing"), &["doc-style"]);
    assert_eq!(code, Some(1));
    assert!(errors.starts_with("xtask: "), "{errors}");
}

#[test]
fn layers_accepts_and_rejects() {
    let manifest = |layer: &str| {
        format!(
            "[package]\nname = \"one\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n\
             [lints]\nworkspace = true\n\n[workspace]\n\n\
             [workspace.lints.rust]\nunsafe_code = \"forbid\"\n\n\
             [workspace.metadata.layers.one]\nlayer = \"{layer}\"\ndepends-on = []\nexternal = []\n"
        )
    };
    let lock = "version = 4\n\n[[package]]\nname = \"one\"\nversion = \"0.1.0\"\n";
    for (layer, expected, message) in [
        ("host", 0, ""),
        (
            "guest",
            1,
            "one: is a guest crate and its library does not have `#![no_std]`\n\
             xtask: layers: 1 violations\n",
        ),
    ] {
        let repository = Repository::new(
            layer,
            &[
                ("Cargo.toml", &manifest(layer)),
                ("Cargo.lock", lock),
                ("src/lib.rs", ""),
            ],
        );
        let (code, _, errors) = repository.run(&["layers"]);
        assert_eq!((code, errors.as_str()), (Some(expected), message));
    }
}

#[test]
fn layers_reports_a_failure_of_cargo() {
    let empty = Repository::new("no-manifest", &[("README.md", "text")]);
    let (code, _, errors) = empty.run(&["layers"]);
    assert_eq!(code, Some(1));
    assert!(
        errors.starts_with("xtask: cargo metadata failed: "),
        "{errors}"
    );
}
