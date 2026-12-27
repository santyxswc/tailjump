/*
 * @file main.rs
 * @brief The emulator passes the contract battery and agrees on what is undefined.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The emulator passes the contract battery and agrees on what is
//! undefined.

use difftest::undefined::undefined;
use difftest::{Flag, Generator, Subject, operations};
use emulated::Emulated;
use tailjump_core::exec::{StepError, execute, fetch};
use tailjump_decode_iced::IcedDecoder;

#[test]
fn the_contract_holds() {
    let mut emulator = emulated::create().expect("the regions are mapped");
    println!("{}", emulator.model());
    match difftest::contract::check(emulator.as_mut()) {
        // The two that raise an exception on purpose are not in the list of the
        // engine yet.
        Ok(passed) => assert_eq!(
            passed.unsupported,
            ["ud2", "int3 is reported after the instruction"]
        ),
        Err(wrong) => panic!("{}", wrong.join("\n")),
    }
}

/// @brief The table of the harness was written from the manual on its own, so that an
/// error in the one of the engine cannot hide an error in its results. If they
/// disagree, one of the two is wrong.
#[test]
fn the_two_tables_of_undefined_results_are_the_same() {
    let generator = Generator::new(1);
    let mut emulator = Emulated::new().expect("the regions are mapped");
    let mut compared = 0;
    for operation in operations() {
        for index in 0..2000 {
            let case = generator.case(operation, index).expect("it is under test");
            let before = case.machine();
            let subject = Subject::new(&case.code, &before).expect("it is under test");
            emulator.load(&before).expect("it fits");
            let (cpu, space) = (emulator.cpu(), emulator.space());
            let inst = match fetch(cpu, space, &IcedDecoder) {
                Ok(inst) => inst,
                Err(StepError::Exception(_) | StepError::Unsupported { .. }) => continue,
                Err(StepError::Limit(limit)) => panic!("{limit}"),
            };
            if execute(&mut cpu.clone(), &mut space.clone(), &inst).is_err() {
                continue;
            }
            let engine = tailjump_core::exec::undefined(&inst, cpu, space);
            let harness = undefined(&subject);
            assert_eq!(
                (engine.flags.bits(), engine.destination),
                (harness.flags, harness.destination),
                "the engine says {}, and the harness {}, for\n{case}",
                Flag::names(engine.flags.bits()),
                Flag::names(harness.flags),
            );
            compared += 1;
        }
    }
    assert!(compared > 60_000, "only {compared} were compared");
}
