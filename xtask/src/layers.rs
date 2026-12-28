/*
 * @file layers.rs
 * @brief Checks the dependency rule between the crates of the workspace.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Checks the dependency rule between the crates of the workspace.
//!
//! The rule is data in the root `Cargo.toml`, under
//! `[workspace.metadata.layers.<crate>]`. The reasons are in ADR 0004 and
//! ADR 0008.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Map, Value};

use crate::workspace;

/// @brief Members that a crate never depends on, not even in its tests, and
/// whatever its entry says. The unpacking engine has to stay valid for other
/// file formats and systems, and one line in a manifest would end that without
/// anybody noticing (docs/adr/0008).
const NEVER: [(&str, [&str; 3]); 1] = [(
    "tailjump-unpack",
    ["tailjump-elf", "tailjump-linux", "tailjump-unpack-elf"],
)];

/// @brief Which side of the boundary around the sample a crate is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layer {
    /// @brief Interprets bytes of the sample.
    Guest,
    /// @brief Any other crate that is shipped.
    Host,
    /// @brief Not shipped.
    Tool,
}

/// @brief What the rule says about one crate.
#[derive(Debug)]
struct Entry {
    /// @brief Side of the boundary.
    layer: Layer,
    /// @brief Members it may depend on.
    depends_on: BTreeSet<String>,
    /// @brief Third-party crates it may depend on.
    external: BTreeSet<String>,
}

/// @brief One dependency declared in a manifest.
#[derive(Debug)]
struct Dependency {
    /// @brief Name of the package, whatever name the manifest gives it.
    name: String,
    /// @brief Whether it is a member of the workspace.
    member: bool,
    /// @brief Whether only tests, examples and benchmarks use it.
    dev: bool,
}

/// @brief What the check needs to know about one member of the workspace.
#[derive(Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "they are separate facts, and each one has its own rule"
)]
struct Member {
    /// @brief Name of the package.
    name: String,
    /// @brief Dependencies of every kind and for every target.
    dependencies: Vec<Dependency>,
    /// @brief Whether it has a build script.
    build_script: bool,
    /// @brief Whether the root of its library has `#![no_std]`.
    no_std: bool,
    /// @brief Whether its manifest has `lints.workspace = true`.
    inherits_lints: bool,
    /// @brief Whether it can be published.
    published: bool,
}

/// @brief The workspace, as cargo and the manifests describe it.
#[derive(Debug)]
struct Workspace {
    /// @brief The members.
    members: Vec<Member>,
    /// @brief The table `workspace.metadata.layers`.
    layers: Map<String, Value>,
    /// @brief Whether the lints of the workspace forbid unsafe code.
    forbids_unsafe: bool,
}

/// @brief Runs `cargo xtask layers`.
///
/// @param args Arguments after the subcommand. There are none.
///
/// @return Nothing. The violations are printed.
///
/// @retval `Err(_)` The rule is violated, or the workspace cannot be read.
pub fn run(args: &[String]) -> Result<(), String> {
    if !args.is_empty() {
        return Err("layers takes no arguments".to_owned());
    }
    let metadata = cargo_metadata(&workspace::root()?)?;
    let workspace = Workspace::new(&metadata, |path| {
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
    })?;
    let violations = violations(&workspace);
    for violation in &violations {
        eprintln!("{violation}");
    }
    if violations.is_empty() {
        println!("layers: {} crates checked", workspace.members.len());
        Ok(())
    } else {
        Err(format!("layers: {} violations", violations.len()))
    }
}

/// @brief Asks cargo for the description of the workspace.
///
/// @param root Root of the workspace.
///
/// @return The parsed output of `cargo metadata`.
///
/// @retval `Err(_)` Cargo cannot be run, fails, or prints something else.
fn cargo_metadata(root: &Path) -> Result<Value, String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--locked", "--offline"])
        .arg("--manifest-path")
        .arg(root.join("Cargo.toml"))
        .output()
        .map_err(|error| format!("cannot run cargo metadata: {error}"))?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr);
        return Err(format!("cargo metadata failed: {}", message.trim_end()));
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("cannot parse the output of cargo metadata: {error}"))
}

impl Workspace {
    /// @brief Collects the facts that the rule is about.
    ///
    /// @param metadata Output of `cargo metadata`.
    ///
    /// @param read Reads a text file. `cargo metadata` says nothing about lints
    /// and attributes, so they are looked up in the files.
    ///
    /// @return The facts.
    ///
    /// @retval `Err(_)` A field is missing, or a file cannot be read.
    fn new(
        metadata: &Value,
        read: impl Fn(&Path) -> Result<String, String>,
    ) -> Result<Self, String> {
        let ids = array(metadata, "workspace_members")?;
        let mut packages = Vec::new();
        for package in array(metadata, "packages")? {
            if ids.contains(&package["id"]) {
                let manifest = PathBuf::from(string(package, "manifest_path")?);
                packages.push((string(package, "name")?, manifest, package));
            }
        }
        let directories: BTreeSet<&Path> = packages
            .iter()
            .filter_map(|(_, manifest, _)| manifest.parent())
            .collect();

        let mut members = Vec::new();
        for (name, manifest, package) in &packages {
            let mut dependencies = Vec::new();
            for dependency in array(package, "dependencies")? {
                dependencies.push(Dependency {
                    name: string(dependency, "name")?.to_owned(),
                    member: dependency["path"]
                        .as_str()
                        .is_some_and(|path| directories.contains(Path::new(path))),
                    dev: dependency["kind"] == "dev",
                });
            }
            let mut build_script = false;
            let mut no_std = false;
            for target in array(package, "targets")? {
                let kinds = array(target, "kind")?;
                build_script |= kinds.iter().any(|kind| kind == "custom-build");
                if kinds.iter().any(|kind| kind == "lib" || kind == "rlib") {
                    no_std = has_no_std(&read(Path::new(string(target, "src_path")?))?);
                }
            }
            let manifest = read(manifest)?;
            members.push(Member {
                name: (*name).to_owned(),
                dependencies,
                build_script,
                no_std,
                inherits_lints: setting(&manifest, "lints", "workspace") == Some("true")
                    || setting(&manifest, "", "lints.workspace") == Some("true"),
                // Cargo gives the registries that are allowed, or null for any.
                published: package["publish"]
                    .as_array()
                    .is_none_or(|registries| !registries.is_empty()),
            });
        }

        let root = read(&Path::new(string(metadata, "workspace_root")?).join("Cargo.toml"))?;
        Ok(Self {
            members,
            layers: metadata["metadata"]["layers"]
                .as_object()
                .cloned()
                .unwrap_or_default(),
            forbids_unsafe: setting(&root, "workspace.lints.rust", "unsafe_code")
                == Some("\"forbid\""),
        })
    }
}

/// @brief Reads a field that must be an array.
///
/// @param value Object that has the field.
///
/// @param key Name of the field.
///
/// @return The elements.
///
/// @retval `Err(_)` It is missing or something else.
fn array<'a>(value: &'a Value, key: &str) -> Result<&'a [Value], String> {
    value[key]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| format!("cargo metadata has no array `{key}` where it is expected"))
}

/// @brief Reads a field that must be a string.
///
/// @param value Object that has the field.
///
/// @param key Name of the field.
///
/// @return The string.
///
/// @retval `Err(_)` It is missing or something else.
fn string<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value[key]
        .as_str()
        .ok_or_else(|| format!("cargo metadata has no string `{key}` where it is expected"))
}

/// @brief Looks up a setting in a manifest, without a TOML parser.
///
/// It knows one spelling, a line `key = value` below a line `[table]`. A
/// setting written in another way is not found, and the check then fails.
///
/// @param manifest Contents of the manifest.
///
/// @param table Name of the table, empty for the start of the file.
///
/// @param key Name of the setting.
///
/// @return The value as it is written, or `None` if it is not found.
fn setting<'a>(manifest: &'a str, table: &str, key: &str) -> Option<&'a str> {
    let mut current = "";
    for line in manifest.lines() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if let Some(header) = line.strip_prefix('[') {
            current = header.strip_suffix(']').unwrap_or(header).trim();
        } else if current == table
            && let Some((name, value)) = line.split_once('=')
            && name.trim() == key
        {
            return Some(value.trim());
        }
    }
    None
}

/// @brief Tells whether a crate root has `#![no_std]`.
///
/// @param source Contents of the crate root.
///
/// @return `false` also if the attribute is conditional or the file does not
/// parse.
fn has_no_std(source: &str) -> bool {
    syn::parse_file(source).is_ok_and(|file| {
        file.attrs.iter().any(
            |attribute| matches!(&attribute.meta, syn::Meta::Path(path) if path.is_ident("no_std")),
        )
    })
}

/// @brief Parses the entry of one crate.
///
/// @param value The table of the entry.
///
/// @return The entry.
///
/// @retval `Err(_)` A field is missing, unknown or malformed.
fn parse_entry(value: &Value) -> Result<Entry, String> {
    let table = value.as_object().ok_or("its entry is not a table")?;
    if let Some(key) = table
        .keys()
        .find(|key| !["layer", "depends-on", "external"].contains(&key.as_str()))
    {
        return Err(format!("its entry has an unknown field `{key}`"));
    }
    let layer = match value["layer"].as_str() {
        Some("guest") => Layer::Guest,
        Some("host") => Layer::Host,
        Some("tool") => Layer::Tool,
        _ => return Err("its `layer` is not \"guest\", \"host\" or \"tool\"".to_owned()),
    };
    let names = |key: &str| -> Result<BTreeSet<String>, String> {
        value[key]
            .as_array()
            .and_then(|names| {
                names
                    .iter()
                    .map(|name| name.as_str().map(str::to_owned))
                    .collect()
            })
            .ok_or_else(|| format!("its `{key}` is not an array of names"))
    };
    Ok(Entry {
        layer,
        depends_on: names("depends-on")?,
        external: names("external")?,
    })
}

/// @brief Applies the rule.
///
/// @param workspace The facts.
///
/// @return One sentence for each violation.
fn violations(workspace: &Workspace) -> Vec<String> {
    let mut found = Vec::new();
    for name in workspace.layers.keys() {
        if !workspace.members.iter().any(|member| member.name == *name) {
            found.push(format!(
                "{name}: has an entry in workspace.metadata.layers and is not a member"
            ));
        }
    }

    let mut entries = BTreeMap::new();
    for Member { name, .. } in &workspace.members {
        match workspace.layers.get(name).map(parse_entry) {
            None => found.push(format!("{name}: has no entry in workspace.metadata.layers")),
            Some(Err(message)) => found.push(format!("{name}: {message}")),
            Some(Ok(entry)) => {
                entries.insert(name.as_str(), entry);
            }
        }
    }

    for member in &workspace.members {
        if let Some(entry) = entries.get(member.name.as_str()) {
            check_dependencies(member, entry, &entries, &mut found);
            check_contents(member, entry.layer, workspace.forbids_unsafe, &mut found);
        }
    }
    found
}

/// @brief Applies the part of the rule about the edges of the graph.
///
/// @param member The crate whose dependencies are checked.
///
/// @param entry Its entry.
///
/// @param entries The entries of all members.
///
/// @param found Receives the violations.
fn check_dependencies(
    member: &Member,
    entry: &Entry,
    entries: &BTreeMap<&str, Entry>,
    found: &mut Vec<String>,
) {
    let name = &member.name;
    for dependency in &member.dependencies {
        let target = &dependency.name;
        let (allowed, list) = if dependency.member {
            (&entry.depends_on, "depends-on")
        } else {
            (&entry.external, "external")
        };
        if !dependency.dev && !allowed.contains(target) {
            found.push(format!(
                "{name}: depends on {target}, which is not in its `{list}`"
            ));
        }
        let forbidden = NEVER
            .iter()
            .any(|(from, to)| from == name && to.contains(&target.as_str()));
        if forbidden {
            found.push(format!(
                "{name}: depends on {target}, and it knows no file format and no system"
            ));
        }
        let Some(other) = entries.get(target.as_str()).filter(|_| dependency.member) else {
            continue;
        };
        let kind = if dependency.dev {
            "dev-dependency"
        } else {
            "dependency"
        };
        if entry.layer == Layer::Guest && other.layer != Layer::Guest {
            found.push(format!(
                "{name}: is a guest crate and has a {kind} on {target}, which is not"
            ));
        } else if entry.layer == Layer::Host && other.layer == Layer::Tool {
            // The tools can have dependencies that must not be near what is
            // shipped, such as Unicorn. A dev-dependency is published too.
            found.push(format!(
                "{name}: is shipped and has a {kind} on {target}, which is a tool"
            ));
        }
    }
}

/// @brief Applies the part of the rule about what a crate contains.
///
/// @param member The crate.
///
/// @param layer Its side of the boundary.
///
/// @param forbids_unsafe Whether the lints of the workspace forbid unsafe code.
///
/// @param found Receives the violations.
fn check_contents(member: &Member, layer: Layer, forbids_unsafe: bool, found: &mut Vec<String>) {
    let name = &member.name;
    // `builder/publish.sh` publishes what a manifest allows. A crate that ships
    // and is left out would only be missed by the one that depends on it, in
    // the middle of a publication.
    if layer == Layer::Tool {
        if member.published {
            found.push(format!(
                "{name}: is a tool and does not set `publish = false`"
            ));
        }
        return;
    }
    if !member.published {
        found.push(format!("{name}: is shipped and sets `publish = false`"));
    }
    if !member.inherits_lints {
        found.push(format!(
            "{name}: does not set `lints.workspace = true`, so unsafe code is not forbidden"
        ));
    } else if !forbids_unsafe {
        found.push(format!(
            "{name}: `unsafe_code = \"forbid\"` is missing in [workspace.lints.rust]"
        ));
    }
    if layer == Layer::Guest {
        if member.build_script {
            found.push(format!("{name}: is a guest crate and has a build script"));
        }
        if !member.no_std {
            found.push(format!(
                "{name}: is a guest crate and its library does not have `#![no_std]`"
            ));
        }
    }
}

#[cfg(test)]
mod tests;
