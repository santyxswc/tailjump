/*
 * @file strategies.rs
 * @brief Evidence that a Linux program starts.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Evidence that a Linux program starts.

use alloc::boxed::Box;
use alloc::vec::Vec;

use tailjump_core::inst::Gpr;
use tailjump_unpack::evidence::{Group, OepStrategy, Scene, Signal, neutral_strategies};

use crate::image::Image;
use crate::stack::{AT_ENTRY, StartStack};

/// @brief RSP points to what Linux leaves there for a program.
pub const START_STACK: Signal = Signal {
    name: "start_stack",
    group: Group::Start,
    weight: 2,
    meaning: "the stack has the arguments, the environment and the auxiliary vector of a program that starts",
};

/// @brief `AT_ENTRY` has the address.
pub const AUXILIARY_ENTRY: Signal = Signal {
    name: "auxiliary_entry",
    group: Group::Declared,
    weight: 3,
    meaning: "the auxiliary vector says that the program starts here, and the file started somewhere else",
};

/// @brief `e_entry` of the headers in memory is the address.
pub const HEADER_ENTRY: Signal = Signal {
    name: "header_entry",
    group: Group::Declared,
    weight: 3,
    meaning: "there is an ELF header in memory whose entry point is here",
};

/// @brief The code starts as `_start` does.
pub const START_CODE: Signal = Signal {
    name: "start_code",
    group: Group::Code,
    weight: 1,
    meaning: "the first instruction clears the frame pointer, or gives the stack to the dynamic linker",
};

/// @brief Finds [`START_STACK`] and [`AUXILIARY_ENTRY`].
#[derive(Debug, Clone, Copy, Default)]
pub struct Stack;

impl OepStrategy for Stack {
    /// @brief Reads what is at RSP.
    ///
    /// @param scene The program.
    ///
    /// @param\[out\] found Receives the signals.
    fn on_arrival(&self, scene: &Scene<'_>, found: &mut Vec<Signal>) {
        let Some(stack) = StartStack::read(scene.space, scene.cpu.gpr(Gpr::Rsp)) else {
            return;
        };
        found.push(START_STACK);
        let address = scene.candidate.address;
        if stack.value(AT_ENTRY) == Some(address) && address != scene.start {
            found.push(AUXILIARY_ENTRY);
        }
    }
}

/// @brief Finds [`HEADER_ENTRY`].
#[derive(Debug, Clone, Copy, Default)]
pub struct Headers;

impl OepStrategy for Headers {
    /// @brief Looks for headers before the address.
    ///
    /// @param scene The program.
    ///
    /// @param\[out\] found Receives the signal.
    fn on_arrival(&self, scene: &Scene<'_>, found: &mut Vec<Signal>) {
        let address = scene.candidate.address;
        let image = Image::around(scene.space, address);
        // The kernel starts the program of a header with its arguments in the
        // stack. A header that says so of another state is wrong, or lies.
        let starts = StartStack::read(scene.space, scene.cpu.gpr(Gpr::Rsp)).is_some();
        if starts && address != scene.start && image.is_some_and(|image| image.entry() == address) {
            found.push(HEADER_ENTRY);
        }
    }
}

/// @brief Finds [`START_CODE`].
#[derive(Debug, Clone, Copy, Default)]
pub struct Prologue;

/// @brief `endbr64`, which can be before any of [`PROLOGUES`].
const ENDBR64: [u8; 4] = [0xf3, 0x0f, 0x1e, 0xfa];

/// @brief How programs start.
///
/// The ABI asks for a frame pointer of zero in the first frame, and glibc and
/// musl clear it in the first instruction, with one encoding or the other. The
/// dynamic linker of glibc copies RSP to RDI and makes a call.
const PROLOGUES: [&[u8]; 3] = [
    &[0x31, 0xed],
    &[0x48, 0x31, 0xed],
    &[0x48, 0x89, 0xe7, 0xe8],
];

impl OepStrategy for Prologue {
    /// @brief Reads the first instructions.
    ///
    /// @param scene The program.
    ///
    /// @param\[out\] found Receives the signal.
    fn on_arrival(&self, scene: &Scene<'_>, found: &mut Vec<Signal>) {
        let address = scene.candidate.address;
        let mut code = [0; 8];
        if scene.space.peek(address, &mut code).is_err() {
            return;
        }
        let code = code.strip_prefix(&ENDBR64).unwrap_or(&code);
        if PROLOGUES.iter().any(|start| code.starts_with(start)) {
            found.push(START_CODE);
        }
    }
}

/// @brief The strategies for a Linux program: the ones that are valid for any
/// system, and those of this crate.
///
/// @return Them.
#[must_use]
pub fn strategies() -> Vec<Box<dyn OepStrategy>> {
    let mut strategies = neutral_strategies();
    strategies.push(Box::new(Stack));
    strategies.push(Box::new(Headers));
    strategies.push(Box::new(Prologue));
    strategies
}
