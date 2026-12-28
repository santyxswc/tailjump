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
use difftest::{End, Exception, Flag, Generator, Processor, Subject, operations};
use emulated::Emulated;
use tailjump_core::exec::{StepError, execute, fetch};
use tailjump_decode_iced::IcedDecoder;

#[test]
fn the_contract_holds() {
    let mut emulator = emulated::create().expect("the regions are mapped");
    println!("{}", emulator.model());
    match difftest::contract::check(emulator.as_mut()) {
        Ok(passed) => assert_eq!(passed.unsupported, [""; 0]),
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

/// @brief Without this, a campaign could pass because no case gets to what is
/// difficult.
#[test]
fn the_divisions_find_every_exception_in_every_mode() {
    const INEXACT: usize = 5;
    let generator = Generator::new(1);
    let mut emulator = Emulated::new().expect("the regions are mapped");
    // By exception, with the mask and without it.
    let mut found = [[0; 2]; 6];
    // Rounded quotients, by mode.
    let mut rounded = [0; 4];
    for index in 0..10_000 {
        let case = generator.case("divss", index).expect("it is under test");
        let before = case.machine();
        let outcome = emulator.step(&before).expect("it answers");
        let stopped = outcome.end == End::Exception(Exception::FloatingPoint);
        if !stopped && outcome.end != End::Completed {
            continue;
        }
        let mxcsr = before.cpu.mxcsr;
        let new = outcome.after.cpu.mxcsr & !mxcsr;
        for (bit, counts) in found.iter_mut().enumerate() {
            let masked = mxcsr >> (bit + 7) & 1 != 0;
            // Without its mask, the exception is the reason to stop.
            if new >> bit & 1 != 0 && masked != stopped {
                counts[usize::from(stopped)] += 1;
            }
        }
        if !stopped && new >> INEXACT & 1 != 0 {
            rounded[(mxcsr >> 13 & 3) as usize] += 1;
        }
    }
    println!("{found:?} {rounded:?}");
    let least = found.iter().flatten().chain(&rounded).min();
    assert!(
        least.is_some_and(|least| *least >= 20),
        "{found:?} {rounded:?}"
    );
}
