/*
 * @file machine.rs
 * @brief Runs the programs of the tests inside the engine.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Runs the programs of the tests inside the engine.

use std::num::NonZeroU64;

use tailjump_core::cpu::Cpu;
use tailjump_core::inst::Gpr;
use tailjump_core::machine::{Budget, Machine};
use tailjump_core::mem::{
    AddressSpace, Backing, Bounds, Limits, Overlap, PAGE_SIZE, PageRange, Paging, Permissions,
};
use tailjump_decode_iced::IcedDecoder;
use tailjump_unpack::session::AtEntry;
use tailjump_unpack::{Config, Pause, Report, Session};

use crate::kernel::Kernel;

/// @brief Address of the first layer, in a page that can only be read and
/// executed.
pub const CODE: u64 = 0x40_0000;

/// @brief Sixteen pages that can be written and executed.
const DATA: u64 = 0x50_0000;

/// @brief Two pages for the stack.
const STACK: u64 = 0x60_0000;

/// @brief Puts a program in memory.
///
/// @param code The program.
///
/// @param pages Pages of the host that it can use.
///
/// @return The machine, before the first instruction.
pub fn machine(code: &[u8], pages: usize) -> Machine<IcedDecoder> {
    let usable = PageRange::new(0x1_0000, 0x7fff_fffe_f000).expect("valid");
    let limits = Limits {
        pages,
        mapping_size: 1 << 40,
        mappings: 100,
        object_size: 1 << 20,
        objects: 20,
    };
    let bounds = Bounds::new(Paging::FourLevel, usable).expect("valid");
    let mut space = AddressSpace::new(bounds, limits);
    let read = Permissions::READ | Permissions::EXECUTE;
    let data = Permissions::READ | Permissions::WRITE;
    let object = space.create_object(code).expect("it fits");
    let file = Backing::Private { object, offset: 0 };
    let size = (code.len() as u64).next_multiple_of(PAGE_SIZE);
    for (start, size, permissions, backing) in [
        (CODE, size, read, file),
        (
            DATA,
            16 * PAGE_SIZE,
            read | Permissions::WRITE,
            Backing::Anonymous,
        ),
        (STACK, 2 * PAGE_SIZE, data, Backing::Anonymous),
    ] {
        let range = PageRange::new(start, size).expect("valid");
        space
            .map(range, permissions, backing, Overlap::Refuse)
            .expect("it fits");
    }
    let mut cpu = Cpu::new();
    cpu.set_rip(CODE);
    cpu.set_gpr(Gpr::Rsp, STACK + PAGE_SIZE);
    Machine::new(cpu, space, IcedDecoder)
}

/// @brief What an analysis gives.
pub type Analysis = (Report<u64>, Option<Session<AtEntry<IcedDecoder, Kernel>>>);

/// @brief Analyses a machine until the end.
///
/// @param machine The machine.
///
/// @param config How.
///
/// @param budget Instructions that it can execute.
///
/// @param slice Instructions between two pauses.
///
/// @return What was found.
pub fn analyse(machine: Machine<IcedDecoder>, config: Config, budget: u64, slice: u64) -> Analysis {
    let mut session = Session::new(machine, Kernel::default(), config).start();
    let mut budget = Budget {
        instructions: budget,
        slice: NonZeroU64::new(slice).expect("not zero"),
    };
    while session.run(&mut budget) == Pause::Slice {}
    // Once it is over it does not continue.
    let executed = session.machine().executed();
    assert_eq!(session.run(&mut budget), Pause::Over);
    assert_eq!(session.machine().executed(), executed);
    session.conclude()
}
