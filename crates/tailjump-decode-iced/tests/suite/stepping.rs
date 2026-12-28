/*
 * @file stepping.rs
 * @brief What holds for every step, whatever the state and the bytes are.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief What holds for every step, whatever the state and the bytes are.
//!
//! The module only names types of `tailjump-core`, so that the fuzz target can
//! use it, next to `state`.

use tailjump_core::cpu::Cpu;
use tailjump_core::exec::{Exception, Step, StepError, execute, fetch, step, undefined};
use tailjump_core::inst::{Decoder, Gpr, Inst, Mnemonic, Reg, Repeat, Segment, Width};
use tailjump_core::mem::FaultKind;

use crate::state::State;

/// @brief Executes one step and asserts what can be said about it without
/// knowing the instruction.
///
/// @param decoder The decoder.
///
/// @param state The state, which is left as it is after the step.
///
/// @return What the step returned.
///
/// @retval `Err(StepError)` What it returned too.
pub fn check<D: Decoder>(decoder: &D, state: &mut State) -> Result<Step, StepError> {
    let before = state.clone();
    let result = step(&mut state.cpu, &mut state.space, decoder);
    let inst = fetch(&before.cpu, &before.space, decoder);
    match &result {
        Ok(done) => {
            let inst = inst.as_ref().expect("it was executed");
            check_progress(inst, *done, &before.cpu, &state.cpu);
        }
        Err(error) => {
            let mut expected = before.cpu.clone();
            if *error == StepError::Exception(Exception::Breakpoint) {
                // It is a trap: RIP is after the instruction.
                let length = inst.as_ref().map_or(0, Inst::length);
                expected.set_rip(expected.rip().wrapping_add(length.into()));
            }
            if *error == StepError::Exception(Exception::FloatingPoint) {
                // It only adds what it found to MXCSR.
                let (old, new) = (before.cpu.mxcsr(), state.cpu.mxcsr());
                assert_eq!(new & !0x3f, old & !0x3f, "{inst:?}");
                assert_eq!(new & old, old, "{inst:?}");
                expected.set_mxcsr(new);
            }
            assert_eq!(state.cpu, expected, "{error}: {inst:?}");
            assert_eq!(state.memory(), before.memory(), "{error}: {inst:?}");
            assert_ne!(error.to_string(), "");
            if let StepError::Exception(Exception::PageFault(fault)) = error {
                assert_ne!(fault.kind, FaultKind::NonCanonical);
            }
        }
    }
    // The two halves do the same, and the answer depends on the state only.
    if let Ok(inst) = inst {
        let _ = undefined(&inst, &before.cpu, &before.space);
        let mut other = before;
        // A step that ended gives its pages back only when it is dropped.
        let again = execute(&mut other.cpu, &mut other.space, &inst);
        if !matches!(again, Err(StepError::Limit(_))) {
            assert_eq!(again, result, "{inst:?}");
            assert_eq!(other.cpu, state.cpu, "{inst:?}");
        }
        // The operands of a decoder are always those that the engine takes.
        assert!(
            !matches!(result, Err(StepError::Unsupported { .. })),
            "{inst:?}"
        );
    }
    result
}

/// @brief Asserts that RIP and the counter are where the result says.
///
/// @param inst The instruction.
///
/// @param done The result.
///
/// @param before The processor before it.
///
/// @param after The processor after it.
fn check_progress(inst: &Inst, done: Step, before: &Cpu, after: &Cpu) {
    let next = before.rip() + u64::from(inst.length());
    let branches = matches!(
        inst.mnemonic(),
        Mnemonic::Call | Mnemonic::Jcc(_) | Mnemonic::Jmp | Mnemonic::Loop | Mnemonic::Ret
    );
    assert_eq!(done == Step::Syscall, inst.mnemonic() == Mnemonic::Syscall);
    match done {
        Step::Finished => assert!(branches || after.rip() == next, "{inst:?}"),
        Step::Repeating => {
            assert_ne!(inst.repeat(), Repeat::Once);
            assert_eq!(after.rip(), before.rip());
            let low = Reg::new(Gpr::Rcx, Width::W32);
            assert_eq!(
                after.read(low),
                before.read(low).wrapping_sub(1) & 0xffff_ffff
            );
            assert_ne!(after.gpr(Gpr::Rcx), 0);
        }
        Step::Syscall => {
            assert_eq!((after.rip(), after.gpr(Gpr::Rcx)), (next, next));
            assert_eq!(after.gpr(Gpr::R11), before.rflags());
        }
    }
    for segment in [Segment::Fs, Segment::Gs] {
        assert_eq!(after.segment_base(segment), before.segment_base(segment));
    }
}
