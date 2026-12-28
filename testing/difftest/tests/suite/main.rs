/*
 * @file main.rs
 * @brief Runs the references that are available on saved and generated cases.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Runs the references that are available on saved and generated cases.

use std::path::Path;

use difftest::campaign::{Plan, Processors, judge, replay, run};
use difftest::explain::{EXPLANATIONS, Explanation};
use difftest::fidelity;
use difftest::sequence::{self, Ending};
use difftest::{Access, Case, End, Exception, MachineState, Outcome, Vendor};

/// @brief Creates the emulator and the references that this build and this
/// machine have.
///
/// @return The processors.
///
/// @retval `Err` Never. The campaign needs a function that can fail.
#[allow(clippy::unnecessary_wraps)]
fn available() -> Result<Processors, String> {
    let sources = [
        oracle_native::create(),
        oracle_unicorn::create(),
        emulated::create(),
    ];
    Ok(sources.into_iter().flatten().collect())
}

/// @brief Reads the saved cases.
///
/// @param directory Its name.
///
/// @return The name of each file and the case in it.
fn saved(directory: &str) -> Vec<(String, Case)> {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join(directory);
    let files = std::fs::read_dir(directory).unwrap();
    let mut cases: Vec<_> = files
        .map(|file| {
            let path = file.unwrap().path();
            let name = path.file_stem().unwrap().to_str().unwrap().to_owned();
            let text = std::fs::read_to_string(&path).unwrap();
            let case = text
                .parse()
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            (name, case)
        })
        .collect();
    cases.sort_by(|a, b| a.0.cmp(&b.0));
    cases
}

/// @brief Finds the explanation that a saved case is about.
///
/// @param name The name of its file: the `id`, and for a second case of the
/// same one, `--` and some words.
///
/// @return The entry, or `None` if the case is about something else.
fn explained_by(name: &str) -> Option<&'static Explanation> {
    let id = name.split("--").next();
    EXPLANATIONS.iter().find(|entry| Some(entry.id) == id)
}

/// @brief The explanations that only some processors of their vendor need. Their
/// cases pass with them and without them.
const SOME_MODELS: &[&str] = &["cmps-operand-order"];

#[test]
fn saved_cases_have_no_unexplained_difference() {
    let mut processors = available().unwrap();
    let mut vendor = None;
    for processor in &processors {
        // To know which machine it was if this fails.
        println!("{}: {}", processor.name(), processor.model());
        vendor = vendor.or(processor.vendor());
    }
    let all = processors.len() == 3;
    let mut wrong = Vec::new();
    for (name, case) in saved("regressions") {
        let verdict = replay(&case, &mut processors).unwrap();
        let lines = verdict.lines();
        wrong.extend(lines.iter().map(|line| format!("{name}: {line}")));
        // What the processor of this machine does depends on who made it.
        let known = explained_by(&name);
        if let Some(entry) = known
            && all
            && (entry.vendor.is_none() || entry.vendor == vendor)
            && !SOME_MODELS.contains(&entry.id)
            && !verdict.explanations().any(|used| used.id == entry.id)
        {
            wrong.push(format!("{name}: it is not needed for its case"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn explanations_have_a_saved_case() {
    let saved = saved("regressions");
    for entry in EXPLANATIONS {
        let has_case = saved.iter().any(|(name, _)| name == entry.id);
        // What was never observed has no case.
        assert_ne!(has_case, entry.seen.is_empty(), "{}", entry.id);
    }
}

/// @brief A case that failed in the CI with a processor of Intel.
struct Reported {
    /// @brief The case, as the report has it.
    case: &'static str,
    /// @brief The explanation that it has now.
    id: &'static str,
    /// @brief Changes the state after the step to what the report says.
    apply: fn(&mut MachineState),
}

/// @brief Writes the return address below the stack pointer.
///
/// @param after The state after a `call` that failed.
///
/// @param length Size of the instruction.
fn write_return_address(after: &mut MachineState, length: u64) {
    let next = after.cpu.rip + length;
    let slot = after.cpu.gpr[4] - 8;
    after.memory.write(slot, &next.to_le_bytes());
}

/// @brief The cases of the first report that one of these explanations covers.
const REPORTED: &[Reported] = &[
    Reported {
        case: "code f3 43 ff 56 82\nrip 0x10000633\nrflags 0x202\nrsp 0x30000850\n\
               r14 0x200019f2\nfill 0xe4d3c947f6e9685",
        id: "call-writes-before-it-fails",
        apply: |after| write_return_address(after, 5),
    },
    Reported {
        case: "code ff 15 9b 03 00 10\nrip 0x10000c58\nrflags 0x202\nrsp 0x30000787\n\
               memory 0x20000ff9 77 93 fb fc 25 79 a5 ae",
        id: "call-writes-before-it-fails",
        apply: |after| write_return_address(after, 6),
    },
    Reported {
        case: "code 67 f3 a4\nrip 0x100002c2\nrflags 0x202\nrcx 0x1\nrdi 0xffffffffdcd6e708",
        id: "repeat-with-32-bit-registers",
        apply: |after| after.cpu.gpr[7] = 0xdcd6_e708,
    },
    Reported {
        case: "code 67 4e f2 36 41 a5\nrip 0x10000dad\nrflags 0x202\nrdi 0xffffffff56789e6f",
        id: "repeat-with-32-bit-registers",
        apply: |after| after.cpu.gpr[7] = 0x5678_9e6f,
    },
    Reported {
        case: "code 67 f2 2e 65 4a a5\nrip 0x100006ea\nrflags 0x202\nrcx 0x1\n\
               rdi 0x7fffffff20002e5b",
        id: "repeat-with-32-bit-registers",
        apply: |after| after.cpu.gpr[7] = 0x2000_2e5b,
    },
    Reported {
        case: "code 67 f2 af\nrip 0x10000dbb\nrflags 0x202\nrcx 0x100000000",
        id: "repeat-with-32-bit-registers",
        apply: |after| after.cpu.gpr[1] = 0,
    },
    Reported {
        case: "code 67 f2 48 ab\nrip 0x100009e0\nrflags 0x202\nrdi 0xf636f9ee2fffffff",
        id: "repeat-with-32-bit-registers",
        apply: |after| after.cpu.gpr[7] = 0x2fff_ffff,
    },
    Reported {
        case: "code f3 ae\nrip 0x100007f0\nrflags 0x202\nrax 0xb67a48c85e1a7610\nrcx 0x2\n\
               rdi 0x20001102\nmemory 0x20001102 10",
        id: "scas-flags-between-iterations",
        apply: |after| after.cpu.rflags = 0x202,
    },
    Reported {
        case: "code 66 f2 af\nrip 0x1000035d\nrflags 0x202\nrcx 0x7f\nrdi 0x20001fff\n\
               memory 0x20001fff 00 80",
        id: "scas-flags-between-iterations",
        apply: |after| after.cpu.rflags = 0x202,
    },
];

/// @brief What the manual says of `cmps`, which no report has shown yet.
const EXPECTED: &[Reported] = &[Reported {
    case: "code f3 a6\nrip 0x100007f0\nrflags 0x202\nrcx 0x2\nrsi 0x20000100\nrdi 0x20001102",
    id: "scas-flags-between-iterations",
    apply: |after| after.cpu.rflags = 0x202,
}];

/// @brief The explanations about Intel can be checked without a processor of Intel:
/// the emulator does the rest of the instruction, and the report says what is
/// different.
#[test]
fn what_intel_does_is_explained_only_with_intel() {
    let mut emulator = emulated::create().unwrap();
    for reported in REPORTED.iter().chain(EXPECTED) {
        let case: Case = reported.case.parse().unwrap();
        let before = case.machine();
        let ours = emulator.step(&before).unwrap();
        let mut intel = ours.clone();
        (reported.apply)(&mut intel.after);
        assert_ne!(intel, ours, "{case}");
        let verdict = |native: &Outcome, vendor| {
            let outcomes = [("native", native.clone()), ("emulator", ours.clone())];
            judge(&case.code, &before, &outcomes, vendor)
        };
        let explained = verdict(&intel, Some(Vendor::Intel));
        assert_eq!(explained.lines(), [""; 0], "{case}");
        assert!(explained.explanations().all(|used| used.id == reported.id));
        assert_ne!(verdict(&intel, Some(Vendor::Amd)).lines(), [""; 0]);
        // Anything else that changes is still a failure.
        intel.after.cpu.gpr[13] ^= 1;
        assert_ne!(verdict(&intel, Some(Vendor::Intel)).lines(), [""; 0]);
    }
}

/// @brief A page fault of a read.
///
/// @param address The address that could not be read.
///
/// @return How the step ended.
const fn cannot_read(address: u64) -> End {
    End::Exception(Exception::PageFault {
        address,
        access: Some(Access::Read),
    })
}

/// @brief Judges a case with another end on the processor of the machine.
///
/// @param text The case.
///
/// @param end How the step ended there. Nothing else is different.
///
/// @param vendor The vendor of that processor.
///
/// @return What is not explained, and the explanations of the rest.
fn judge_end(text: &str, end: End, vendor: Vendor) -> (Vec<String>, Vec<&'static str>) {
    let case: Case = text.parse().unwrap();
    let before = case.machine();
    let mut outcomes = Vec::new();
    for mut processor in [emulated::create(), oracle_unicorn::create()]
        .into_iter()
        .flatten()
    {
        let ours = processor.step(&before).unwrap();
        outcomes.push((processor.name(), ours));
    }
    let after = before.clone();
    outcomes.insert(0, ("native", Outcome { after, end }));
    let verdict = judge(&case.code, &before, &outcomes, Some(vendor));
    let used = verdict.explanations().map(|used| used.id).collect();
    (verdict.lines(), used)
}

/// @brief The failures that the CI printed: with an AMD Zen 4, five cases and the
/// first instruction of a sequence, and with an AMD Zen 5 the last one. All of them
/// were a page fault at 0, the address in RSI.
const OTHER_ORDER: &[&str] = &[
    "code 64 f3 a6\nrip 0x10000d53\nrflags 0x202\nrcx 0xffff\nrdi 0x2fffffff",
    "code 65 f3 a6\nrip 0x100005e3\nrflags 0x202\nrcx 0x1\nrdi 0x2fffffff",
    "code 67 66 f3 a6\nrip 0x10000221\nrflags 0x202\nrcx 0x2\nrdi 0xacc156ca",
    "code f3 a6\nrip 0x10000a91\nrflags 0x202\nrcx 0xaf14068074d95f3a\n\
     rdi 0xa0cddacfff128fb1",
    "code f3 a6\nrip 0x10000e39\nrflags 0x202\nrcx 0x1\nrdi 0x8000000000000000",
    "code 67 f3 a6\nrip 0x10000b1b\nrflags 0x202\nrcx 0x1\nrdi 0x20003000",
    "code a6\nrip 0x100000bc\nrflags 0x202\nrdi 0xff15adde96c",
];

/// @brief Forms in which no processor was seen to do it. They are explained too,
/// because it depends on the model.
const OTHER_FORMS: &[&str] = &[
    "code f2 a6\nrcx 0x1\nrdi 0x2fffffff",
    "code f2 f3 a6\nrcx 0x1\nrdi 0x2fffffff",
    "code 66 a7\nrdi 0x2fffffff",
    "code f3 a7\nrcx 0x1\nrdi 0x2fffffff",
    // The first bytes of RDI can be read, and the page fault is about the rest.
    "code 48 a7\nrdi 0x20002ffc",
];

#[test]
fn the_order_of_the_operands_of_cmps_is_explained_with_amd() {
    for text in OTHER_ORDER.iter().chain(OTHER_FORMS) {
        let (lines, used) = judge_end(text, cannot_read(0), Vendor::Amd);
        assert_eq!(lines, [""; 0], "{text}");
        assert!(!used.is_empty() && used.iter().all(|id| *id == "cmps-operand-order"));
        // Another vendor, another address and another end are failures.
        for (end, vendor) in [
            (cannot_read(0), Vendor::Intel),
            (cannot_read(1), Vendor::Amd),
            (End::Exception(Exception::GeneralProtection), Vendor::Amd),
            (End::Exception(Exception::InvalidOpcode), Vendor::Amd),
            (End::Completed, Vendor::Amd),
        ] {
            let ours = judge_end(text, end, vendor);
            let same =
                text.contains("rdi 0x8000000000000000") || text.contains("rdi 0xa0cddacfff128fb1");
            // There #GP is what the others say.
            if same && end == End::Exception(Exception::GeneralProtection) {
                assert_eq!(ours, (vec![], vec![]), "{text}");
            } else {
                assert_ne!(ours.0, [""; 0], "{text}: {end:?}");
            }
        }
    }
}

#[test]
fn only_cmps_with_two_faults_is_explained() {
    for (text, end) in [
        // No iteration.
        ("code f3 a6\nrdi 0x2fffffff", cannot_read(0)),
        // Only RDI cannot be read, and then only RSI.
        (
            "code a6\nrsi 0x20000000\nrdi 0x2fffffff",
            cannot_read(0x2000_0000),
        ),
        (
            "code a6\nrsi 0x2fffffff\nrdi 0x20000000",
            cannot_read(0x2000_0000),
        ),
        // Another instruction with the same operands.
        ("code a4\nrdi 0x2fffffff", cannot_read(0x2fff_ffff)),
    ] {
        let (lines, used) = judge_end(text, end, Vendor::Amd);
        assert_ne!(lines, [""; 0], "{text}");
        assert!(!used.contains(&"cmps-operand-order"), "{text}");
    }
}

/// @brief Tells how many cases of each instruction the short campaign has.
///
/// The changed programs of `cargo mutants` get more, because no other campaign
/// looks at them.
///
/// @return `TAILJUMP_CASES`, or 60 without it.
fn cases() -> u32 {
    let given = std::env::var("TAILJUMP_CASES").ok();
    given.map_or(60, |given| given.parse().expect("it is a number"))
}

#[test]
fn a_short_campaign_passes() {
    let plan = Plan {
        operations: difftest::operations(),
        first: 0,
        cases: cases(),
        least: 0,
        seed: 1,
        jobs: 1,
    };
    for processor in available().unwrap() {
        println!("{}: {}", processor.name(), processor.model());
    }
    let report = run(&plan, &available).unwrap();
    assert!(report.passed(), "{report}");
}

#[test]
fn saved_sequences_are_executed_to_the_end() {
    let mut processors = available().unwrap();
    for (name, case) in saved("sequences") {
        let ending = sequence::replay(&case, &mut processors).unwrap();
        assert!(matches!(ending, Ending::Whole), "{name}: {ending:?}");
    }
}

#[test]
fn short_sequences_pass() {
    let plan = sequence::Plan {
        first: 0,
        count: 200,
        seed: 1,
        jobs: 1,
    };
    let report = sequence::run(&plan, &available).unwrap();
    assert!(report.passed(), "{report}");
    assert!(report.whole > 100, "{report}");
}

/// @brief With F2 and F3, Intel has not set the flags where Unicorn has already
/// ended. The cases are from the second report, except for the one of `cmps`, which
/// is what the manual says.
#[test]
fn both_repeats_on_intel_are_explained() {
    let mut processors = available().unwrap();
    let unicorn = processors.iter().position(|p| p.name() == "unicorn");
    let Some(unicorn) = unicorn else { return };
    let mut unicorn = processors.swap_remove(unicorn);
    let mut emulator = emulated::create().unwrap();
    for text in [
        "code f2 67 f3 4b af\nrip 0x10000beb\nrax 0xffffffffffffffff\nrcx 0x2\n\
         rdi 0x20002ff8\nmemory 0x20002ff8 ff ff ff ff ff ff ff ff",
        "code f2 f3 2e af\nrip 0x10000499\nrax 0x7fffffff\nrcx 0x100000000\n\
         rdi 0x123456789588\nmemory 0x123456789588 ff ff ff 7f",
        "code f2 26 f2 f3 43 40 af\nrip 0x100004dc\nrcx 0x100000000\nrdi 0x200024fa",
        "code f2 f3 a7\nrip 0x10000000\nrcx 0x2\nrsi 0x20000100\nrdi 0x20001100",
    ] {
        let case: Case = text.parse().unwrap();
        let before = case.machine();
        let mut intel = emulator.step(&before).unwrap();
        intel.after.cpu.rflags = before.cpu.rflags;
        let outcomes = [
            ("native", intel),
            ("unicorn", unicorn.step(&before).unwrap()),
        ];
        let judged = |vendor| judge(&case.code, &before, &outcomes, Some(vendor));
        let verdict = judged(Vendor::Intel);
        assert_eq!(verdict.lines(), [""; 0], "{case}");
        assert!(
            verdict
                .explanations()
                .all(|used| used.id == "scas-flags-with-both-repeats")
        );
        assert_ne!(judged(Vendor::Amd).lines(), [""; 0]);
    }
}

#[test]
fn the_document_has_the_current_tables() {
    let document = include_str!("../../../../docs/fidelity.md");
    assert!(
        fidelity::update(document).unwrap() == document,
        "run: cargo xtask difftest --write-doc"
    );
}
