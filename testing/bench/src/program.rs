/*
 * @file program.rs
 * @brief Runs a program with the parts of the emulator, to look at what it hides.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 0.7.0
 * @copyright Apache-2.0
 */

//! @brief Runs a program with the parts of the emulator, to look at what it hides.
//!
//! `tailjump::run` is what is measured, and it does not tell how much work the
//! machine saved nor what each system call changed. This runs the same program
//! in the same way and does.

use std::ops::ControlFlow;

use serde::{Deserialize, Serialize};
use tailjump::RunOptions;
use tailjump_core::cpu::Cpu;
use tailjump_core::machine::{Budget, Exit, Machine};
use tailjump_core::mem::Limits;
use tailjump_decode_iced::IcedDecoder;
use tailjump_linux::binfmt::{Launch, Layout};
use tailjump_linux::effects::{Effect, Observer};
use tailjump_linux::exec::{Program, exec};
use tailjump_linux::process::{Call, Process};
use tailjump_linux::random::Random;
use tailjump_linux::syscalls::{End, dispatch_with};

/// @brief What a run costs, in units that are the same on every computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    /// @brief Instructions executed.
    pub instructions: u64,
    /// @brief Instructions decoded. The cache had the others.
    pub decoded: u64,
    /// @brief Accesses to memory that had to search for their page.
    pub searched: u64,
}

/// @brief A program, from its first instruction to its end.
#[derive(Debug, Clone)]
pub struct Running {
    /// @brief The processor and the memory.
    pub machine: Machine<IcedDecoder>,
    /// @brief The process.
    process: Process,
}

/// @brief Writes down what a system call changes.
#[derive(Default)]
struct Changes(Vec<Effect>);

impl Observer for Changes {
    /// @brief Writes it down.
    ///
    /// @param _call Not used.
    ///
    /// @param effect The change.
    fn observe(&mut self, _call: &Call, effect: &Effect) {
        self.0.push(*effect);
    }
}

impl Running {
    /// @brief Loads a program as `tailjump::run` does.
    ///
    /// @param file The ELF file.
    ///
    /// @return The program, before its first instruction.
    ///
    /// @retval `Err(_)` It cannot be loaded.
    pub fn load(file: &[u8]) -> Result<Self, String> {
        let options = RunOptions::default();
        let elf = tailjump_elf::parse(file).map_err(|error| error.to_string())?;
        let mut random = Random::new(options.seed);
        let started = exec(&Program {
            file,
            elf: &elf,
            launch: Launch {
                path: &options.program_path,
                arguments: std::slice::from_ref(&options.program_path),
                environment: &options.environment,
                random: random.block(),
            },
            files: &[],
            layout: Layout::default(),
            limits: Limits {
                pages: (options.max_memory + file.len()).div_ceil(4096),
                mapping_size: u64::MAX,
                mappings: 65_536,
                object_size: u64::MAX,
                objects: 1024,
            },
            output_limit: options.max_output,
        })
        .map_err(|error| error.to_string())?;
        Ok(Self {
            machine: Machine::new(started.cpu, started.space, IcedDecoder),
            process: started.process.with_random(random),
        })
    }

    /// @brief Runs to the next system call, and answers it.
    ///
    /// @param asked Receives the registers before the answer.
    ///
    /// @return What it changed, and whether the program continues.
    ///
    /// @retval `Err(_)` Something else happened.
    pub fn next(&mut self, asked: impl FnOnce(&Cpu)) -> Result<(Vec<Effect>, bool), String> {
        let exit = self.machine.run(&mut Budget::new(1_000_000_000), &mut ());
        if exit != Exit::Syscall {
            return Err(format!("it did not reach a system call: {exit:?}"));
        }
        let mut changes = Changes::default();
        let (cpu, space) = self.machine.parts_mut();
        asked(cpu);
        match dispatch_with(cpu, space, &mut self.process, &mut changes) {
            ControlFlow::Continue(()) => Ok((changes.0, true)),
            ControlFlow::Break(End::Exit { .. }) => Ok((changes.0, false)),
            ControlFlow::Break(end) => Err(format!("it ended in another way: {end:?}")),
        }
    }
}

/// @brief Runs a program and counts the work.
///
/// @param file The ELF file.
///
/// @return The counts.
///
/// @retval `Err(_)` It cannot be loaded or does not end by itself.
pub fn count(file: &[u8]) -> Result<Counts, String> {
    let mut running = Running::load(file)?;
    while running.next(|_| ())?.1 {}
    let effort = running.machine.effort();
    Ok(Counts {
        instructions: running.machine.executed(),
        decoded: effort.decoded,
        searched: effort.searched,
    })
}
