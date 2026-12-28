/*
 * @file tests.rs
 * @brief Tests of the dependency rule.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Tests of the dependency rule.

use std::path::Path;

use serde_json::{Value, json};

use super::{Workspace, has_no_std, setting, violations};

/// @brief Manifest of a crate that inherits the lints.
const INHERITS: &str = "[package]\nname = \"x\"\n\n[lints]\nworkspace = true\n";
/// @brief Root manifest that forbids unsafe code.
const FORBIDS: &str = "[workspace.lints.rust]\nunsafe_code = \"forbid\"\n";

/// @brief Describes a package as cargo does. The one called `task` is not
/// published.
fn package(name: &str, dependencies: &[Value]) -> Value {
    json!({
        "id": format!("path+file:///w/{name}#0.1.0"),
        "name": name,
        "publish": if name == "task" { json!([]) } else { Value::Null },
        "manifest_path": format!("/w/{name}/Cargo.toml"),
        "dependencies": dependencies,
        "targets": [
            {"kind": ["lib"], "src_path": format!("/w/{name}/src/lib.rs")},
            {"kind": ["test"], "src_path": format!("/w/{name}/tests/t.rs")},
        ],
    })
}

/// @brief A dependency on a member.
fn member(name: &str, kind: &Value) -> Value {
    json!({"name": name, "kind": kind, "path": format!("/w/{name}")})
}

/// @brief A dependency on a crate of the registry.
fn registry(name: &str, kind: &Value) -> Value {
    json!({"name": name, "kind": kind})
}

/// @brief An entry of the rule.
fn entry(layer: &str, depends_on: &[&str], external: &[&str]) -> Value {
    json!({"layer": layer, "depends-on": depends_on, "external": external})
}

/// @brief Joins packages and entries. A package that is not a member is added.
fn metadata(packages: &[Value], layers: &Value) -> Value {
    let ids: Vec<&Value> = packages.iter().map(|package| &package["id"]).collect();
    let mut all = packages.to_vec();
    all.push(json!({"id": "registry+x#syn@3.0.0", "name": "syn"}));
    json!({
        "packages": all,
        "workspace_members": ids,
        "workspace_root": "/w",
        "metadata": {"layers": layers},
    })
}

/// @brief Reads the files of a workspace where everything is right.
fn good(path: &Path) -> String {
    if path == Path::new("/w/Cargo.toml") {
        FORBIDS
    } else if path.ends_with("Cargo.toml") {
        INHERITS
    } else {
        "#![no_std]"
    }
    .to_owned()
}

/// @brief Applies the rule with the files of `good`.
fn check(packages: &[Value], layers: &Value) -> Vec<String> {
    violations(&Workspace::new(&metadata(packages, layers), |path| Ok(good(path))).unwrap())
}

#[test]
fn a_workspace_that_follows_the_rule_has_no_violations() {
    let packages = [
        package("core", &[registry("bits", &Value::Null)]),
        package(
            "elf",
            &[
                member("core", &Value::Null),
                registry("proptest", &json!("dev")),
            ],
        ),
        package(
            "cli",
            &[member("elf", &Value::Null), registry("cc", &json!("build"))],
        ),
        package("task", &[member("cli", &json!("dev"))]),
    ];
    let layers = json!({
        "core": entry("guest", &[], &["bits"]),
        "elf": entry("guest", &["core"], &[]),
        "cli": entry("host", &["elf"], &["cc"]),
        "task": entry("tool", &[], &[]),
    });
    assert_eq!(check(&packages, &layers), [""; 0]);
}

#[test]
fn members_and_entries_must_match() {
    assert_eq!(
        check(
            &[package("elf", &[])],
            &json!({"gone": entry("host", &[], &[])})
        ),
        [
            "gone: has an entry in workspace.metadata.layers and is not a member",
            "elf: has no entry in workspace.metadata.layers",
        ]
    );
    // The whole table can be missing.
    assert_eq!(
        check(&[package("elf", &[])], &Value::Null),
        ["elf: has no entry in workspace.metadata.layers"]
    );
}

#[test]
fn malformed_entries() {
    for (entry, message) in [
        (json!(1), "its entry is not a table"),
        (
            json!({"layer": "gest", "depends-on": [], "external": []}),
            "its `layer` is not \"guest\", \"host\" or \"tool\"",
        ),
        (
            json!({"layer": "host", "external": []}),
            "its `depends-on` is not an array of names",
        ),
        (
            json!({"layer": "host", "depends-on": [], "external": [1]}),
            "its `external` is not an array of names",
        ),
        (
            json!({"layer": "host", "depends_on": []}),
            "its entry has an unknown field `depends_on`",
        ),
    ] {
        assert_eq!(
            check(&[package("elf", &[])], &json!({"elf": entry})),
            [format!("elf: {message}")]
        );
    }
}

#[test]
fn dependencies_must_be_listed() {
    for kind in [Value::Null, json!("build")] {
        let packages = [
            package("cli", &[member("elf", &kind), registry("clap", &kind)]),
            package("elf", &[]),
        ];
        let layers = json!({
            // Each name is in the wrong list.
            "cli": entry("host", &["clap"], &["elf"]),
            "elf": entry("guest", &[], &[]),
        });
        assert_eq!(
            check(&packages, &layers),
            [
                "cli: depends on elf, which is not in its `depends-on`",
                "cli: depends on clap, which is not in its `external`",
            ]
        );
    }
}

#[test]
fn a_crate_with_the_name_of_a_member_is_external() {
    let packages = [
        package("cli", &[registry("elf", &Value::Null)]),
        package("elf", &[]),
    ];
    let layers = json!({
        "cli": entry("host", &["elf"], &[]),
        "elf": entry("guest", &[], &[]),
    });
    assert_eq!(
        check(&packages, &layers),
        ["cli: depends on elf, which is not in its `external`"]
    );
}

#[test]
fn a_guest_crate_only_depends_on_guest_crates() {
    let packages = [
        package(
            "elf",
            &[member("cli", &Value::Null), member("task", &json!("dev"))],
        ),
        package("cli", &[]),
        package("task", &[]),
    ];
    let layers = json!({
        "elf": entry("guest", &["cli"], &[]),
        "cli": entry("host", &[], &[]),
        "task": entry("tool", &[], &[]),
    });
    assert_eq!(
        check(&packages, &layers),
        [
            "elf: is a guest crate and has a dependency on cli, which is not",
            "elf: is a guest crate and has a dev-dependency on task, which is not",
        ]
    );
}

#[test]
fn the_unpacking_engine_knows_no_format_even_if_its_entry_says_so() {
    let sentence = |target| {
        format!("tailjump-unpack: depends on {target}, and it knows no file format and no system")
    };
    for target in ["tailjump-elf", "tailjump-linux", "tailjump-unpack-elf"] {
        for kind in [Value::Null, json!("dev"), json!("build")] {
            let packages = [
                package("tailjump-unpack", &[member(target, &kind)]),
                package(target, &[]),
            ];
            let layers = json!({
                "tailjump-unpack": entry("guest", &[target], &[]),
                target: entry("guest", &[], &[]),
            });
            assert_eq!(check(&packages, &layers), [sentence(target)]);
        }
    }
}

#[test]
fn what_is_shipped_does_not_depend_on_tools() {
    for (kind, name) in [
        (Value::Null, "dependency"),
        (json!("build"), "dependency"),
        (json!("dev"), "dev-dependency"),
    ] {
        let packages = [
            package("cli", &[member("task", &kind)]),
            package("task", &[]),
        ];
        let layers = json!({
            // That it is listed does not allow it.
            "cli": entry("host", &["task"], &[]),
            "task": entry("tool", &[], &[]),
        });
        assert_eq!(
            check(&packages, &layers),
            [format!(
                "cli: is shipped and has a {name} on task, which is a tool"
            )]
        );
    }
}

#[test]
fn contents_of_a_guest_crate() {
    let mut elf = package("elf", &[]);
    elf["targets"]
        .as_array_mut()
        .unwrap()
        .push(json!({"kind": ["custom-build"], "src_path": "/w/elf/build.rs"}));
    let layers = json!({"elf": entry("guest", &[], &[])});
    let workspace = Workspace::new(&metadata(&[elf], &layers), |path| {
        Ok(good(path).replace("#![no_std]", "#![cfg_attr(not(test), no_std)]"))
    });
    assert_eq!(
        violations(&workspace.unwrap()),
        [
            "elf: is a guest crate and has a build script",
            "elf: is a guest crate and its library does not have `#![no_std]`",
        ]
    );
}

#[test]
fn unsafe_code_is_forbidden_in_what_is_shipped() {
    let packages = ["elf", "cli", "task"].map(|name| package(name, &[]));
    let layers = json!({
        "elf": entry("guest", &[], &[]),
        "cli": entry("host", &[], &[]),
        "task": entry("tool", &[], &[]),
    });
    let metadata = metadata(&packages, &layers);
    let with = |from: &str, to: &str| {
        let workspace = Workspace::new(&metadata, |path| Ok(good(path).replace(from, to)));
        violations(&workspace.unwrap())
    };
    assert_eq!(
        with("workspace = true", "workspace = false"),
        [
            "elf: does not set `lints.workspace = true`, so unsafe code is not forbidden",
            "cli: does not set `lints.workspace = true`, so unsafe code is not forbidden",
        ]
    );
    assert_eq!(
        with("forbid", "deny"),
        [
            "elf: `unsafe_code = \"forbid\"` is missing in [workspace.lints.rust]",
            "cli: `unsafe_code = \"forbid\"` is missing in [workspace.lints.rust]",
        ]
    );
}

#[test]
fn what_is_shipped_is_published_and_nothing_else() {
    let layers = json!({
        "elf": entry("guest", &[], &[]),
        "cli": entry("host", &["elf"], &[]),
        "task": entry("tool", &[], &[]),
    });
    let mut packages = [
        package("elf", &[]),
        package("cli", &[member("elf", &Value::Null)]),
        package("task", &[]),
    ];
    // One registry is enough to be published.
    packages[1]["publish"] = json!(["crates-io"]);
    assert_eq!(check(&packages, &layers), [""; 0]);
    packages[0]["publish"] = json!([]);
    packages[2]["publish"] = Value::Null;
    assert_eq!(
        check(&packages, &layers),
        [
            "elf: is shipped and sets `publish = false`",
            "task: is a tool and does not set `publish = false`",
        ]
    );
}

#[test]
fn unexpected_metadata_is_an_error() {
    let error = |metadata: &Value| Workspace::new(metadata, |path| Ok(good(path))).unwrap_err();
    assert_eq!(
        error(&json!({})),
        "cargo metadata has no array `workspace_members` where it is expected"
    );
    let mut value = metadata(&[package("elf", &[])], &Value::Null);
    value["workspace_root"] = json!(1);
    assert_eq!(
        error(&value),
        "cargo metadata has no string `workspace_root` where it is expected"
    );
    let value = metadata(&[package("elf", &[])], &Value::Null);
    assert_eq!(
        Workspace::new(&value, |_| Err("unreadable".to_owned())).unwrap_err(),
        "unreadable"
    );
}

#[test]
fn settings_are_found_in_their_table() {
    let manifest = "lints.workspace = true\n[a] # x\nk = 1 # one\n[b]\nk=2\n#z = 3\n[[c]]\nk = 4";
    assert_eq!(setting(manifest, "", "lints.workspace"), Some("true"));
    assert_eq!(setting(manifest, "a", "k"), Some("1"));
    assert_eq!(setting(manifest, "b", "k"), Some("2"));
    assert_eq!(setting(manifest, "b", "z"), None);
    assert_eq!(setting(manifest, "c", "k"), None);
}

#[test]
fn no_std_is_an_attribute_of_the_crate() {
    assert!(has_no_std("//! x\n#![no_std]\n"));
    assert!(!has_no_std("// #![no_std]\n"));
    assert!(!has_no_std("#![no_std"));
}
