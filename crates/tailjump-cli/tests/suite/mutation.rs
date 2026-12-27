/*
 * @file mutation.rs
 * @brief The acceptance test of the release: a thousand mutated files.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief The acceptance test of the release: a thousand mutated files.

use crate::random::Random;
use crate::support::{command, info, json, program, stdout, write};

/// @brief Number of mutated files.
const MUTATIONS: usize = 1000;

/// @brief Values that often change what a field means.
const VALUES: [u64; 10] = [
    0,
    1,
    3,
    56,
    0x1000,
    0x40_0000,
    0x7fff_ffff_f000,
    1 << 63,
    u64::MAX - 1,
    u64::MAX,
];

/// @brief Applies one random change to a file.
///
/// @param file The file to change. It can become shorter or longer.
///
/// @param random Source of the choices.
pub fn mutate(file: &mut Vec<u8>, random: &mut Random) {
    // Half of the changes go to the headers: 64 bytes and two entries of 56.
    let limit = if random.below(2) == 0 {
        176
    } else {
        file.len()
    };
    let at = random.below(limit.min(file.len()).max(1));
    match random.below(8) {
        0 => file.truncate(at),
        1 | 2 => {
            let value = VALUES[random.below(VALUES.len())].to_le_bytes();
            let size = 1 << random.below(4);
            // Fields are aligned to their size.
            for (slot, byte) in file.iter_mut().skip(at - at % size).zip(&value[..size]) {
                *slot = *byte;
            }
        }
        3 => {
            let value = random.next().to_le_bytes()[3];
            file.extend(std::iter::repeat_n(value, at));
        }
        _ => {
            if let Some(byte) = file.get_mut(at) {
                *byte ^= 1 << random.below(8);
            }
        }
    }
}

#[test]
fn mutated_files_are_described_or_refused() {
    let seeds = [program(None), program(Some(b"/lib/ld-musl-x86_64.so.1\0"))];
    let mut random = Random::new(0x2026_1224_0000_0002);
    let (mut described, mut refused) = (0, 0);
    for round in 0..MUTATIONS {
        let mut file = seeds[round % seeds.len()].clone();
        for _ in 0..=random.below(4) {
            mutate(&mut file, &mut random);
        }
        let path = write("mutation", &file);
        let output = info(&path, &["--format", "json"]);
        assert_eq!(output.stderr, b"", "round {round}");
        let code = output.status.code();
        let schema = match code {
            Some(0) => {
                described += 1;
                "tailjump.info/1"
            }
            Some(3) => {
                refused += 1;
                "tailjump.error/1"
            }
            _ => panic!("round {round} ended with {}", output.status),
        };
        let report = json(&stdout(output, code.unwrap_or_default()));
        assert_eq!(report["schema"], schema, "round {round}");
    }
    println!("{described} described, {refused} refused");
    // The mutator is only useful if it reaches both results.
    assert!(described > 100 && refused > 100, "{described} {refused}");
}

#[test]
fn mutated_files_run_to_a_documented_end() {
    let seeds = [program(None), program(Some(b"/lib/ld-musl-x86_64.so.1\0"))];
    let mut random = Random::new(0x2026_1227_0000_0003);
    let mut codes = [0; 8];
    let limits = ["--max-instructions", "10000", "--format", "json"];
    for round in 0..MUTATIONS {
        // Most of them without an interpreter, so that they start.
        let mut file = seeds[usize::from(round % 8 == 0)].clone();
        for _ in 0..=random.below(4) {
            mutate(&mut file, &mut random);
        }
        let output = command("run", &write("mutation-run", &file), &limits);
        let code = output
            .status
            .code()
            .and_then(|code| usize::try_from(code).ok());
        let schema = match code {
            Some(0 | 5 | 7) => "tailjump.run/1",
            // An instruction, or the interpreter.
            Some(6) => "",
            Some(3 | 4) => "tailjump.error/1",
            _ => panic!("round {round} ended with {}", output.status),
        };
        let code = code.unwrap_or_default();
        codes[code] += 1;
        let report = json(&stdout(output, i32::try_from(code).unwrap_or_default()));
        let found = report["schema"].as_str().expect("a schema");
        assert!(found.starts_with("tailjump."), "round {round}: {found}");
        assert!(
            schema.is_empty() || found == schema,
            "round {round}: {found}"
        );
    }
    println!("exit codes: {codes:?}");
    assert!(
        [0, 3, 6, 7].iter().all(|code| codes[*code] > 20),
        "{codes:?}"
    );
}
