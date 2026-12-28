/*
 * @file endings.rs
 * @brief How a run ends, and what that says.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief How a run ends, and what that says.

use tailjump_core::exec::Exception;
use tailjump_core::machine::{Budget, Exhausted};
use tailjump_unpack::{AnalysisLimits, Config, Ending, Pause, Session, Verdict};

use crate::kernel::Kernel;
use crate::machine::{analyse, machine};
use crate::programs::{TARGET, code};

/// @brief Analyses a program that jumps to some generated code.
///
/// @param hidden The code.
///
/// @param lookahead See [`AnalysisLimits::lookahead`].
///
/// @return How it ended, and the names of the evidence for that code.
fn run(hidden: &[u8], lookahead: u64) -> (Option<Ending<u64>>, Vec<&'static str>) {
    let program = code().put(hidden, TARGET).jump(TARGET).0;
    let config = Config {
        limits: AnalysisLimits {
            lookahead,
            ..AnalysisLimits::default()
        },
        ..Config::default()
    };
    let (report, _) = analyse(machine(&program, 1000), config, 50_000, 1000);
    let evidence = &report.candidates[0].evidence;
    let names = evidence.iter().map(|found| found.signal.name).collect();
    (report.ending, names)
}

/// @brief `jmp` to itself.
const LOOP: [u8; 2] = [0xeb, 0xfe];

#[test]
fn a_long_stretch_without_news_is_an_end() {
    assert_eq!(
        run(&LOOP, 5000),
        (Some(Ending::Lookahead), vec!["last_transition"])
    );
}

#[test]
fn an_interrupted_run_says_something_only_if_it_was_long() {
    let exhausted = Some(Ending::Exhausted(Exhausted::Instructions));
    assert_eq!(run(&LOOP, u64::MAX), (exhausted, vec!["last_transition"]));
    // emms is not in the emulator, and hlt is not for programs.
    let unsupported = Ending::Unsupported {
        length: 2,
        mnemonic: "emms".to_owned(),
    };
    assert_eq!(
        run(&[0x90, 0x0f, 0x77], u64::MAX),
        (Some(unsupported), vec![])
    );
    let (ending, evidence) = run(&[0xf4], u64::MAX);
    assert!(matches!(
        ending,
        Some(Ending::Exception(Exception::GeneralProtection { .. }))
    ));
    assert_eq!(evidence, [""; 0]);
}

#[test]
fn it_can_be_concluded_at_any_moment() {
    let program = code().put(&LOOP, TARGET).jump(TARGET).0;
    let system = Kernel::default();
    let mut session = Session::new(machine(&program, 1000), system, Config::default()).start();
    let mut budget = Budget {
        instructions: 1 << 20,
        slice: 100.try_into().expect("not zero"),
    };
    assert_eq!(session.run(&mut budget), Pause::Slice);
    assert_eq!(session.system().calls, 0);
    let (report, entry) = session.conclude();
    assert_eq!((report.ending, report.executed), (None, 100));
    assert!(matches!(report.verdict, Verdict::Inconclusive { .. }));
    assert!(entry.is_some());
}

#[test]
fn everything_that_is_said_has_a_text() {
    use tailjump_unpack::PackerType::{I, II, III, IV, V, VI};

    let config = format!("{:?}", Config::default());
    assert!(config.contains("strategies: 3"), "{config}");
    for text in [
        tailjump_unpack::AnalysisLimit::Shadow.to_string(),
        tailjump_unpack::AnalysisLimit::Layers.to_string(),
        tailjump_unpack::AnalysisLimit::Candidates.to_string(),
        tailjump_unpack::Doubt::LittleEvidence.to_string(),
        tailjump_unpack::Doubt::Tie.to_string(),
        tailjump_unpack::Doubt::Contradicted.to_string(),
        tailjump_unpack::Doubt::NoSnapshot.to_string(),
        tailjump_unpack::Doubt::Unfinished.to_string(),
        tailjump_unpack::DumpTooLarge { limit: 5 }.to_string(),
    ] {
        assert!(text.len() > 20, "{text}");
    }
    let names: String = [I, II, III, IV, V, VI]
        .map(|kind| kind.to_string())
        .concat();
    assert_eq!(names, "IIIIIIIVVVI");
    assert_eq!(tailjump_unpack::Layer::IMAGE.to_string(), "0");
}
