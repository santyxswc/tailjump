/*
 * @file samples.rs
 * @brief The programs of samples/src/unpacking, whose secret is known.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief The programs of samples/src/unpacking, whose secret is known.
//!
//! They are built by `samples/build.sh`, which also runs them on the processor
//! of the machine and writes down what each one hides. Then:
//! `cargo test -p tailjump-unpack-elf -- --ignored`.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use tailjump_core::machine::Budget;
use tailjump_elf::{SegmentKind, parse};
use tailjump_linux::syscalls::End;
use tailjump_unpack::{AnalysisLimits, Ending, PackerType, Verdict};
use tailjump_unpack_elf::{RebuildError, ReuseHeader, SynthesizeHeader};

use crate::support::{Analysis, analyse, machine};

/// @brief What every program writes.
const OUTPUT: &[u8] = b"hello from tailjump\n";

/// @brief What is expected of a program.
struct Expected {
    /// @brief Its name.
    name: &'static str,
    /// @brief The kind of packer.
    packer_type: PackerType,
    /// @brief The layer from which execution arrived at each candidate, and
    /// that of the candidate.
    arrivals: &'static [(u8, u8)],
    /// @brief The number of the right one.
    candidate: u16,
    /// @brief Its evidence.
    evidence: &'static [&'static str],
}

/// @brief The evidence of a program that starts and has no ELF header.
const PLAIN: &[&str] = &["start_stack", "start_code", "last_transition"];

/// @brief The programs.
const PROGRAMS: [Expected; 8] = [
    Expected {
        name: "one-layer",
        packer_type: PackerType::I,
        arrivals: &[(0, 1)],
        candidate: 1,
        evidence: PLAIN,
    },
    Expected {
        name: "two-layers",
        packer_type: PackerType::II,
        arrivals: &[(0, 1), (1, 2)],
        candidate: 2,
        evidence: PLAIN,
    },
    Expected {
        name: "three-layers",
        packer_type: PackerType::II,
        arrivals: &[(0, 1), (1, 2), (2, 3)],
        candidate: 3,
        evidence: PLAIN,
    },
    Expected {
        name: "decoy",
        packer_type: PackerType::III,
        arrivals: &[(0, 1), (0, 1)],
        candidate: 2,
        evidence: PLAIN,
    },
    Expected {
        name: "generates-code",
        packer_type: PackerType::I,
        arrivals: &[(0, 1), (1, 2)],
        candidate: 1,
        evidence: PLAIN,
    },
    Expected {
        name: "trampoline",
        packer_type: PackerType::I,
        arrivals: &[(0, 1), (1, 1)],
        candidate: 2,
        evidence: PLAIN,
    },
    Expected {
        name: "moved",
        packer_type: PackerType::I,
        arrivals: &[(0, 1)],
        candidate: 1,
        evidence: PLAIN,
    },
    Expected {
        name: "upx-shape",
        packer_type: PackerType::III,
        arrivals: &[(0, 1), (1, 2), (2, 1)],
        candidate: 3,
        evidence: &[
            "start_stack",
            "auxiliary_entry",
            "header_entry",
            "start_code",
            "last_transition",
        ],
    },
];

/// @brief The directory of the programs.
///
/// @return Its path.
fn directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/out/unpacking")
}

/// @brief Reads one of the files.
///
/// @param name Its name.
///
/// @return The content.
fn read(name: &str) -> Vec<u8> {
    let path = directory().join(name);
    fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// @brief Reads what the build script wrote down about a program.
///
/// @param name Its name.
///
/// @return The addresses by their name.
fn facts(name: &str) -> BTreeMap<String, u64> {
    let text = String::from_utf8(read(&format!("{name}.facts"))).expect("text");
    let lines = text.lines().map(|line| {
        let (key, value) = line.split_once(" 0x").expect("a name and a number");
        (
            key.to_owned(),
            u64::from_str_radix(value, 16).expect("a number"),
        )
    });
    lines.collect()
}

/// @brief Analyses a program to its end.
///
/// @param name Its name.
///
/// @param cache Decoded instructions that are kept.
///
/// @param slice Instructions between two pauses.
///
/// @return What was found.
fn unpack(name: &str, cache: usize, slice: u64) -> Analysis {
    let mut machine = machine(&read(name));
    machine.set_cache(cache);
    let budget = Budget {
        instructions: 1 << 20,
        slice: slice.try_into().expect("not zero"),
    };
    analyse(machine, AnalysisLimits::default(), budget)
}

/// @brief Runs a file on the processor of this machine.
///
/// @param name A name that no other test uses.
///
/// @param file The file.
///
/// @return What it writes, if it ends with code 0.
fn run_natively(name: &str, file: &[u8]) -> Option<Vec<u8>> {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::write(&path, file).expect("a directory for this");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("it is ours");
    let output = Command::new(&path).output().expect("it is executable");
    fs::remove_file(&path).expect("it is ours");
    output.status.success().then_some(output.stdout)
}

#[test]
#[ignore = "needs samples/build.sh"]
fn the_program_is_found_and_it_is_what_was_hidden() {
    for expected in &PROGRAMS {
        let name = expected.name;
        let facts = facts(name);
        let analysis = unpack(name, 4096, u64::MAX);
        let report = &analysis.report;
        assert_eq!(report.ending, Some(Ending::System(End::Exit { code: 0 })));
        assert_eq!(analysis.output, OUTPUT, "{name}");

        let candidate = expected.candidate;
        assert_eq!(report.verdict, Verdict::Confirmed { candidate }, "{name}");
        let best = &report.candidates[usize::from(candidate) - 1];
        assert_eq!(best.address, facts["oep"], "{name}");
        let evidence = best.evidence.iter().map(|found| found.signal.name);
        assert_eq!(evidence.collect::<Vec<_>>(), expected.evidence, "{name}");
        let arrivals = report
            .candidates
            .iter()
            .map(|found| (found.from.number(), found.layer.number()));
        assert_eq!(arrivals.collect::<Vec<_>>(), expected.arrivals, "{name}");
        assert_eq!(report.packer_type, Some(expected.packer_type), "{name}");

        let entry = analysis.entry.expect("a snapshot");
        assert!(entry.system().0.output().is_empty(), "{name}");
        let session = entry.dump().expect("small");
        let program = read(&format!("{name}.program"));
        let dumped = session.dump().read(facts["program"], program.len());
        assert_eq!(dumped, Some(program), "{name}");
    }
}

#[test]
#[ignore = "needs samples/build.sh"]
fn how_it_runs_changes_nothing() {
    for Expected { name, .. } in &PROGRAMS {
        let expected = unpack(name, 4096, u64::MAX);
        let dump = |analysis: &Analysis| {
            let entry = analysis.entry.as_ref().expect("a snapshot");
            entry.dump().expect("small").dump().clone()
        };
        for (cache, slice) in [(0, 1), (1, 100), (64, 7), (0, u64::MAX)] {
            let analysis = unpack(name, cache, slice);
            assert_eq!(analysis.report, expected.report, "{name}");
            assert_eq!(dump(&analysis), dump(&expected), "{name}");
        }
    }
}

#[test]
#[ignore = "needs samples/build.sh"]
fn the_rebuilt_file_runs() {
    for Expected { name, .. } in &PROGRAMS {
        let entry = unpack(name, 4096, u64::MAX).entry.expect("a snapshot");
        let session = entry.dump().expect("small");
        let file = session.rebuild(&SynthesizeHeader { limit: 1 << 20 });
        let file = file.unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(
            parse(&file).expect("valid").header().e_entry,
            facts(name)["oep"]
        );
        if *name == "upx-shape" {
            // It looks for its own address in AT_ENTRY, and it is there.
            let output = run_natively("synthesized-upx-shape", &file);
            assert_eq!(output.as_deref(), Some(OUTPUT));
            continue;
        }
        let output = run_natively(&format!("synthesized-{name}"), &file);
        assert_eq!(output.as_deref(), Some(OUTPUT), "{name}");
        let reused = session.rebuild(&ReuseHeader { limit: 1 << 20 });
        assert_eq!(reused, Err(RebuildError::NoHeader), "{name}");
    }
}

#[test]
#[ignore = "needs samples/build.sh"]
fn the_original_file_comes_back() {
    let entry = unpack("upx-shape", 4096, u64::MAX).entry;
    let session = entry.expect("a snapshot").dump().expect("small");
    assert!(session.dump().trampoline.is_some());
    let file = session
        .rebuild(&ReuseHeader { limit: 1 << 20 })
        .expect("it has a header");
    // What was hidden is the file up to the end of its only loaded segment.
    let original = read("upx-shape.program");
    assert_eq!(file, original);
    let elf = parse(&file).expect("valid");
    let load = elf
        .segments()
        .iter()
        .find(|load| load.kind() == SegmentKind::Load);
    assert_eq!(load.expect("one").p_filesz, original.len() as u64);
    let output = run_natively("reused-upx-shape", &file);
    assert_eq!(output.as_deref(), Some(OUTPUT));
}
