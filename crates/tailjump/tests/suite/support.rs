/*
 * @file support.rs
 * @brief Tests of the list of what the emulator executes.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Tests of the list of what the emulator executes.

use tailjump::support;

#[test]
fn the_list_has_what_the_emulator_executes() {
    let support = support();
    let names: Vec<_> = support.instructions.iter().map(|one| one.name).collect();
    assert!(names.is_sorted());
    assert!(
        names.contains(&"movs") || names.contains(&"movsb"),
        "{names:?}"
    );
    let family = support.instructions.iter().find(|one| one.name == "jcc");
    assert_eq!(family.expect("it is there").members.len(), 16);
    let calls: Vec<_> = support
        .system_calls
        .iter()
        .map(|call| (call.number, call.name))
        .collect();
    assert_eq!(calls, [(1, "write"), (60, "exit"), (231, "exit_group")]);

    let text = support.to_string();
    assert!(text.contains("| `jcc` | `jo`, `jno`,"), "{text}");
    assert!(text.contains("| 60 | `exit` |"), "{text}");
    let json = serde_json::to_value(&support).expect("plain data");
    assert_eq!(json["schema"], "tailjump.support/1");
}
