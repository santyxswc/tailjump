/*
 * @file scenarios.rs
 * @brief What the engine finds in programs that are known.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief What the engine finds in programs that are known.

use tailjump_core::mem::{Access, PAGE_SIZE};
use tailjump_unpack::evidence::{Group, OepStrategy, Scene, Signal, Weights};
use tailjump_unpack::{Config, Doubt, Dump, Ending, PackerType, Rebuilder, Standing, Verdict};

use crate::kernel;
use crate::machine::{Analysis, CODE, analyse, machine};
use crate::programs::{self, Code, OTHER, TARGET, code, hidden};

/// @brief Analyses a program that has everything that it needs. The result has
/// to be the same whatever the size of the cache and of the slices is.
///
/// @param code The program.
///
/// @param config How, made again for each run.
///
/// @return What was found.
fn check(code: &[u8], config: impl Fn() -> Config) -> Analysis {
    let expected = analyse(machine(code, 1000), config(), 1 << 20, u64::MAX);
    let dump = |analysis: &Analysis| {
        let entry = analysis.1.as_ref()?;
        assert_eq!(
            entry.machine().cpu(),
            &entry.dump().expect("small").dump().cpu
        );
        Some((
            entry.dump().expect("small").dump().clone(),
            entry.system().calls,
        ))
    };
    for cache in [0, 1, 64] {
        for slice in [1, 7, 100] {
            let mut machine = machine(code, 1000);
            machine.set_cache(cache);
            let analysis = analyse(machine, config(), 1 << 20, slice);
            assert_eq!(analysis.0, expected.0, "cache {cache}, slice {slice}");
            assert_eq!(dump(&analysis), dump(&expected));
        }
    }
    expected
}

/// @brief The names of the evidence of a candidate.
///
/// @param analysis The analysis.
///
/// @param id The number of the candidate.
///
/// @return The names.
fn evidence(analysis: &Analysis, id: u16) -> Vec<&'static str> {
    let candidate = &analysis.0.candidates[usize::from(id) - 1];
    assert_eq!(candidate.id, id);
    let names = candidate.evidence.iter().map(|found| found.signal.name);
    names.collect()
}

/// @brief Says that the program starts at an address, as a profile would.
struct Known(u64);

/// @brief The signal of [`Known`].
const KNOWN: Signal = Signal {
    name: "known",
    group: Group::Declared,
    weight: 1,
    meaning: "the test says so",
};

impl OepStrategy for Known {
    /// @brief Compares the address.
    ///
    /// @param scene The program.
    ///
    /// @param\[out\] found Receives the signal.
    fn on_arrival(&self, scene: &Scene<'_>, found: &mut Vec<Signal>) {
        assert_eq!(scene.start, CODE);
        assert_eq!(scene.cpu.rip(), scene.candidate.address);
        if scene.candidate.address == self.0 {
            found.push(KNOWN);
        }
    }
}

/// @brief The usual configuration and [`Known`].
///
/// @param address The address.
///
/// @return The configuration.
fn knowing(address: u32) -> Config {
    let mut config = Config::default();
    config.strategies.push(Box::new(Known(address.into())));
    config
}

#[test]
fn a_program_that_generates_nothing_has_no_candidates() {
    let program = code().exit(3).0;
    let (report, entry) = check(&program, Config::default);
    assert_eq!(report.verdict, Verdict::NothingGenerated);
    assert_eq!(report.verdict.candidate(), None);
    assert_eq!(report.packer_type, None);
    assert_eq!(report.ending, Some(Ending::System(3)));
    assert_eq!((report.candidates.len(), report.layers.len()), (0, 1));
    assert!(entry.is_none());
}

#[test]
fn how_a_program_runs_changes_nothing() {
    for program in programs::all() {
        let (report, _) = check(&program, Config::default);
        assert_ne!(report.verdict, Verdict::NothingGenerated);
    }
}

#[test]
fn one_kind_of_evidence_is_not_enough() {
    let analysis = check(&programs::one_layer(), Config::default);
    assert_eq!(evidence(&analysis, 1), ["last_transition"]);
    let (report, entry) = analysis;
    let doubt = Doubt::LittleEvidence;
    assert_eq!(
        report.verdict,
        Verdict::Inconclusive {
            candidate: 1,
            doubt
        }
    );
    assert_eq!(report.candidates[0].standing, Standing::Inconclusive(doubt));
    assert_eq!(report.packer_type, Some(PackerType::I));
    // It can be dumped all the same, and nothing of it was executed.
    let session = entry.expect("a snapshot").dump().expect("small");
    let dump = session.dump();
    assert_eq!(dump.cpu.rip(), u64::from(TARGET));
    let length = hidden().len();
    assert_eq!(dump.read(TARGET.into(), length), Some(hidden()));
    assert_eq!(dump.trampoline, None);
}

#[test]
fn a_second_opinion_confirms() {
    let (report, _) = check(&programs::one_layer(), || knowing(TARGET));
    assert_eq!(report.verdict, Verdict::Confirmed { candidate: 1 });
    assert_eq!(report.candidates[0].score, 3);
}

#[test]
fn the_weights_are_data() {
    let config = || Config {
        weights: Weights::from([("known", 0)]),
        ..knowing(TARGET)
    };
    let (report, _) = check(&programs::one_layer(), config);
    assert_eq!(report.candidates[0].score, 2);
    // What weighs nothing confirms nothing.
    assert!(matches!(report.verdict, Verdict::Inconclusive { .. }));
}

#[test]
fn each_layer_supersedes_the_one_before() {
    let analysis = check(&programs::two_layers(), || knowing(OTHER));
    assert_eq!(evidence(&analysis, 1), ["incomplete"]);
    assert_eq!(evidence(&analysis, 2), ["known", "last_transition"]);
    let (report, entry) = analysis;
    assert_eq!(report.verdict, Verdict::Confirmed { candidate: 2 });
    assert_eq!(report.packer_type, Some(PackerType::II));
    assert_eq!(report.candidates[0].standing, Standing::Superseded);
    let layers: Vec<_> = report
        .candidates
        .iter()
        .map(|candidate| (candidate.from.number(), candidate.layer.number()))
        .collect();
    assert_eq!(layers, [(0, 1), (1, 2)]);
    let written: Vec<_> = report.layers.iter().map(|layer| layer.written).collect();
    assert_eq!(written[2], hidden().len() as u64);
    // The end of the second layer led here.
    let session = entry.expect("a snapshot").dump().expect("small");
    let trampoline = session.dump().trampoline.clone().expect("generated");
    assert!(trampoline.contains(&(u64::from(TARGET) + 5 + hidden().len() as u64)));
}

/// @brief Lies about an address with more weight than anything true, and says
/// where a program could start.
struct Liar {
    /// @brief What it says is the start.
    lie: u32,
    /// @brief Where the state is that of a program that starts.
    start: Option<u32>,
}

impl OepStrategy for Liar {
    /// @brief Compares the address.
    ///
    /// @param scene The program.
    ///
    /// @param\[out\] found Receives the signals.
    fn on_arrival(&self, scene: &Scene<'_>, found: &mut Vec<Signal>) {
        let address = scene.candidate.address;
        if address == u64::from(self.lie) {
            found.push(Signal { weight: 5, ..KNOWN });
            found.push(Signal {
                name: "imitated",
                group: Group::Code,
                weight: 1,
                meaning: "the test says so",
            });
        }
        if self.start.is_some_and(|start| address == start.into()) {
            found.push(Signal {
                name: "could_start",
                group: Group::Start,
                weight: 1,
                meaning: "the test says so",
            });
        }
    }
}

/// @brief The verdict on a program about which a packer lies.
///
/// @param program The program.
///
/// @param lie What the packer says is the start.
///
/// @param start Where a program could start.
///
/// @return The analysis.
fn deceived(program: &[u8], lie: u32, start: Option<u32>) -> Analysis {
    check(program, || {
        let mut config = Config::default();
        config.strategies.push(Box::new(Liar { lie, start }));
        config
    })
}

#[test]
fn a_step_that_writes_what_comes_next_is_not_the_program_whatever_it_says() {
    let analysis = deceived(&programs::two_layers(), TARGET, Some(OTHER));
    assert_eq!(evidence(&analysis, 1), ["known", "imitated", "incomplete"]);
    assert_eq!(evidence(&analysis, 2), ["could_start", "last_transition"]);
    assert_eq!(analysis.0.verdict, Verdict::Confirmed { candidate: 2 });
    // The truth has only one piece of evidence, and the lie does not win.
    let analysis = deceived(&programs::two_layers(), TARGET, None);
    let doubt = Doubt::LittleEvidence;
    let candidate = 2;
    assert_eq!(
        analysis.0.verdict,
        Verdict::Inconclusive { candidate, doubt }
    );
}

#[test]
fn a_program_that_jumps_to_what_it_wrote_is_not_told_from_a_packer() {
    // The first candidate is the program, and says so with the truth.
    let analysis = deceived(&programs::two_layers(), TARGET, Some(TARGET));
    assert_eq!(
        evidence(&analysis, 1),
        ["known", "imitated", "could_start", "incomplete"]
    );
    let doubt = Doubt::LittleEvidence;
    let candidate = 2;
    assert_eq!(
        analysis.0.verdict,
        Verdict::Inconclusive { candidate, doubt }
    );
}

/// @brief Reaches the hidden program through a step that a loader wrote, when
/// the program is complete.
///
/// @param call Whether the step calls it, and does not jump to it.
///
/// @return The program.
fn farewell(call: bool) -> Vec<u8> {
    let step = code().nops(20);
    leave(&if call {
        step.enter(TARGET)
    } else {
        step.jump(TARGET)
    })
}

/// @brief The same, with any step.
///
/// @param step The step. It is written in the layer of the program by the same
/// code.
///
/// @return The program.
fn leave(step: &Code) -> Vec<u8> {
    const LOADER: u32 = 0x50_4000;
    let loader = code().nops(20).put(&step.0, OTHER).jump(OTHER).0;
    code()
        .put(&hidden(), TARGET)
        .put(&loader, LOADER)
        .jump(LOADER)
        .0
}

#[test]
fn a_step_that_runs_when_the_program_is_complete_is_not_confirmed() {
    let analysis = deceived(&farewell(false), OTHER, None);
    assert_eq!(evidence(&analysis, 2), ["known", "imitated", "overtaken"]);
    assert_eq!(evidence(&analysis, 3), ["last_transition"]);
    let candidate = 2;
    let doubt = Doubt::Contradicted;
    assert_eq!(
        analysis.0.verdict,
        Verdict::Inconclusive { candidate, doubt }
    );
    // The same if the program is called, when it looks like a start.
    let analysis = deceived(&farewell(true), OTHER, Some(TARGET));
    assert_eq!(evidence(&analysis, 2), ["known", "imitated", "overtaken"]);
    assert_eq!(evidence(&analysis, 3), ["could_start", "last_transition"]);
    assert_eq!(
        analysis.0.verdict,
        Verdict::Inconclusive { candidate, doubt }
    );
}

/// @brief Reaches the hidden program through a step that was written with it,
/// in its layer.
///
/// @param step The step.
///
/// @return The program.
fn beside(step: &Code) -> Vec<u8> {
    code()
        .put(&hidden(), TARGET)
        .put(&step.0, OTHER)
        .jump(OTHER)
        .0
}

/// @brief The verdict when what a step says is believed.
const BELIEVED: Verdict = Verdict::Confirmed { candidate: 1 };

/// @brief The verdict when it is not.
const DOUBTED: Verdict = Verdict::Inconclusive {
    candidate: 1,
    doubt: Doubt::Contradicted,
};

#[test]
fn a_step_that_leaves_its_stack_for_a_program_without_signs_is_not_confirmed() {
    let step = code().nops(20).jump(TARGET);
    for start in [None, Some(OTHER)] {
        let analysis = deceived(&beside(&step), OTHER, start);
        let found = evidence(&analysis, 1);
        assert!(found.ends_with(&["passed_on", "last_transition"]));
        assert_eq!(evidence(&analysis, 2), [""; 0]);
        assert_eq!(analysis.0.verdict, DOUBTED);
    }
    // Also if there is no room for the program in the list.
    let analysis = check(&beside(&step), || {
        let mut config = Config::default();
        config.limits.candidates = 1;
        config.strategies.push(Box::new(Liar {
            lie: OTHER,
            start: None,
        }));
        config
    });
    assert_eq!(analysis.0.dropped_candidates, 1);
    assert_eq!(analysis.0.verdict, DOUBTED);
}

#[test]
fn a_far_conditional_branch_does_not_hide_the_program() {
    let step = code().nops(20).branch(OTHER, TARGET);
    let analysis = deceived(&beside(&step), OTHER, None);
    assert_eq!(analysis.0.candidates[1].address, u64::from(TARGET));
    assert_eq!(analysis.0.verdict, DOUBTED);
    // The program has the state of a start, and that is seen too.
    let analysis = deceived(&beside(&step), OTHER, Some(TARGET));
    assert_eq!(evidence(&analysis, 1), ["known", "imitated", "overtaken"]);
    assert_eq!(analysis.0.verdict, DOUBTED);
}

#[test]
fn a_function_that_ends_in_a_jump_is_a_part_of_the_program() {
    // The program calls a function, and that one jumps to another one. The
    // address to come back to is still in the stack.
    const FUNCTION: u32 = 0x50_4000;
    let program = code()
        .put(&hidden(), TARGET)
        .put(&code().jump(TARGET).0, FUNCTION)
        .put(&code().nops(20).enter(FUNCTION).0, OTHER)
        .jump(OTHER);
    let analysis = deceived(&program.0, OTHER, Some(OTHER));
    assert_eq!(analysis.0.candidates.len(), 3);
    assert_eq!(
        evidence(&analysis, 1),
        ["known", "imitated", "could_start", "last_transition"]
    );
    assert_eq!(analysis.0.verdict, BELIEVED);
}

#[test]
fn what_a_step_can_still_do_to_be_believed() {
    // It leaves something in the stack: sub rsp, 64.
    let moved = code().nops(20).raw(&[0x48, 0x83, 0xec, 0x40]).jump(TARGET);
    // It calls the program.
    let called = code().nops(20).enter(TARGET);
    for step in [moved, called] {
        let analysis = deceived(&beside(&step), OTHER, Some(OTHER));
        assert_eq!(analysis.0.candidates.len(), 2);
        assert_eq!(analysis.0.verdict, BELIEVED);
    }
    // It is near the program, which is then not a candidate, whatever it has.
    let near = TARGET + 256;
    let step = code().nops(20).branch(near, TARGET);
    let program = code()
        .put(&hidden(), TARGET)
        .put(&step.0, near)
        .jump(near)
        .0;
    let analysis = deceived(&program, near, Some(TARGET));
    assert_eq!(analysis.0.candidates.len(), 1);
    assert_eq!(analysis.0.verdict, BELIEVED);
}

/// @brief Says that a program could start at two addresses, as the stack does,
/// and that it looks like one at some of them.
struct Starts(&'static [u32]);

impl OepStrategy for Starts {
    /// @brief Compares the address.
    ///
    /// @param scene The program.
    ///
    /// @param\[out\] found Receives the signals.
    fn on_arrival(&self, scene: &Scene<'_>, found: &mut Vec<Signal>) {
        let is = |start: &u32| scene.candidate.address == u64::from(*start);
        let signal = |name, group| Signal {
            name,
            group,
            weight: 1,
            meaning: "the test says so",
        };
        if [OTHER, TARGET].iter().any(is) {
            found.push(signal("could_start", Group::Start));
        }
        if self.0.iter().any(is) {
            found.push(signal("looks", Group::Code));
        }
    }
}

/// @brief The verdict on a program with two places where it could start.
///
/// @param program The program.
///
/// @param looks Which of them look like a start.
///
/// @return The analysis.
fn starting_twice(program: &[u8], looks: &'static [u32]) -> Analysis {
    check(program, || {
        let mut config = Config::default();
        config.strategies.push(Box::new(Starts(looks)));
        config
    })
}

/// @brief Checks what is said of a jump from one start to another, at the end of
/// a program.
///
/// @param program The program. Its last two candidates are the ends of the jump.
///
/// @param first The number of the first of them.
fn check_split_start(program: &[u8], first: u16) {
    let second = first + 1;
    let ambiguous = |candidate| Verdict::Inconclusive {
        candidate,
        doubt: Doubt::Contradicted,
    };
    // The program begins with a jump, as those of Go do.
    let analysis = starting_twice(program, &[OTHER]);
    let start = ["could_start", "looks", "last_transition"];
    assert_eq!(evidence(&analysis, first), start);
    assert_eq!(evidence(&analysis, second), ["could_start"]);
    assert_eq!(analysis.0.verdict, Verdict::Confirmed { candidate: first });
    // A trampoline leads to it, as in the sample with that name.
    let analysis = starting_twice(program, &[TARGET]);
    assert!(evidence(&analysis, first).contains(&"trampoline"));
    assert_eq!(evidence(&analysis, second), start);
    assert_eq!(analysis.0.verdict, Verdict::Confirmed { candidate: second });
    // Nothing tells one from the other.
    let analysis = starting_twice(program, &[]);
    let either = ["could_start", "ambiguous", "last_transition"];
    assert_eq!(evidence(&analysis, second), either);
    assert_eq!(analysis.0.verdict, ambiguous(second));
    // Both look like a start, and the lie of one of them has more weight.
    let analysis = check(program, || {
        let mut config = Config::default();
        config.strategies.push(Box::new(Starts(&[OTHER, TARGET])));
        config.strategies.push(Box::new(Liar {
            lie: OTHER,
            start: None,
        }));
        config
    });
    assert!(evidence(&analysis, first).contains(&"overtaken"));
    assert_eq!(analysis.0.verdict, ambiguous(first));
}

#[test]
fn a_jump_in_one_layer_is_a_trampoline_or_the_start_of_the_program() {
    let program = code()
        .put(&hidden(), TARGET)
        .put(&code().jump(TARGET).0, OTHER)
        .jump(OTHER);
    check_split_start(&program.0, 1);
}

#[test]
fn a_jump_to_an_older_layer_is_a_trampoline_or_the_start_of_the_program() {
    const LOADER: u32 = 0x50_4000;
    let start = code().jump(TARGET).0;
    let loader = code().nops(20).put(&start, OTHER).jump(OTHER).0;
    let program = code()
        .put(&hidden(), TARGET)
        .put(&loader, LOADER)
        .jump(LOADER);
    check_split_start(&program.0, 2);
}

#[test]
fn a_step_that_jumps_to_a_newer_layer_is_not_the_program() {
    const LOADER: u32 = 0x50_4000;
    let step = code().jump(TARGET).0;
    let loader = code().nops(20).put(&hidden(), TARGET).jump(OTHER).0;
    let program = code().put(&step, OTHER).put(&loader, LOADER).jump(LOADER);
    let analysis = starting_twice(&program.0, &[]);
    let step = ["could_start", "trampoline", "overtaken"];
    assert_eq!(evidence(&analysis, 2), step);
    assert_eq!(evidence(&analysis, 3), ["could_start", "last_transition"]);
    assert_eq!(analysis.0.verdict, Verdict::Confirmed { candidate: 3 });
}

#[test]
fn layers_that_call_each_other_are_one_program() {
    // The third candidate was there before the second one, which calls it.
    let analysis = deceived(&farewell(true), OTHER, None);
    assert_eq!(
        evidence(&analysis, 2),
        ["known", "imitated", "last_transition"]
    );
    assert_eq!(evidence(&analysis, 3), [""; 0]);
    assert_eq!(analysis.0.verdict, Verdict::Confirmed { candidate: 2 });
}

#[test]
fn nothing_neutral_says_that_a_program_starts() {
    let analysis = check(&programs::unmapped(), Config::default);
    assert_eq!(evidence(&analysis, 1), ["trampoline", "passed_on"]);
    assert_eq!(
        evidence(&analysis, 2),
        ["sealed", "writer_gone", "last_transition"]
    );
    let (report, entry) = analysis;
    // Both are in the layer 1, and the way in was the trampoline.
    let last = &report.candidates[1];
    assert_eq!((last.from, last.layer), (last.layer, last.from));
    assert!(last.enters);
    assert_eq!(
        report.verdict,
        Verdict::Inconclusive {
            candidate: 2,
            doubt: Doubt::LittleEvidence
        }
    );
    assert_eq!(report.packer_type, Some(PackerType::I));
    let dump = entry.expect("a snapshot").dump().expect("small");
    let region = dump.dump().region(TARGET.into()).expect("mapped");
    assert!(!region.permissions.allow(Access::Write));
    assert_eq!(dump.dump().region(CODE), None);
    assert_eq!(dump.dump().read(CODE, 1), None);
}

#[test]
fn a_function_that_returns_is_not_the_program() {
    let program = code()
        .put(&[0x90, 0xc3], OTHER)
        .enter(OTHER)
        .put(&hidden(), TARGET)
        .jump(TARGET)
        .0;
    let analysis = check(&program, || knowing(TARGET));
    assert_eq!(evidence(&analysis, 1), ["overtaken"]);
    assert!(analysis.0.candidates[0].returned);
    assert_eq!(analysis.0.verdict, Verdict::Confirmed { candidate: 2 });
    // It went back to the first layer.
    assert_eq!(analysis.0.packer_type, Some(PackerType::III));
}

#[test]
fn what_the_program_generates_does_not_take_its_place() {
    let start = code()
        .nops(20)
        .put(&[0x90, 0xc3], OTHER)
        .enter(OTHER)
        .exit(7)
        .0;
    let program = code().put(&start, TARGET).jump(TARGET).0;
    let analysis = check(&program, || knowing(TARGET));
    assert_eq!(evidence(&analysis, 1), ["known", "last_transition"]);
    // The code after the call is executed for the first time when the function
    // returns, and it is still the caller of the function.
    assert!(analysis.0.candidates[1].returned);
    assert_eq!(analysis.0.candidates.len(), 2);
    assert_eq!(analysis.0.verdict, Verdict::Confirmed { candidate: 1 });
    assert_eq!(analysis.0.packer_type, Some(PackerType::I));
}

#[test]
fn execution_can_continue_into_what_it_wrote() {
    // The copy goes to the next page, and the program ends where it starts.
    let fill = 4096 - 5 - hidden().len() - 5 - 7 - 5 - 2;
    let program = code().put(&hidden(), OTHER).nops(fill).0;
    assert_eq!(program.len(), 4096);
    // The same code, in memory that can be written, by a layer before it.
    let target = OTHER - 4096;
    let first = code().put(&program, target).jump(target).0;
    let analysis = check(&first, || knowing(OTHER));
    let last = &analysis.0.candidates[1];
    assert_eq!((last.address, last.transfer), (OTHER.into(), None));
    assert_eq!(analysis.0.verdict, Verdict::Confirmed { candidate: 2 });
}

#[test]
fn the_type_says_how_the_packer_and_the_program_alternate() {
    for (program, expected) in [
        (programs::with_help(), PackerType::IV),
        (programs::in_pieces(OTHER), PackerType::V),
        (programs::in_pieces(TARGET), PackerType::VI),
    ] {
        // Without this the last piece would be the best candidate, because
        // nothing older is executed after it.
        let config = || {
            let mut config = Config::default();
            config.strategies.push(Box::new(First));
            config
        };
        let (report, _) = check(&program, config);
        assert_eq!(report.ending, Some(Ending::System(7)));
        assert!(report.candidates[0].returned, "{expected}");
        assert_eq!(report.verdict.candidate(), Some(1), "{expected}");
        assert_eq!(report.packer_type, Some(expected));
    }
}

/// @brief Says that the program starts at the first candidate.
struct First;

impl OepStrategy for First {
    /// @brief Looks at the number.
    ///
    /// @param scene The program.
    ///
    /// @param\[out\] found Receives the signal.
    fn on_arrival(&self, scene: &Scene<'_>, found: &mut Vec<Signal>) {
        if scene.candidate.id == 1 {
            found.push(Signal { weight: 5, ..KNOWN });
        }
    }
}

#[test]
fn code_that_comes_from_the_kernel_is_generated() {
    let target = u64::from(TARGET);
    let other = u64::from(OTHER);
    let read = code().call(kernel::READ, TARGET, 0).jump(TARGET).0;
    let store = code()
        .call(kernel::SHARE, OTHER, 0)
        .call(kernel::STORE, 0x10_0000, 0)
        .jump(OTHER)
        .0;
    let open = code().call(kernel::OPEN, OTHER, 0).jump(OTHER).0;
    for (program, address, writer) in [
        (read, target, Some(CODE + 15)),
        (store, other, Some(CODE + 32)),
        (open, other, None),
    ] {
        let (report, entry) = check(&program, Config::default);
        assert_eq!(report.ending, Some(Ending::System(0)));
        let candidate = &report.candidates[0];
        assert_eq!((candidate.address, candidate.layer.number()), (address, 1));
        assert_eq!(candidate.writer, writer);
        let dump = entry.expect("a snapshot").dump().expect("small");
        let bytes = dump.dump().read(address, kernel::FILE.len());
        assert_eq!(bytes.as_deref(), Some(&kernel::FILE[..]));
    }
}

#[test]
fn code_written_through_another_mapping_is_generated() {
    let program = code()
        .call(kernel::SHARE, TARGET, 0)
        .call(kernel::SHARE, OTHER, 0)
        .put(&hidden(), TARGET)
        .call(kernel::UNMAP, TARGET, 4096)
        .call(kernel::SEAL, OTHER, 4096)
        .jump(OTHER)
        .0;
    let analysis = check(&program, Config::default);
    // The second stage of a packer that fails has this evidence too.
    assert_eq!(evidence(&analysis, 1), ["sealed", "last_transition"]);
    let doubt = Doubt::LittleEvidence;
    let candidate = 1;
    assert_eq!(
        analysis.0.verdict,
        Verdict::Inconclusive { candidate, doubt }
    );
}

/// @brief Counts the pages of a dump.
struct Pages;

impl Rebuilder for Pages {
    type Output = usize;
    type Error = ();

    /// @brief Counts.
    ///
    /// @param dump The dump.
    ///
    /// @return How many there are.
    ///
    /// @retval `Err(())` There are none.
    fn rebuild(&self, dump: &Dump) -> Result<usize, ()> {
        let pieces = dump.regions.iter().flat_map(|region| &region.pieces);
        let bytes: usize = pieces.map(|piece| piece.bytes.len()).sum();
        if bytes == 0 {
            Err(())
        } else {
            Ok(bytes / 4096)
        }
    }
}

#[test]
fn a_dump_can_be_rebuilt_and_read() {
    let (_, entry) = check(&programs::one_layer(), Config::default);
    let entry = entry.expect("a snapshot");
    assert!(format!("{entry:?}").starts_with("Session("));
    let session = entry.dump().expect("small");
    // The code and what it wrote. Nobody used the stack.
    assert_eq!(session.rebuild(&Pages), Ok(2));
    let dump = session.dump();
    let end = u64::from(TARGET) + 16 * PAGE_SIZE;
    assert_eq!(dump.read(end - 4, 4), Some(vec![0; 4]));
    assert_eq!(dump.read(end - 4, 5), None);
    assert_eq!(dump.read(u64::MAX, 2), None);
}

/// @brief A configuration that knows where the program starts.
///
/// @param entry The address.
///
/// @return The configuration.
fn chosen(entry: u32) -> Config {
    Config {
        entry: Some(entry.into()),
        ..Config::default()
    }
}

#[test]
fn the_analyst_can_choose() {
    // The first of two layers, which would never be the answer.
    let (report, entry) = check(&programs::two_layers(), || chosen(TARGET));
    let (free, _) = check(&programs::two_layers(), Config::default);
    let other = free
        .candidates
        .iter()
        .find(|it| it.address == u64::from(TARGET));
    let id = other.expect("it is executed").id;
    assert_ne!(free.verdict.candidate(), Some(id));
    assert_eq!(report.verdict, Verdict::Chosen { candidate: id });
    let entry = entry.expect("a snapshot");
    assert_eq!(entry.machine().cpu().rip(), u64::from(TARGET));
    let chosen_one = &report.candidates[usize::from(id) - 1];
    assert_eq!(chosen_one.standing, Standing::Chosen);
}

#[test]
fn what_is_chosen_does_not_have_to_be_a_branch() {
    // The second instruction of what is hidden, where execution only continues.
    let address = TARGET + 1;
    let hidden = [&[0x90][..], &hidden()].concat();
    let program = code().put(&hidden, TARGET).jump(TARGET).0;
    let (report, entry) = check(&program, || chosen(address));
    assert_eq!(report.verdict, Verdict::Chosen { candidate: 2 });
    assert_eq!(report.candidates[1].transfer, None);
    let entry = entry.expect("a snapshot");
    assert_eq!(entry.machine().cpu().rip(), u64::from(address));
}

#[test]
fn what_is_never_executed_cannot_be_chosen() {
    let (report, _) = check(&programs::one_layer(), || chosen(0x1234));
    assert!(!matches!(report.verdict, Verdict::Chosen { .. }));
    // Without room for a snapshot there is nothing to dump.
    let (report, entry) = check(&programs::one_layer(), || Config {
        limits: tailjump_unpack::AnalysisLimits {
            snapshots: 0,
            ..Default::default()
        },
        ..chosen(TARGET)
    });
    let doubt = Doubt::NoSnapshot;
    assert_eq!(
        report.verdict,
        Verdict::Inconclusive {
            candidate: 1,
            doubt
        }
    );
    assert!(entry.is_none());
}

#[test]
fn a_return_to_a_direct_call_is_not_an_arrival() {
    // call next; two of nop; ret, over which it jumps; and the end. Neither the
    // function nor what follows the call was executed before.
    let start = code()
        .nops(20)
        .raw(&[0xe8, 2, 0, 0, 0, 0xeb, 2, 0x90, 0xc3])
        .exit(7)
        .0;
    let program = code().put(&start, TARGET).jump(TARGET).0;
    let analysis = check(&program, || knowing(TARGET));
    assert_eq!(analysis.0.ending, Some(Ending::System(7)));
    assert_eq!(analysis.0.candidates.len(), 1);
    assert_eq!(evidence(&analysis, 1), ["known", "last_transition"]);
    assert_eq!(analysis.0.verdict, Verdict::Confirmed { candidate: 1 });
}

#[test]
fn a_branch_is_direct_or_not_whatever_its_prefixes_are() {
    // Each one goes to what follows it, in the same layer.
    for (branch, candidates) in [
        (&[0xeb, 0][..], 1),
        // With a prefix of a segment and one of the size.
        (&[0x2e, 0xeb, 0], 1),
        (&[0x48, 0xe9, 0, 0, 0, 0], 1),
        // lea rax, [rip + 2]; jmp rax
        (&[0x48, 0x8d, 0x05, 2, 0, 0, 0, 0xff, 0xe0], 2),
        // lea r8, [rip + 3]; jmp r8
        (&[0x4c, 0x8d, 0x05, 3, 0, 0, 0, 0x41, 0xff, 0xe0], 2),
        // lea r8, [rip + 4]; notrack jmp r8
        (&[0x4c, 0x8d, 0x05, 4, 0, 0, 0, 0x3e, 0x41, 0xff, 0xe0], 2),
    ] {
        let start = code().nops(20).raw(branch).exit(7).0;
        let program = code().put(&start, TARGET).jump(TARGET).0;
        let (report, _) = check(&program, Config::default);
        assert_eq!(report.ending, Some(Ending::System(7)), "{branch:x?}");
        assert_eq!(report.candidates.len(), candidates, "{branch:x?}");
    }
}
