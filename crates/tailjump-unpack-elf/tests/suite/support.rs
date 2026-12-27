/*
 * @file support.rs
 * @brief Loads a program and analyses it, as a user of the crates would.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Loads a program and analyses it, as a user of the crates would.

use std::ops::ControlFlow;

use tailjump_core::cpu::Cpu;
use tailjump_core::inst::Gpr;
use tailjump_core::machine::{Budget, Machine};
use tailjump_core::mem::{AddressSpace, Limits};
use tailjump_decode_iced::IcedDecoder;
use tailjump_linux::binfmt::{Launch, Layout, fill_stack, load, map_stack};
use tailjump_linux::process::Process;
use tailjump_linux::syscalls::{End, dispatch};
use tailjump_unpack::session::{AtEntry, Loaded};
use tailjump_unpack::{AnalysisLimits, Config, Effects, Pause, Report, Session, System};
use tailjump_unpack_elf::strategies;

/// @brief The simulated Linux. Its calls write nothing in the memory.
#[derive(Debug, Clone)]
pub struct Linux(pub Process);

impl System for Linux {
    type End = End;

    /// @brief Answers a system call.
    ///
    /// @param cpu The registers.
    ///
    /// @param space The memory.
    ///
    /// @param _effects Not used.
    ///
    /// @return Whether the program continues.
    fn call(
        &mut self,
        cpu: &mut Cpu,
        space: &mut AddressSpace,
        _effects: &mut Effects,
    ) -> ControlFlow<End> {
        dispatch(cpu, space, &mut self.0)
    }
}

/// @brief What the tests analyse.
pub type Machined = Machine<IcedDecoder>;

/// @brief Puts a program in memory, ready to run.
///
/// @param file The ELF file.
///
/// @return The program.
pub fn machine(file: &[u8]) -> Machined {
    let elf = tailjump_elf::parse(file).expect("a valid file");
    let layout = Layout::default();
    let limits = Limits {
        pages: 1 << 14,
        mapping_size: 1 << 40,
        mappings: 1000,
        object_size: 1 << 30,
        objects: 10,
    };
    let mut space = AddressSpace::new(layout.bounds().expect("valid"), limits);
    map_stack(&mut space, &layout).expect("it is empty");
    let image = load(file, &elf, &mut space, &layout).expect("it loads");
    let launch = Launch {
        path: b"sample",
        arguments: &[b"sample".to_vec()],
        environment: &[],
        random: [7; 16],
    };
    let stack = fill_stack(&mut space, &layout, &elf, &image, &launch).expect("it fits");
    let mut cpu = Cpu::new();
    cpu.set_rip(image.entry);
    cpu.set_gpr(Gpr::Rsp, stack);
    Machine::new(cpu, space, IcedDecoder)
}

/// @brief Prepares an analysis with the strategies for Linux.
///
/// @param machine The program.
///
/// @param limits The limits.
///
/// @return The session.
pub fn session(machine: Machined, limits: AnalysisLimits) -> Session<Loaded<IcedDecoder, Linux>> {
    let config = Config {
        limits,
        strategies: strategies(),
        ..Config::default()
    };
    Session::new(machine, Linux(Process::new(1 << 16)), config)
}

/// @brief The end of an analysis.
pub struct Analysis {
    /// @brief The report.
    pub report: Report<End>,
    /// @brief The program where it starts.
    pub entry: Option<Session<AtEntry<IcedDecoder, Linux>>>,
    /// @brief What the program wrote, until its end.
    pub output: Vec<u8>,
}

/// @brief Analyses a program to its end.
///
/// @param machine The program.
///
/// @param limits The limits.
///
/// @param budget How long it can run, and in which slices.
///
/// @return What was found.
pub fn analyse(machine: Machined, limits: AnalysisLimits, mut budget: Budget) -> Analysis {
    let mut session = session(machine, limits).start();
    while session.run(&mut budget) == Pause::Slice {}
    let output = session.system().0.output();
    let output = output
        .pieces()
        .flat_map(|(_, bytes)| bytes.to_vec())
        .collect();
    let (report, entry) = session.conclude();
    Analysis {
        report,
        entry,
        output,
    }
}
