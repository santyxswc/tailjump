/*
 * @file sys.rs
 * @brief The system calls that need unsafe code, behind safe functions.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The system calls that need unsafe code, behind safe functions.
//!
//! This is the only module of the workspace, besides the fuzz targets, that is
//! allowed to use it. The kernel validates every argument of these calls and
//! writes only to the buffers that are passed, so what has to be right here are
//! the pointers and their sizes.

#![allow(unsafe_code)]

use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::ptr;

use libc::{c_int, c_long, c_void, pid_t, user_fpregs_struct, user_regs_struct};

/// @brief `PTRACE_SYSEMU_SINGLESTEP`. The crate `libc` has it for some targets
/// only.
const PTRACE_SYSEMU_SINGLESTEP: libc::c_uint = 32;

/// @brief Turns the answer of a system call into a result.
///
/// @param value What the C function returned.
///
/// @return The value.
///
/// @retval `Err` It was -1. The error is the one in `errno`.
fn check<T: PartialEq + From<i8>>(value: T) -> io::Result<T> {
    if value == T::from(-1) {
        Err(io::Error::last_os_error())
    } else {
        Ok(value)
    }
}

/// @brief Creates a file that only exists in memory.
///
/// @param executable Whether it will be executed.
///
/// @return The file. It is closed in a program that this process starts.
///
/// @retval `Err` The kernel refused.
pub fn memory_file(executable: bool) -> io::Result<File> {
    let create = |flags| {
        // SAFETY: the name is a C string that lives for the whole program.
        check(unsafe { libc::memfd_create(c"difftest".as_ptr(), flags) })
    };
    let kind = if executable {
        libc::MFD_EXEC
    } else {
        libc::MFD_NOEXEC_SEAL
    };
    // Kernels before 6.3 do not know the second flag.
    let descriptor = create(libc::MFD_CLOEXEC | kind).or_else(|_| create(libc::MFD_CLOEXEC))?;
    // SAFETY: the descriptor was just created and nothing else owns it.
    Ok(unsafe { File::from_raw_fd(descriptor) })
}

/// @brief Starts a program that this thread traces. It is stopped before its
/// first instruction.
///
/// @param program The program, in a file made by [`memory_file`].
///
/// @param inherited A file that the program keeps open, with the same number.
///
/// @return The process, whose stop has to be waited for.
///
/// @retval `Err` It could not be started or traced.
pub fn start_traced(program: &File, inherited: &File) -> io::Result<Child> {
    let descriptor: RawFd = inherited.as_raw_fd();
    let prepare = move || {
        // SAFETY: this request has no other arguments, they are ignored.
        check(unsafe {
            libc::ptrace(
                libc::PTRACE_TRACEME,
                0,
                ptr::null_mut::<c_void>(),
                ptr::null_mut::<c_void>(),
            )
        })?;
        // SAFETY: the call takes numbers only.
        check(unsafe { libc::fcntl(descriptor, libc::F_SETFD, 0) })?;
        Ok(())
    };
    let mut command = Command::new(format!("/proc/self/fd/{}", program.as_raw_fd()));
    command
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // SAFETY: the closure runs between fork and exec, where only what is safe
    // in a signal handler may be called. It makes two system calls, and creating
    // the error does not allocate.
    unsafe { command.pre_exec(prepare) };
    command.spawn()
}

/// @brief Makes a request that passes numbers only.
///
/// @param request The request.
///
/// @param pid The traced process.
///
/// @param data The last argument, a number.
///
/// @return Nothing.
///
/// @retval `Err` The kernel refused, for example because the process is gone.
fn request(request: libc::c_uint, pid: pid_t, data: c_int) -> io::Result<()> {
    let data = ptr::without_provenance_mut::<c_void>(usize::try_from(data).unwrap_or_default());
    // SAFETY: none of the requests that this module makes with this function
    // uses the arguments as addresses of this process.
    check::<c_long>(unsafe { libc::ptrace(request, pid, ptr::null_mut::<c_void>(), data) })?;
    Ok(())
}

/// @brief Asks the kernel to kill the process if this one ends, and to mark the
/// stops at a system call.
///
/// @param pid The traced process, stopped.
///
/// @return Nothing.
///
/// @retval `Err` The kernel refused.
pub fn set_options(pid: pid_t) -> io::Result<()> {
    request(
        libc::PTRACE_SETOPTIONS,
        pid,
        libc::PTRACE_O_EXITKILL | libc::PTRACE_O_TRACESYSGOOD,
    )
}

/// @brief How a stopped process continues.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resume {
    /// @brief For one instruction, which can be a system call.
    Step,
    /// @brief For one instruction. If it is a system call, the process stops
    /// before the kernel looks at it, and the kernel never executes it.
    StepWithoutSystemCalls,
    /// @brief Until something stops it.
    #[cfg(test)]
    Continue,
}

/// @brief Lets a process continue.
///
/// @param pid The traced process, stopped.
///
/// @param how For how long.
///
/// @param signal Signal that it receives, or 0.
///
/// @return Nothing. It has to be waited for.
///
/// @retval `Err` The kernel refused.
pub fn resume(pid: pid_t, how: Resume, signal: c_int) -> io::Result<()> {
    let how = match how {
        Resume::Step => libc::PTRACE_SINGLESTEP,
        Resume::StepWithoutSystemCalls => PTRACE_SYSEMU_SINGLESTEP,
        #[cfg(test)]
        Resume::Continue => libc::PTRACE_CONT,
    };
    request(how, pid, signal)
}

/// @brief Asks whether the state of a process changed, without waiting.
///
/// @param pid The traced process.
///
/// @return The status in the form of `waitpid`, or `None` if nothing happened.
///
/// @retval `Err` The process does not exist or belongs to another thread.
pub fn poll(pid: pid_t) -> io::Result<Option<c_int>> {
    let mut status = 0;
    // SAFETY: the pointer is to a variable of the right type that is alive.
    let changed =
        check(unsafe { libc::waitpid(pid, &raw mut status, libc::WNOHANG | libc::__WALL) })?;
    Ok((changed == pid).then_some(status))
}

/// @brief Reads the registers.
///
/// @param pid The traced process, stopped.
///
/// @return The registers.
///
/// @retval `Err` The kernel refused.
pub fn registers(pid: pid_t) -> io::Result<user_regs_struct> {
    // SAFETY: the structure has numbers only, and zero is a valid number.
    let mut registers: user_regs_struct = unsafe { std::mem::zeroed() };
    // SAFETY: the kernel writes one structure of this type to the pointer.
    check::<c_long>(unsafe {
        libc::ptrace(
            libc::PTRACE_GETREGS,
            pid,
            ptr::null_mut::<c_void>(),
            &raw mut registers,
        )
    })?;
    Ok(registers)
}

/// @brief Writes the registers.
///
/// @param pid The traced process, stopped.
///
/// @param registers The registers.
///
/// @return Nothing.
///
/// @retval `Err` The kernel refused, for example a base of a segment that is not
/// an address of a program.
pub fn set_registers(pid: pid_t, registers: &user_regs_struct) -> io::Result<()> {
    // SAFETY: the kernel reads one structure of this type from the pointer.
    check::<c_long>(unsafe {
        libc::ptrace(
            libc::PTRACE_SETREGS,
            pid,
            ptr::null_mut::<c_void>(),
            ptr::from_ref(registers),
        )
    })?;
    Ok(())
}

/// @brief Reads the registers of x87 and SSE.
///
/// @param pid The traced process, stopped.
///
/// @return The registers.
///
/// @retval `Err` The kernel refused.
pub fn vector_registers(pid: pid_t) -> io::Result<user_fpregs_struct> {
    // SAFETY: the structure has numbers only, and zero is a valid number.
    let mut registers: user_fpregs_struct = unsafe { std::mem::zeroed() };
    // SAFETY: the kernel writes one structure of this type to the pointer.
    check::<c_long>(unsafe {
        libc::ptrace(
            libc::PTRACE_GETFPREGS,
            pid,
            ptr::null_mut::<c_void>(),
            &raw mut registers,
        )
    })?;
    Ok(registers)
}

/// @brief Writes the registers of x87 and SSE.
///
/// @param pid The traced process, stopped.
///
/// @param registers The registers.
///
/// @return Nothing.
///
/// @retval `Err` The kernel refused, for example a reserved bit of MXCSR.
pub fn set_vector_registers(pid: pid_t, registers: &user_fpregs_struct) -> io::Result<()> {
    // SAFETY: the kernel reads one structure of this type from the pointer.
    check::<c_long>(unsafe {
        libc::ptrace(
            libc::PTRACE_SETFPREGS,
            pid,
            ptr::null_mut::<c_void>(),
            ptr::from_ref(registers),
        )
    })?;
    Ok(())
}

/// @brief Reads why the process received the signal that stopped it.
///
/// @param pid The traced process, stopped by a signal.
///
/// @return The field `si_code`.
///
/// @retval `Err` The kernel refused.
pub fn signal_code(pid: pid_t) -> io::Result<c_int> {
    // SAFETY: the structure has numbers and pointers, and all of them can be 0.
    let mut information: libc::siginfo_t = unsafe { std::mem::zeroed() };
    // SAFETY: the kernel writes one structure of this type to the pointer.
    check::<c_long>(unsafe {
        libc::ptrace(
            libc::PTRACE_GETSIGINFO,
            pid,
            ptr::null_mut::<c_void>(),
            &raw mut information,
        )
    })?;
    Ok(information.si_code)
}
