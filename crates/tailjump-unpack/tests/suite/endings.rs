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

use crate::kernel::{self, Kernel};
use crate::machine::{analyse, machine};
use crate::programs::{OTHER, TARGET, code};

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
fn an_exception_can_be_the_end_that_the_system_expected() {
    // xor ecx, ecx; jmp rcx
    let hidden = [0x31, 0xc9, 0xff, 0xe1];
    let program = code().put(&hidden, TARGET).jump(TARGET).0;
    for (caller, expected) in [(Some(0), true), (Some(1), false), (None, false)] {
        let mut system = Kernel::default();
        system.caller = caller;
        let mut session = Session::new(machine(&program, 1000), system, Config::default()).start();
        let mut budget = Budget {
            instructions: 1 << 20,
            slice: std::num::NonZeroU64::MAX,
        };
        assert_eq!(session.run(&mut budget), Pause::Over);
        let (report, _) = session.conclude();
        let names = report.candidates[0].evidence.iter();
        let last = names
            .map(|found| found.signal.name)
            .any(|name| name == "last_transition");
        assert_eq!(report.ending == Some(Ending::System(0)), expected);
        assert_eq!(last, expected);
        let raised = matches!(
            report.ending,
            Some(Ending::Exception(Exception::PageFault(_)))
        );
        assert_eq!(raised, !expected);
    }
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

#[test]
fn the_start_of_a_dynamic_linker_is_an_end() {
    // Some code of its own, and then the file.
    let program = code()
        .put(&[0xc3], TARGET)
        .enter(TARGET)
        .call(kernel::OPEN, OTHER, 0)
        .jump(OTHER)
        .0;
    let analyse = |linker: u32, entry: Option<u64>| {
        let mut kernel = Kernel::default();
        kernel.linker = Some(linker.into());
        let config = Config {
            entry,
            ..Config::default()
        };
        let mut session = Session::new(machine(&program, 1000), kernel, config).start();
        let mut budget = Budget {
            instructions: 1000,
            slice: std::num::NonZeroU64::MAX,
        };
        assert_eq!(session.run(&mut budget), Pause::Over);
        session
    };
    let session = analyse(OTHER, None);
    let moment = session.hand_off().expect("it starts");
    assert_eq!(moment.machine().cpu().rip(), u64::from(OTHER));
    assert_eq!(moment.system().calls, 1);
    let dump = moment.dump().expect("small");
    assert_eq!(dump.dump().start, crate::machine::CODE);
    let (report, _) = session.conclude();
    let Some(Ending::HandOff {
        transfer: Some(transfer),
    }) = report.ending
    else {
        panic!("{:?}", report.ending);
    };
    assert_eq!(transfer.to, u64::from(OTHER));
    // What starts is not a candidate.
    let addresses: Vec<u64> = report.candidates.iter().map(|it| it.address).collect();
    assert_eq!(addresses, [u64::from(TARGET)]);

    // It is code that is executed for the first time, and not any other.
    let session = analyse(OTHER + 2, None);
    assert!(session.hand_off().is_none());
    assert_eq!(session.conclude().0.ending, Some(Ending::System(0)));
    // What the analyst chose is a candidate also there.
    let session = analyse(OTHER, Some(OTHER.into()));
    assert!(session.hand_off().is_none());
    assert!(matches!(
        session.conclude().0.verdict,
        Verdict::Chosen { .. }
    ));
}
