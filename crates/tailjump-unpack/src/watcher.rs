/*
 * @file watcher.rs
 * @brief Whoever looks at a program while it is analysed.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief Whoever looks at a program while it is analysed.

use tailjump_core::cpu::Cpu;
use tailjump_core::machine::Hooks;
use tailjump_core::mem::AddressSpace;

/// @brief Observes the run of an analysis, for example to write a trace.
///
/// It receives the events of the machine as [`Hooks`], next to the engine and
/// without changing what it finds. `S` is the simulated
/// [system](crate::System). `()` observes nothing and costs nothing.
pub trait Watcher<S>: Hooks {
    /// @brief Looks at the program, after the hooks asked for a stop.
    ///
    /// @param stop What they said.
    ///
    /// @param cpu The registers.
    ///
    /// @param space The memory.
    fn stopped(&mut self, stop: Self::Stop, cpu: &Cpu, space: &AddressSpace);

    /// @brief Looks at the program before a system call is answered.
    ///
    /// @param cpu The registers, after `syscall`.
    ///
    /// @param space The memory.
    ///
    /// @param system The system. It can be told to keep something for
    /// [`called`](Self::called).
    fn calling(&mut self, cpu: &Cpu, space: &AddressSpace, system: &mut S);

    /// @brief Looks at the program after a system call was answered.
    ///
    /// @param cpu The registers.
    ///
    /// @param system The system.
    ///
    /// @param ended Whether the program does not continue. The registers have
    /// no result then.
    fn called(&mut self, cpu: &Cpu, system: &mut S, ended: bool);
}

impl<S> Watcher<S> for () {
    /// @brief It never asks for a stop.
    ///
    /// @param stop It cannot exist.
    ///
    /// @param _cpu Not used.
    ///
    /// @param _space Not used.
    fn stopped(&mut self, stop: Self::Stop, _cpu: &Cpu, _space: &AddressSpace) {
        match stop {}
    }

    /// @brief Does nothing.
    ///
    /// @param _cpu Not used.
    ///
    /// @param _space Not used.
    ///
    /// @param _system Not used.
    fn calling(&mut self, _cpu: &Cpu, _space: &AddressSpace, _system: &mut S) {}

    /// @brief Does nothing.
    ///
    /// @param _cpu Not used.
    ///
    /// @param _system Not used.
    ///
    /// @param _ended Not used.
    fn called(&mut self, _cpu: &Cpu, _system: &mut S, _ended: bool) {}
}
