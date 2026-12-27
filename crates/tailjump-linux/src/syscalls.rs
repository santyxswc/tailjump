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
//! // fork() is not here.
//! cpu.set_gpr(Gpr::Rax, 57);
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

mod arch_prctl;
mod brk;
mod clock;
mod close;
mod exit;
mod exit_group;
mod ftruncate;
mod getrandom;
mod identity;
mod ioctl;
mod lseek;
mod memfd_create;
mod mmap;
mod mprotect;
mod mremap;
mod msync;
mod munmap;
mod names;
mod nanosleep;
mod open;
mod openat;
mod pread64;
mod prlimit64;
mod read;
mod readlink;
mod readv;
mod rt_sigaction;
mod rt_sigprocmask;
mod socket;
mod stat;
mod uname;
mod user;
mod write;
mod writev;

use core::ops::ControlFlow;

use tailjump_core::cpu::Cpu;
use tailjump_core::inst::Gpr;
use tailjump_core::mem::{AddressSpace, Limit, ObjectError};

pub use names::name;

use crate::effects::{Effects, Observer};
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
    /// @brief Where every change to the memory has to be told.
    pub effects: Effects<'a>,
}

/// @brief What a system call answers: a value for RAX, or why there is none.
pub type Answer = Result<u64, Failure>;

/// @brief Why a system call gives no value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// @brief An error, which goes to RAX as a negative number.
    Error(Errno),
    /// @brief The program does not continue.
    End(End),
}

impl From<Errno> for Failure {
    /// @brief Wraps an error for the program.
    ///
    /// @param error The error.
    ///
    /// @return The failure.
    fn from(error: Errno) -> Self {
        Self::Error(error)
    }
}

impl From<Limit> for Failure {
    /// @brief Ends the program at a limit of the emulator.
    ///
    /// Linux would have done what the program asked for. An error would make it
    /// follow a path that it does not follow in a real machine.
    ///
    /// @param limit The limit.
    ///
    /// @return The failure.
    fn from(limit: Limit) -> Self {
        Self::End(End::Memory(limit))
    }
}

impl From<ObjectError> for Failure {
    /// @brief Turns an error about an object into the end of the program.
    ///
    /// @param error The error.
    ///
    /// @return The failure.
    fn from(error: ObjectError) -> Self {
        match error {
            ObjectError::Limit(limit) => limit.into(),
            // The descriptors hold their objects, so this does not happen.
            _ => Errno::Ebadf.into(),
        }
    }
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
    /// @brief It needs more memory of the host than was granted, or more pieces
    /// of it. Linux would have given it.
    Memory(Limit),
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
pub static TABLE: &[SystemCall] = &[
    read::CALL,
    write::CALL,
    open::CALL,
    close::CALL,
    stat::STAT,
    stat::CALL,
    stat::LINK,
    lseek::CALL,
    mmap::CALL,
    mprotect::CALL,
    munmap::CALL,
    brk::CALL,
    rt_sigaction::CALL,
    rt_sigprocmask::CALL,
    ioctl::CALL,
    pread64::CALL,
    readv::CALL,
    writev::CALL,
    mremap::CALL,
    msync::CALL,
    nanosleep::CALL,
    identity::PROCESS,
    socket::SOCKET,
    socket::CONNECT,
    socket::SEND,
    exit::CALL,
    uname::CALL,
    ftruncate::CALL,
    readlink::CALL,
    clock::DAY,
    prlimit64::OLD,
    identity::USER_ID,
    identity::GROUP_ID,
    identity::EFFECTIVE_USER_ID,
    identity::EFFECTIVE_GROUP_ID,
    identity::PARENT,
    arch_prctl::CALL,
    identity::THREAD,
    clock::TIME,
    identity::ADDRESS,
    clock::CLOCK,
    nanosleep::CLOCK,
    exit_group::CALL,
    openat::CALL,
    readlink::AT,
    identity::ROBUST,
    prlimit64::CALL,
    getrandom::CALL,
    memfd_create::CALL,
];

/// @brief Answers the system call that the registers describe, for a caller that
/// does not need to know what it does to the memory.
///
/// @param cpu What [`dispatch_with`] receives.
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
    dispatch_with(cpu, space, process, &mut ())
}

/// @brief Answers the system call that the registers describe, and tells what it
/// does to the memory.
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
/// @param observer Receives every change to the memory, in order.
///
/// @return Whether the program continues.
pub fn dispatch_with(
    cpu: &mut Cpu,
    space: &mut AddressSpace,
    process: &mut Process,
    observer: &mut dyn Observer,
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
        effects: Effects { call, observer },
    };
    let answer = match known {
        Some(known) => (known.run)(&mut context, &call.arguments),
        None => unknown(&mut context, call),
    };
    let value = match answer {
        Ok(value) => value,
        Err(Failure::Error(error)) => error.register(),
        Err(Failure::End(end)) => return ControlFlow::Break(end),
    };
    context.cpu.set_gpr(Gpr::Rax, value);
    ControlFlow::Continue(())
}

/// @brief Records a system call that the simulated kernel does not have, or one
/// that it only has with other arguments.
///
/// @param context What a system call receives.
///
/// @param call The call.
///
/// @return `ENOSYS`, or the end if the process is strict.
fn unknown(context: &mut Context<'_>, call: Call) -> Answer {
    context.process.unknown.push(call);
    if context.process.strict {
        Err(Failure::End(End::Unknown(call)))
    } else {
        Err(Errno::Enosys.into())
    }
}
