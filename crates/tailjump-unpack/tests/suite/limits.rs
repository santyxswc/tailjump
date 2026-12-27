/*
 * @file limits.rs
 * @brief What a program cannot make the analysis spend.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief What a program cannot make the analysis spend.

use tailjump_unpack::{AnalysisLimit, AnalysisLimits, Config, Doubt, Ending, Verdict};

use crate::kernel;
use crate::machine::{Analysis, analyse, machine};
use crate::programs::{self, TARGET, code};

/// @brief Analyses a program with some limits.
///
/// @param code The program.
///
/// @param limits The limits.
///
/// @return What was found.
fn run(code: &[u8], limits: AnalysisLimits) -> Analysis {
    let config = Config {
        limits,
        ..Config::default()
    };
    analyse(machine(code, 1000), config, 1 << 24, 1 << 16)
}

#[test]
fn layers_end() {
    // It runs in memory that can be written, so the first layer copies it.
    let program = code()
        .put(&programs::endless_layers(), TARGET)
        .jump(TARGET)
        .0;
    for (limit, last) in [(5, 5), (200, 62)] {
        let limits = AnalysisLimits {
            layers: limit,
            ..AnalysisLimits::default()
        };
        let (report, _) = run(&program, limits);
        assert_eq!(report.ending, Some(Ending::Limit(AnalysisLimit::Layers)));
        assert_eq!(report.layers.len(), last + 1);
        assert_eq!(
            report.layers[last].layer.number(),
            u8::try_from(last).expect("small")
        );
    }
}

#[test]
fn candidates_and_snapshots_end() {
    let program = programs::functions(200);
    let limits = AnalysisLimits {
        candidates: 8,
        snapshots: 3,
        captures: 50,
        ..AnalysisLimits::default()
    };
    let (report, entry) = run(&program, limits);
    assert_eq!(report.ending, Some(Ending::System(0)));
    assert_eq!(
        (report.candidates.len(), report.dropped_candidates),
        (8, 192)
    );
    assert_eq!(report.refused_snapshots, 150);
    let kept = report.candidates.iter().filter(|found| found.snapshot);
    assert!(kept.count() <= 3);
    // The last one is the best of many that are equal.
    assert!(matches!(report.verdict, Verdict::Inconclusive { .. }));
    assert!(entry.is_none());
    let frames = report.layers[1].frames;
    assert_eq!(frames, 200);
}

/// @brief A quarter of a small budget has no room for one page, and the engine tried
/// again for ever. The fuzz target `unpack` found it.
#[test]
fn any_budget_for_the_shadow_ends() {
    for shadow_bytes in (0..48 * 1024).step_by(1024) {
        for program in programs::all() {
            let limits = AnalysisLimits {
                shadow_bytes,
                ..AnalysisLimits::default()
            };
            let (report, _) = run(&program, limits);
            assert!(report.ending.is_some(), "{shadow_bytes}");
        }
    }
}

#[test]
fn candidates_can_be_counted() {
    let (report, _) = run(&programs::functions(70_000), AnalysisLimits::default());
    let limit = AnalysisLimit::Candidates;
    assert_eq!(report.ending, Some(Ending::Limit(limit)));
    assert_eq!(report.candidates.last().map(|last| last.id), Some(u16::MAX));
}

#[test]
fn a_tie_and_a_lost_snapshot_are_doubts() {
    // Two sealed functions, and no last transition because both return.
    let program = code()
        .put(&[0xc3], TARGET)
        .put(&[0xc3], TARGET + 16)
        .call(kernel::SEAL, TARGET, 4096)
        .enter(TARGET)
        .enter(TARGET + 16)
        .exit(0)
        .0;
    let config = |snapshots| {
        let mut config = Config {
            limits: AnalysisLimits {
                snapshots,
                ..AnalysisLimits::default()
            },
            // By itself it does not count.
            weights: tailjump_unpack::evidence::Weights::from([("sealed", 1)]),
            ..Config::default()
        };
        // The second one gets an opinion of another group.
        config.strategies.push(Box::new(Opinion));
        config
    };
    let doubt = |snapshots, program: &[u8]| {
        let analysis = analyse(machine(program, 1000), config(snapshots), 1 << 20, 1 << 20);
        match analysis.0.verdict {
            Verdict::Inconclusive { doubt, .. } => Some(doubt),
            _ => None,
        }
    };
    assert_eq!(doubt(4, &program), Some(Doubt::Tie));
    assert_eq!(doubt(4, &programs::unmapped()), None);
    assert_eq!(doubt(0, &programs::unmapped()), Some(Doubt::NoSnapshot));
}

/// @brief Has the same opinion of every candidate.
struct Opinion;

impl tailjump_unpack::evidence::OepStrategy for Opinion {
    /// @brief Adds a signal.
    ///
    /// @param _scene Not used.
    ///
    /// @param\[out\] found Receives it.
    fn on_arrival(
        &self,
        _scene: &tailjump_unpack::evidence::Scene<'_>,
        found: &mut Vec<tailjump_unpack::evidence::Signal>,
    ) {
        found.push(tailjump_unpack::evidence::Signal {
            name: "opinion",
            group: tailjump_unpack::evidence::Group::Code,
            weight: 1,
            meaning: "it is always there",
        });
    }
}

/// @brief Maps a page, writes in it and unmaps it, many times.
///
/// @param unmap Whether it unmaps it. Otherwise it goes on to the next page.
///
/// @return The program.
fn pages(unmap: bool) -> Vec<u8> {
    let step: u32 = if unmap { 0 } else { 4096 };
    let once = |code: programs::Code, page: u32| {
        let target = 0x100_0000 + page * step;
        let code = code
            .call(kernel::MAP, target, 4096)
            .raw(&[0xc6, 0x07, 0x90]); // mov byte [rdi], 0x90
        if unmap {
            code.call(kernel::UNMAP, target, 4096)
        } else {
            code
        }
    };
    (0..60).fold(code(), once).exit(0).0
}

#[test]
fn the_shadow_forgets_what_is_gone_and_ends() {
    let limits = AnalysisLimits {
        shadow_bytes: 20 * 4352,
        ..AnalysisLimits::default()
    };
    let (report, _) = run(&pages(true), limits);
    assert_eq!(report.ending, Some(Ending::System(0)));
    let (report, _) = run(&pages(false), limits);
    assert_eq!(report.ending, Some(Ending::Limit(AnalysisLimit::Shadow)));
}

#[test]
fn snapshots_give_their_memory_to_the_program() {
    // Each function is in the page that the snapshot of the one before holds.
    let program = programs::functions(30);
    let count = |pages| {
        let analysis = analyse(
            machine(&program, pages),
            Config::default(),
            1 << 20,
            1 << 20,
        );
        let kept = analysis.0.candidates.iter();
        (
            analysis.0.ending,
            kept.filter(|found| found.snapshot).count(),
        )
    };
    let (ending, all) = count(1000);
    assert_eq!((ending, all), (Some(Ending::System(0)), 4));
    let (ending, some) = count(5);
    assert_eq!(ending, Some(Ending::System(0)));
    assert!((1..4).contains(&some), "{some}");
}

#[test]
fn a_dump_has_a_limit() {
    let limits = AnalysisLimits {
        dump_bytes: 4096,
        ..AnalysisLimits::default()
    };
    let (_, entry) = run(&programs::one_layer(), limits);
    let error = entry
        .expect("a snapshot")
        .dump()
        .map(|_| ())
        .expect_err("two pages");
    assert_eq!(error.limit, 4096);
}
