/*
 * @file replay.rs
 * @brief Runs a whole program in Unicorn, with the system calls of another run.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 0.7.0
 * @copyright Apache-2.0
 */

//! @brief Runs a whole program in Unicorn, with the system calls of another run.
//!
//! Unicorn emulates a processor and has no kernel. To measure how long it takes
//! with a program that needs one, somebody else runs the program first and
//! writes down what each system call answered and changed. Here the answers are
//! given back. At each system call the registers have to be those of the other
//! run, so a measurement of something else is not possible.

use std::cell::Cell;
use std::rc::Rc;

use unicorn_engine::{Arch, HookType, Mode, Prot, RegisterX86, Unicorn, X86Insn, uc_error};

/// @brief An address where nothing ends. A run ends in a system call.
const NOWHERE: u64 = u64::MAX;

/// @brief The registers that a program without vectors at its system calls
/// needs, in the order of [`Registers::values`].
const NAMES: [RegisterX86; 19] = [
    RegisterX86::RAX,
    RegisterX86::RCX,
    RegisterX86::RDX,
    RegisterX86::RBX,
    RegisterX86::RSP,
    RegisterX86::RBP,
    RegisterX86::RSI,
    RegisterX86::RDI,
    RegisterX86::R8,
    RegisterX86::R9,
    RegisterX86::R10,
    RegisterX86::R11,
    RegisterX86::R12,
    RegisterX86::R13,
    RegisterX86::R14,
    RegisterX86::R15,
    RegisterX86::RIP,
    RegisterX86::RFLAGS,
    RegisterX86::FS_BASE,
];

/// @brief How many of the registers have to be the same at a system call: those
/// that `syscall` does not change by itself.
const COMPARED: usize = 17;

/// @brief The registers of a program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Registers {
    /// @brief The general ones in the order of the encoding, RIP, RFLAGS and the
    /// base of FS.
    pub values: [u64; 19],
}

/// @brief A change of the memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// @brief Pages are there from now on, with zeros. They replace others.
    Map {
        /// @brief Address of the first one.
        start: u64,
        /// @brief Size in bytes.
        size: u64,
        /// @brief Whether it can be read, written and executed.
        permissions: [bool; 3],
    },
    /// @brief Pages are not there any more.
    Unmap {
        /// @brief Address of the first one.
        start: u64,
        /// @brief Size in bytes.
        size: u64,
    },
    /// @brief The permissions of some pages change.
    Protect {
        /// @brief Address of the first one.
        start: u64,
        /// @brief Size in bytes.
        size: u64,
        /// @brief Whether they can be read, written and executed.
        permissions: [bool; 3],
    },
    /// @brief Bytes are written.
    Write {
        /// @brief Address of the first one.
        address: u64,
        /// @brief The bytes.
        bytes: Vec<u8>,
    },
}

/// @brief A system call of the other run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// @brief The registers when the program made it.
    pub asked: Registers,
    /// @brief The registers when the program continued.
    pub answered: Registers,
    /// @brief What changed in the memory.
    pub changes: Vec<Change>,
}

/// @brief A program and what the kernel answered to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    /// @brief The registers at the first instruction.
    pub start: Registers,
    /// @brief The memory at the first instruction.
    pub memory: Vec<Change>,
    /// @brief The system calls. The program ends in the last one.
    pub calls: Vec<Answer>,
}

/// @brief A program that has not started.
pub struct Prepared<'a> {
    /// @brief The emulator.
    engine: Unicorn<'a, ()>,
    /// @brief What to answer.
    script: &'a Script,
    /// @brief Instructions and writes that the hooks saw.
    seen: Rc<Cell<(u64, u64)>>,
}

/// @brief Explains an error of Unicorn.
///
/// @param what What was being done.
///
/// @return A function for `map_err`.
fn failed(what: &str) -> impl FnOnce(uc_error) -> String {
    move |error| format!("{what}: {error:?}")
}

/// @brief Translates permissions.
///
/// @param permissions Read, write and execute.
///
/// @return Those of Unicorn.
fn protection([read, write, execute]: [bool; 3]) -> Prot {
    let mut protection = Prot::NONE;
    for (allowed, one) in [
        (read, Prot::READ),
        (write, Prot::WRITE),
        (execute, Prot::EXEC),
    ] {
        if allowed {
            protection |= one;
        }
    }
    protection
}

/// @brief Changes the memory.
///
/// @param\[in,out\] engine The emulator.
///
/// @param change How.
///
/// @return Nothing.
///
/// @retval `Err(_)` Unicorn refused it.
fn apply(engine: &mut Unicorn<'_, ()>, change: &Change) -> Result<(), String> {
    match change {
        Change::Map {
            start,
            size,
            permissions,
        } => {
            // It fails if a page is not there, and then there is nothing to
            // remove.
            for page in (*start..start + size).step_by(4096) {
                let _ = engine.mem_unmap(page, 4096);
            }
            engine
                .mem_map(*start, *size, protection(*permissions))
                .map_err(failed("uc_mem_map"))
        }
        Change::Unmap { start, size } => {
            for page in (*start..start + size).step_by(4096) {
                let _ = engine.mem_unmap(page, 4096);
            }
            Ok(())
        }
        Change::Protect {
            start,
            size,
            permissions,
        } => engine
            .mem_protect(*start, *size, protection(*permissions))
            .map_err(failed("uc_mem_protect")),
        Change::Write { address, bytes } => engine
            .mem_write(*address, bytes)
            .map_err(failed("uc_mem_write")),
    }
}

/// @brief Writes the registers.
///
/// @param\[in,out\] engine The emulator.
///
/// @param registers Their values.
///
/// @return Nothing.
///
/// @retval `Err(_)` Unicorn refused it.
fn load(engine: &mut Unicorn<'_, ()>, registers: &Registers) -> Result<(), String> {
    for (name, value) in NAMES.into_iter().zip(registers.values) {
        engine
            .reg_write(name, value)
            .map_err(failed("uc_reg_write"))?;
    }
    Ok(())
}

impl<'a> Prepared<'a> {
    /// @brief Creates an emulator with a program in it.
    ///
    /// @param script The program.
    ///
    /// @param watched Whether to call a function for each instruction and for
    /// each write, as something that follows the program has to do.
    ///
    /// @return The program.
    ///
    /// @retval `Err(_)` Unicorn refused something.
    pub fn new(script: &'a Script, watched: bool) -> Result<Self, String> {
        let mut engine = Unicorn::new(Arch::X86, Mode::MODE_64).map_err(failed("uc_open"))?;
        for change in &script.memory {
            apply(&mut engine, change)?;
        }
        load(&mut engine, &script.start)?;
        engine
            .add_insn_sys_hook(X86Insn::SYSCALL, 1, 0, |engine| {
                let _ = engine.emu_stop();
            })
            .map_err(failed("adding a hook"))?;
        let seen = Rc::new(Cell::new((0, 0)));
        if watched {
            let count = Rc::clone(&seen);
            engine
                .add_code_hook(1, 0, move |_, _, _| {
                    let (instructions, writes) = count.get();
                    count.set((instructions + 1, writes));
                })
                .map_err(failed("adding a hook"))?;
            let count = Rc::clone(&seen);
            engine
                .add_mem_hook(HookType::MEM_WRITE, 1, 0, move |_, _, _, _, _| {
                    let (instructions, writes) = count.get();
                    count.set((instructions, writes + 1));
                    true
                })
                .map_err(failed("adding a hook"))?;
        }
        Ok(Self {
            engine,
            script,
            seen,
        })
    }

    /// @brief Runs the program to its end.
    ///
    /// @return How many instructions and writes the hooks saw: zero without
    /// them.
    ///
    /// @retval `Err(_)` It did something that the other run did not do.
    pub fn run(mut self) -> Result<(u64, u64), String> {
        let mut address = self.script.start.values[16];
        let last = self.script.calls.len().saturating_sub(1);
        for (index, call) in self.script.calls.iter().enumerate() {
            self.engine
                .emu_start(address, NOWHERE, 0, 0)
                .map_err(failed("uc_emu_start"))?;
            for (position, name) in NAMES.into_iter().enumerate().take(COMPARED) {
                let found = self.engine.reg_read(name).map_err(failed("uc_reg_read"))?;
                let expected = call.asked.values[position];
                // `syscall` writes RCX. Unicorn stops before that.
                if found != expected && name != RegisterX86::RCX && name != RegisterX86::R11 {
                    return Err(format!(
                        "at system call {index}, {name:?} is {found:#x} and not {expected:#x}"
                    ));
                }
            }
            if index == last {
                break;
            }
            for change in &call.changes {
                apply(&mut self.engine, change)?;
            }
            load(&mut self.engine, &call.answered)?;
            address = call.answered.values[16];
        }
        Ok(self.seen.get())
    }
}
