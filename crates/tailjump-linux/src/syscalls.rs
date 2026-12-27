/*
 * @file syscalls.rs
 * @brief The system calls of the simulated kernel.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The system calls of the simulated kernel.
//!
//! Each one is in a file of its own and has an entry in [`TABLE`]: its number,
//! its name and a function that receives a [`Context`]. [`dispatch`] looks the
//! number up, calls the function and leaves the answer in RAX. Adding a system
//! call is adding a file and an entry.
//!
//! No argument reaches the kernel of the host: this crate has no way to call it.
//!
//! ```
//! use core::ops::ControlFlow;
//! use tailjump_core::cpu::Cpu;
//! use tailjump_core::inst::Gpr;
//! use tailjump_core::mem::{AddressSpace, Limits};
//! use tailjump_linux::binfmt::Layout;
//! use tailjump_linux::process::Process;
//! use tailjump_linux::syscalls::{End, dispatch};
//!
//! let limits = Limits { pages: 1, mapping_size: 0, mappings: 0, object_size: 0, objects: 0 };
//! let bounds = Layout::default().bounds().ok_or("no usable address")?;
//! let mut space = AddressSpace::new(bounds, limits);
//! let mut process = Process::new(1024);
//! let mut cpu = Cpu::new();
//!
//! // getpid() is not here yet.
//! cpu.set_gpr(Gpr::Rax, 39);
//! assert_eq!(dispatch(&mut cpu, &mut space, &mut process), ControlFlow::Continue(()));
//! assert_eq!(cpu.gpr(Gpr::Rax).cast_signed(), -38);
//! assert_eq!(process.unknown_calls().total(), 1);
//!
//! // exit(3)
//! cpu.set_gpr(Gpr::Rax, 60);
//! cpu.set_gpr(Gpr::Rdi, 3);
//! let end = ControlFlow::Break(End::Exit { code: 3 });
//! assert_eq!(dispatch(&mut cpu, &mut space, &mut process), end);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod exit;
mod exit_group;
mod names;
mod write;

use core::ops::ControlFlow;

use tailjump_core::cpu::Cpu;
use tailjump_core::inst::Gpr;
use tailjump_core::mem::AddressSpace;

pub use names::name;

use crate::errno::Errno;
use crate::process::{Call, Process};

/// @brief What a system call can read and change.
pub struct Context<'a> {
    /// @brief The registers. RAX is written after the call.
    pub cpu: &'a mut Cpu,
    /// @brief The memory of the program.
    pub space: &'a mut AddressSpace,
    /// @brief The process.
    pub process: &'a mut Process,
}

/// @brief What a system call answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// @brief A value for RAX.
    Value(u64),
    /// @brief An error, which goes to RAX as a negative number.
    Error(Errno),
    /// @brief The program does not continue.
    End(End),
}

/// @brief Why the program does not continue after a system call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum End {
    /// @brief It asked to end.
    Exit {
        /// @brief The lower 8 bits of what it said, which is what its parent
        /// would see.
        code: u8,
    },
    /// @brief It wrote more than the limit. What fits was kept.
    OutputLimit,
    /// @brief The simulated kernel does not have that call, and the process was
    /// made with [`Process::with_strict_calls`].
    Unknown(Call),
}

/// @brief A system call that the simulated kernel has.
#[derive(Debug)]
pub struct SystemCall {
    /// @brief Its number on x86-64.
    pub number: u32,
    /// @brief What it does here and what it does not.
    pub support: &'static str,
    /// @brief Does it. It receives the arguments in order.
    run: fn(&mut Context<'_>, &[u64; 6]) -> Answer,
}

impl SystemCall {
    /// @brief Gives its name.
    ///
    /// @return The name in the kernel.
    #[must_use]
    pub fn name(&self) -> &'static str {
        // A test asserts that all of them have one.
        name(self.number).unwrap_or_default()
    }
}

/// @brief The system calls, by number.
pub static TABLE: &[SystemCall] = &[write::CALL, exit::CALL, exit_group::CALL];

/// @brief Answers the system call that the registers describe.
///
/// RCX and R11 are not touched here: the processor already wrote them when it
/// executed `syscall`.
///
/// @param cpu The registers, after `syscall`. RAX receives the answer.
///
/// @param space The memory.
///
/// @param process The process.
///
/// @return Whether the program continues.
pub fn dispatch(
    cpu: &mut Cpu,
    space: &mut AddressSpace,
    process: &mut Process,
) -> ControlFlow<End> {
    // The bytes in memory order, so the first four are EAX.
    let [a, b, c, d, ..] = cpu.gpr(Gpr::Rax).to_le_bytes();
    let call = Call {
        number: u32::from_le_bytes([a, b, c, d]),
        arguments: [
            cpu.gpr(Gpr::Rdi),
            cpu.gpr(Gpr::Rsi),
            cpu.gpr(Gpr::Rdx),
            cpu.gpr(Gpr::R10),
            cpu.gpr(Gpr::R8),
            cpu.gpr(Gpr::R9),
        ],
        next: cpu.rip(),
    };
    let known = TABLE.iter().find(|known| known.number == call.number);
    let mut context = Context {
        cpu,
        space,
        process,
    };
    let answer = match known {
        Some(known) => (known.run)(&mut context, &call.arguments),
        None => unknown(&mut context, call),
    };
    let value = match answer {
        Answer::Value(value) => value,
        Answer::Error(error) => error.register(),
        Answer::End(end) => return ControlFlow::Break(end),
    };
    context.cpu.set_gpr(Gpr::Rax, value);
    ControlFlow::Continue(())
}

/// @brief Records a system call that the simulated kernel does not have.
///
/// @param context What a system call receives.
///
/// @param call The call.
///
/// @return `ENOSYS`, or the end if the process is strict.
fn unknown(context: &mut Context<'_>, call: Call) -> Answer {
    context.process.unknown.push(call);
    if context.process.strict {
        Answer::End(End::Unknown(call))
    } else {
        Answer::Error(Errno::Enosys)
    }
}
