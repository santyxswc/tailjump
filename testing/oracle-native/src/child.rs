/*
 * @file child.rs
 * @brief The traced process that executes one instruction at a time.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The traced process that executes one instruction at a time.
//!
//! Its instructions are generated, so whatever they are they must not be able to
//! do anything outside the process:
//!
//! * It never makes a system call. It continues with
//!   `PTRACE_SYSEMU_SINGLESTEP`, which stops it at the entry of a system call and
//!   makes the kernel skip the call. The number in RAX does not matter.
//! * If that failed, a seccomp filter that allows nothing would kill it.
//! * It is not a copy of this process but a program of one page ([`image`]). It
//!   has no open files, and its memory is unmapped, except for the regions of
//!   the cases and the stack for signals.
//! * It dies with the tracer, and leaves no core file.
//!
//! The memory of the cases is a file that is mapped in the child, so this
//! process reads and writes it as a file, whatever the permissions in the child
//! are.
//!
//! The kernel tells a tracer which signal an exception became, but not the
//! number of the exception or the kind of access. A signal handler does receive
//! them. So the signal is delivered, the kernel writes its frame to the stack
//! for signals, and the child stops before the first instruction of the
//! handler, which never runs.

use std::fmt::Display;
use std::fs::File;
use std::os::fd::AsRawFd;
use std::os::unix::fs::FileExt;
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, ExitStatus};
use std::time::{Duration, Instant};

use difftest::{
    Access, CpuState, End, Exception, HarnessError, MachineState, Memory, Outcome, Processor,
    REGIONS, Vendor, layout,
};
use libc::{c_int, c_long, pid_t, user_fpregs_struct, user_regs_struct};

use crate::sys::{self, Resume};
use crate::{NAME, image, model};

/// @brief How long one step can take. It takes microseconds.
const PATIENCE: Duration = Duration::from_secs(5);
/// @brief Address of the stack for signals. It is the only thing mapped that a
/// case does not know of, at an address that no case has a reason to use.
const SIGNAL_STACK: u64 = 0x6a5b_3c2d_0000;
/// @brief Its size. The frame has the vector registers, which can take 11 KiB.
const SIGNAL_STACK_SIZE: usize = 0x1_0000;
/// @brief The trap flag, which the single-step uses.
const TRAP_FLAG: u64 = 1 << 8;
/// @brief The resume flag, which the processor sets in the flags that it saves
/// for an exception.
const RESUME_FLAG: u64 = 1 << 16;
/// @brief What the kernel adds to SIGTRAP when the stop is at a system call.
const AT_SYSTEM_CALL: c_int = 0x80;

/// @brief Says that something failed.
///
/// @param what What was being done.
///
/// @return A function that adds the reason.
fn failed<E: Display>(what: &str) -> impl FnOnce(E) -> HarnessError {
    move |error| HarnessError(format!("{what}: {error}"))
}

/// @brief The processor of this machine.
pub struct Native {
    /// @brief The process, or `None` if it failed and has to be created again.
    child: Option<Traced>,
    /// @brief Description of the processor.
    model: String,
}

impl Native {
    /// @brief Creates the child process.
    ///
    /// @return The processor.
    ///
    /// @retval `Err` The process cannot be created or traced.
    pub fn new() -> Result<Self, HarnessError> {
        let cpuinfo = std::fs::read_to_string("/proc/cpuinfo").map_err(failed("/proc/cpuinfo"))?;
        Ok(Self {
            child: Some(Traced::new()?),
            model: model::describe(&cpuinfo),
        })
    }
}

impl Processor for Native {
    /// @brief Short name for the reports.
    ///
    /// @return [`NAME`].
    fn name(&self) -> &'static str {
        NAME
    }

    /// @brief The model of the processor.
    ///
    /// @return What `/proc/cpuinfo` says.
    fn model(&self) -> String {
        self.model.clone()
    }

    /// @brief Who made the processor.
    ///
    /// @return The vendor, which the model starts with.
    fn vendor(&self) -> Option<Vendor> {
        Vendor::from_id(self.model.split(',').next()?)
    }

    /// @brief Executes one instruction in the child.
    ///
    /// @param before The state before it.
    ///
    /// @return The state after it, and how it ended.
    ///
    /// @retval `Err` The child died or did not stop. The next call creates
    /// another one.
    fn step(&mut self, before: &MachineState) -> Result<Outcome, HarnessError> {
        let mut child = match self.child.take() {
            Some(child) => child,
            None => Traced::new()?,
        };
        let outcome = child.step(before)?;
        // Not reached after an error: the child is killed when it is dropped.
        self.child = Some(child);
        Ok(outcome)
    }
}

/// @brief A traced process that is stopped.
struct Traced {
    /// @brief The process.
    process: Child,
    /// @brief The memory of the cases, followed by the stack for signals.
    memory: File,
    /// @brief The registers that it had at the beginning. The segment selectors
    /// come from here.
    registers: user_regs_struct,
}

impl Drop for Traced {
    /// @brief Kills the process and waits for its end.
    fn drop(&mut self) {
        // It fails if the process is already dead, which is fine.
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

impl Traced {
    /// @brief Creates the process and takes away from it all that it does not
    /// need.
    ///
    /// @return The process, ready for a case.
    ///
    /// @retval `Err` One of the steps failed.
    fn new() -> Result<Self, HarnessError> {
        let program = sys::memory_file(true).map_err(failed("memfd_create"))?;
        program
            .write_all_at(&image::build(), 0)
            .map_err(failed("writing the program"))?;
        let memory = sys::memory_file(false).map_err(failed("memfd_create"))?;
        memory
            .set_len((Memory::SIZE + SIGNAL_STACK_SIZE) as u64)
            .map_err(failed("ftruncate"))?;
        let process = sys::start_traced(&program, &memory).map_err(failed("starting the child"))?;
        let mut child = Self {
            process,
            memory,
            // SIGTRAP is waited for below, and the real ones are read then.
            registers: user_regs_struct {
                r15: 0,
                r14: 0,
                r13: 0,
                r12: 0,
                rbp: 0,
                rbx: 0,
                r11: 0,
                r10: 0,
                r9: 0,
                r8: 0,
                rax: 0,
                rcx: 0,
                rdx: 0,
                rsi: 0,
                rdi: 0,
                orig_rax: 0,
                rip: 0,
                cs: 0,
                eflags: 0,
                rsp: 0,
                ss: 0,
                fs_base: 0,
                gs_base: 0,
                ds: 0,
                es: 0,
                fs: 0,
                gs: 0,
            },
        };
        let status = child.wait()?;
        if stop_signal(status) != Some(libc::SIGTRAP) {
            return Err(unexpected("after exec", status));
        }
        sys::set_options(child.pid()).map_err(failed("PTRACE_SETOPTIONS"))?;
        child.registers = sys::registers(child.pid()).map_err(failed("PTRACE_GETREGS"))?;
        child.confine()?;
        Ok(child)
    }

    /// @brief The process id.
    ///
    /// @return The id.
    fn pid(&self) -> pid_t {
        self.process.id().cast_signed()
    }

    /// @brief Maps the regions, prepares the signals and removes the rest.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err` The kernel refused something.
    fn confine(&mut self) -> Result<(), HarnessError> {
        let start = image::SYSCALL;
        let descriptor = u64::from(self.memory.as_raw_fd().unsigned_abs());
        let mut offset = 0;
        let stack = (SIGNAL_STACK, SIGNAL_STACK_SIZE, true, false);
        let regions = REGIONS.map(|r| (r.start, r.size, r.writable, r.executable));
        for (address, size, writable, executable) in regions.into_iter().chain([stack]) {
            let mut protection = libc::PROT_READ;
            if writable {
                protection |= libc::PROT_WRITE;
            }
            if executable {
                protection |= libc::PROT_EXEC;
            }
            let arguments = [
                address,
                size as u64,
                u64::from(protection.unsigned_abs()),
                u64::from((libc::MAP_SHARED | libc::MAP_FIXED_NOREPLACE).unsigned_abs()),
                descriptor,
                offset,
            ];
            self.call("mmap", start, libc::SYS_mmap, arguments)?;
            offset += size as u64;
        }

        // The structures for the kernel go where the stack for signals begins.
        // It grows down from its end and does not get there.
        let handler_flags = libc::SA_SIGINFO | libc::SA_ONSTACK | libc::SA_NODEFER | 0x0400_0000; // SA_RESTORER
        let action = [
            layout::CODE,
            u64::from(handler_flags.unsigned_abs()),
            layout::CODE,
            0,
        ];
        self.place(0, &action)?;
        for signal in [libc::SIGSEGV, libc::SIGBUS, libc::SIGFPE, libc::SIGILL] {
            let arguments = [u64::from(signal.unsigned_abs()), SIGNAL_STACK, 0, 8, 0, 0];
            self.call("rt_sigaction", start, libc::SYS_rt_sigaction, arguments)?;
        }
        self.place(0, &[SIGNAL_STACK, 0, SIGNAL_STACK_SIZE as u64])?;
        let arguments = [SIGNAL_STACK, 0, 0, 0, 0, 0];
        self.call("sigaltstack", start, libc::SYS_sigaltstack, arguments)?;

        // If core_pattern is a pipe, the kernel starts the collector of the host
        // even with a limit of 0. A limit of exactly 1 byte is what prevents it.
        self.place(0, &[1, 1])?;
        let arguments = [u64::from(libc::RLIMIT_CORE), SIGNAL_STACK, 0, 0, 0, 0];
        self.call("setrlimit", start, libc::SYS_setrlimit, arguments)?;
        let everything = [0, u64::from(u32::MAX), 0, 0, 0, 0];
        self.call("close_range", start, libc::SYS_close_range, everything)?;

        // From here on the instruction is in the code page of the cases, because
        // the page of the program goes away with the rest.
        self.memory
            .write_all_at(&[0x0f, 0x05], 0)
            .map_err(failed("writing the code"))?;
        let start = layout::CODE;
        for (address, size) in self.other_memory()? {
            let arguments = [address, size, 0, 0, 0, 0];
            self.call("munmap", start, libc::SYS_munmap, arguments)?;
        }
        let no_new_privileges = [
            u64::from(libc::PR_SET_NO_NEW_PRIVS.unsigned_abs()),
            1,
            0,
            0,
            0,
            0,
        ];
        self.call("prctl", start, libc::SYS_prctl, no_new_privileges)?;
        // A filter of one instruction: return "kill the process".
        let kill = u64::from(libc::BPF_RET | libc::BPF_K)
            | u64::from(libc::SECCOMP_RET_KILL_PROCESS) << 32;
        self.place(0, &[1, SIGNAL_STACK + 16, kill])?;
        let filter = [
            u64::from(libc::SECCOMP_SET_MODE_FILTER),
            0,
            SIGNAL_STACK,
            0,
            0,
            0,
        ];
        self.call("seccomp", start, libc::SYS_seccomp, filter)?;
        Ok(())
    }

    /// @brief Lists the memory that the child does not need.
    ///
    /// @return Address and size of each area. The pages of the kernel are not
    /// among them: some kernels do not let a program unmap them, and they are at
    /// random addresses that no case knows.
    ///
    /// @retval `Err` The list of the kernel cannot be read.
    fn other_memory(&self) -> Result<Vec<(u64, u64)>, HarnessError> {
        let path = format!("/proc/{}/maps", self.pid());
        let maps = std::fs::read_to_string(&path).map_err(failed(&path))?;
        let ours = |start| start == SIGNAL_STACK || REGIONS.iter().any(|r| r.start == start);
        let mut found = Vec::new();
        for line in maps.lines() {
            let range = line
                .split(' ')
                .next()
                .and_then(|range| range.split_once('-'));
            let number = |digits| u64::from_str_radix(digits, 16).ok();
            let area = range.and_then(|(start, end)| Some((number(start)?, number(end)?)));
            let (start, end) = area.ok_or_else(|| failed(&path)("unexpected line"))?;
            let of_the_kernel = line.ends_with(']') && !line.ends_with("[stack]");
            if !ours(start) && !of_the_kernel {
                found.push((start, end - start));
            }
        }
        Ok(found)
    }

    /// @brief Writes numbers where the stack for signals begins.
    ///
    /// @param offset Distance from its first address, in bytes.
    ///
    /// @param words The numbers.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err` The file cannot be written.
    fn place(&self, offset: u64, words: &[u64]) -> Result<(), HarnessError> {
        let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
        self.memory
            .write_all_at(&bytes, Memory::SIZE as u64 + offset)
            .map_err(failed("writing the signal stack"))
    }

    /// @brief Makes the child do a system call.
    ///
    /// @param name Name of the call, for the message.
    ///
    /// @param instruction Address of a `syscall` instruction.
    ///
    /// @param number Number of the call.
    ///
    /// @param arguments Its arguments.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err` The call failed.
    fn call(
        &self,
        name: &str,
        instruction: u64,
        number: c_long,
        arguments: [u64; 6],
    ) -> Result<(), HarnessError> {
        let [rdi, rsi, rdx, r10, r8, r9] = arguments;
        let registers = user_regs_struct {
            rip: instruction,
            rax: number.cast_unsigned(),
            orig_rax: u64::MAX,
            rdi,
            rsi,
            rdx,
            r10,
            r8,
            r9,
            ..self.registers
        };
        let describe = |error: String| HarnessError(format!("{name} in the child: {error}"));
        let status = self
            .run(&registers, Resume::Step)
            .map_err(|error| describe(error.to_string()))?;
        if stop_signal(status) != Some(libc::SIGTRAP) {
            return Err(unexpected(name, status));
        }
        let result = sys::registers(self.pid())
            .map_err(|error| describe(error.to_string()))?
            .rax
            .cast_signed();
        if (-4095..0).contains(&result) {
            let code = i32::try_from(-result).unwrap_or_default();
            return Err(describe(
                std::io::Error::from_raw_os_error(code).to_string(),
            ));
        }
        Ok(())
    }

    /// @brief Continues with other registers and waits for the next stop.
    ///
    /// @param registers The registers.
    ///
    /// @param how For how long it runs.
    ///
    /// @return The status, in the form of `waitpid`.
    ///
    /// @retval `Err` The kernel refused, or the child does not stop.
    fn run(&self, registers: &user_regs_struct, how: Resume) -> Result<c_int, HarnessError> {
        sys::set_registers(self.pid(), registers).map_err(failed("PTRACE_SETREGS"))?;
        sys::resume(self.pid(), how, 0).map_err(failed("continuing the child"))?;
        self.wait()
    }

    /// @brief Waits until the child stops or ends.
    ///
    /// @return The status, in the form of `waitpid`.
    ///
    /// @retval `Err` It takes too long.
    fn wait(&self) -> Result<c_int, HarnessError> {
        let mut start = None;
        loop {
            // The child needs a few microseconds, so asking again is faster than
            // sleeping. The clock is not looked at while it is that fast.
            for _ in 0..100 {
                if let Some(status) = sys::poll(self.pid()).map_err(failed("waitpid"))? {
                    return Ok(status);
                }
                std::thread::yield_now();
            }
            if start.get_or_insert_with(Instant::now).elapsed() > PATIENCE {
                return Err(HarnessError("the child does not stop".to_owned()));
            }
        }
    }

    /// @brief Executes one instruction.
    ///
    /// @param before The state before it.
    ///
    /// @return The state after it, and how it ended.
    ///
    /// @retval `Err` The child died or does not stop, and cannot be used again.
    fn step(&mut self, before: &MachineState) -> Result<Outcome, HarnessError> {
        self.memory
            .write_all_at(before.memory.as_bytes(), 0)
            .map_err(failed("writing the memory"))?;
        let mut vectors = sys::vector_registers(self.pid()).map_err(failed("PTRACE_GETFPREGS"))?;
        put_vectors(&mut vectors, &before.cpu);
        sys::set_vector_registers(self.pid(), &vectors).map_err(failed("PTRACE_SETFPREGS"))?;
        let registers = self.to_registers(&before.cpu);
        let status = self.run(&registers, Resume::StepWithoutSystemCalls)?;
        let signal = stop_signal(status).ok_or_else(|| unexpected("in a step", status))?;

        let mut registers = sys::registers(self.pid()).map_err(failed("PTRACE_GETREGS"))?;
        let vectors = sys::vector_registers(self.pid()).map_err(failed("PTRACE_GETFPREGS"))?;
        let mut memory = vec![0; Memory::SIZE];
        self.memory
            .read_exact_at(&mut memory, 0)
            .map_err(failed("reading the memory"))?;
        let end = match signal {
            libc::SIGTRAP => match sys::signal_code(self.pid()).map_err(failed("siginfo"))? {
                libc::TRAP_TRACE => End::Completed,
                // `int3` comes with the code of the kernel.
                libc::TRAP_BRKPT | 0x80 => End::Exception(Exception::Breakpoint),
                code => return Err(HarnessError(format!("SIGTRAP with the code {code}"))),
            },
            _ if signal == libc::SIGTRAP | AT_SYSTEM_CALL => {
                // The kernel moves the number away from RAX.
                registers.rax = registers.orig_rax;
                // `syscall` copies the flags to R11 with the trap flag, which is
                // there because of the single-step and not of the case.
                registers.r11 &= !TRAP_FLAG;
                End::SystemCall
            }
            libc::SIGSEGV | libc::SIGBUS | libc::SIGFPE | libc::SIGILL => {
                End::Exception(self.exception(signal)?)
            }
            _ => return Err(unexpected("in a step", status)),
        };
        Ok(Outcome {
            after: MachineState {
                cpu: from_registers(&registers, &vectors),
                memory: Memory::from_bytes(memory)
                    .ok_or_else(|| HarnessError("the memory has another size".to_owned()))?,
            },
            end,
        })
    }

    /// @brief Finds out which exception a signal stands for.
    ///
    /// @param signal The signal that the child is about to receive.
    ///
    /// @return The exception.
    ///
    /// @retval `Err` The signal is not delivered, or it is an exception that no
    /// instruction under test causes.
    fn exception(&self, signal: c_int) -> Result<Exception, HarnessError> {
        sys::resume(self.pid(), Resume::StepWithoutSystemCalls, signal)
            .map_err(failed("delivering a signal"))?;
        let status = self.wait()?;
        if stop_signal(status) != Some(libc::SIGTRAP) {
            return Err(unexpected("delivering a signal", status));
        }
        let registers = sys::registers(self.pid()).map_err(failed("PTRACE_GETREGS"))?;
        // The frame starts with the return address of the handler, followed by
        // `ucontext_t`. The machine context is 40 bytes into it, and these three
        // are its registers 19, 20 and 22.
        let context = registers.rsp.wrapping_add(8 + 40);
        let field = |index: u64| {
            let offset = context.wrapping_add(8 * index).wrapping_sub(SIGNAL_STACK);
            let mut bytes = [0; 8];
            let inside = offset < SIGNAL_STACK_SIZE as u64 - 8;
            inside
                .then(|| {
                    self.memory
                        .read_exact_at(&mut bytes, Memory::SIZE as u64 + offset)
                })
                .and_then(Result::ok)
                .map(|()| u64::from_le_bytes(bytes))
                .ok_or_else(|| HarnessError("there is no signal frame".to_owned()))
        };
        let (error, number, address) = (field(19)?, field(20)?, field(22)?);
        exception(number, error, address)
            .ok_or_else(|| HarnessError(format!("exception {number} is not expected")))
    }

    /// @brief Converts the registers of a case.
    ///
    /// @param cpu The registers.
    ///
    /// @return The registers for the kernel.
    fn to_registers(&self, cpu: &CpuState) -> user_regs_struct {
        let [
            rax,
            rcx,
            rdx,
            rbx,
            rsp,
            rbp,
            rsi,
            rdi,
            r8,
            r9,
            r10,
            r11,
            r12,
            r13,
            r14,
            r15,
        ] = cpu.gpr;
        user_regs_struct {
            r15,
            r14,
            r13,
            r12,
            rbp,
            rbx,
            r11,
            r10,
            r9,
            r8,
            rax,
            rcx,
            rdx,
            rsi,
            rdi,
            // Not a system call, or the kernel could want to restart it.
            orig_rax: u64::MAX,
            rip: cpu.rip,
            eflags: cpu.rflags,
            rsp,
            fs_base: cpu.fs_base,
            gs_base: cpu.gs_base,
            ..self.registers
        }
    }
}

/// @brief Converts the registers that the kernel gives.
///
/// @param r The registers.
///
/// @param vectors Those of SSE.
///
/// @return The registers of the case. The trap flag and the resume flag are
/// removed: the first one makes the single-step, and the processor sets the
/// second one in the flags that it saves when an instruction causes an
/// exception.
fn from_registers(r: &user_regs_struct, vectors: &user_fpregs_struct) -> CpuState {
    let mut xmm = [0; 16];
    for (value, words) in xmm.iter_mut().zip(vectors.xmm_space.as_chunks::<4>().0) {
        *value = (words.iter().rev()).fold(0, |value, word| value << 32 | u128::from(*word));
    }
    CpuState {
        gpr: [
            r.rax, r.rcx, r.rdx, r.rbx, r.rsp, r.rbp, r.rsi, r.rdi, r.r8, r.r9, r.r10, r.r11,
            r.r12, r.r13, r.r14, r.r15,
        ],
        rip: r.rip,
        rflags: r.eflags & !(TRAP_FLAG | RESUME_FLAG),
        fs_base: r.fs_base,
        gs_base: r.gs_base,
        xmm,
        mxcsr: vectors.mxcsr,
    }
}

/// @brief Puts the vector registers of a case where the kernel takes them from.
///
/// @param vectors The registers of x87 and SSE.
///
/// @param cpu The registers of the case.
///
/// @return Nothing. Those of x87 stay as they are.
fn put_vectors(vectors: &mut user_fpregs_struct, cpu: &CpuState) {
    vectors.mxcsr = cpu.mxcsr;
    let places = vectors.xmm_space.as_chunks_mut::<4>().0;
    for (words, value) in places.iter_mut().zip(cpu.xmm) {
        let bytes = value.to_le_bytes();
        for (word, bytes) in words.iter_mut().zip(bytes.as_chunks().0) {
            *word = u32::from_le_bytes(*bytes);
        }
    }
}

/// @brief Names an exception.
///
/// @param number Its vector.
///
/// @param error The error code of a page fault.
///
/// @param address The address of a page fault.
///
/// @return The exception, or `None` if it is another one.
fn exception(number: u64, error: u64, address: u64) -> Option<Exception> {
    Some(match number {
        0 => Exception::DivideError,
        6 => Exception::InvalidOpcode,
        12 => Exception::StackFault,
        13 => Exception::GeneralProtection,
        14 => Exception::PageFault {
            address,
            access: Some(if error & 1 << 4 != 0 {
                Access::Fetch
            } else if error & 1 << 1 != 0 {
                Access::Write
            } else {
                Access::Read
            }),
        },
        19 => Exception::FloatingPoint,
        _ => return None,
    })
}

/// @brief The signal that stopped a process.
///
/// @param status The status, in the form of `waitpid`.
///
/// @return The signal, or `None` if the process ended.
fn stop_signal(status: c_int) -> Option<c_int> {
    libc::WIFSTOPPED(status).then(|| libc::WSTOPSIG(status))
}

/// @brief Describes a status that should not have happened.
///
/// @param moment What was being done.
///
/// @param status The status, in the form of `waitpid`.
///
/// @return The error.
fn unexpected(moment: &str, status: c_int) -> HarnessError {
    let what = match stop_signal(status) {
        Some(signal) => format!("stopped with signal {signal}"),
        None => format!("ended, {}", ExitStatus::from_raw(status)),
    };
    HarnessError(format!("the child {what} ({moment})"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use difftest::Case;

    /// @brief A state with an instruction.
    fn state(text: &str) -> MachineState {
        text.parse::<Case>().unwrap().machine()
    }

    #[test]
    fn the_child_only_has_the_memory_of_the_cases() {
        let child = Traced::new().unwrap();
        assert_eq!(child.other_memory().unwrap(), []);
        let descriptors = std::fs::read_dir(format!("/proc/{}/fd", child.pid())).unwrap();
        assert_eq!(descriptors.count(), 0);
    }

    #[test]
    fn a_system_call_that_reaches_the_kernel_kills_the_child() {
        let mut child = Traced::new().unwrap();
        child.step(&state("code 90")).unwrap();
        // Without the emulation of system calls, and the harmless getpid.
        let registers = child.to_registers(&state("code 0f 05\nrax 0x27").cpu);
        child.memory.write_all_at(&[0x0f, 0x05], 0).unwrap();
        let status = child.run(&registers, Resume::Step).unwrap();
        assert_eq!(stop_signal(status), None);
        assert_eq!(libc::WTERMSIG(status), libc::SIGSYS);
        assert!(!libc::WCOREDUMP(status));
    }

    #[test]
    fn a_child_that_does_not_stop_is_noticed() {
        let child = Traced::new().unwrap();
        // jmp to itself
        child.memory.write_all_at(&[0xeb, 0xfe], 0).unwrap();
        let registers = child.to_registers(&state("code eb fe").cpu);
        let error = child.run(&registers, Resume::Continue).unwrap_err();
        assert_eq!(error.0, "the child does not stop");
    }

    #[test]
    fn a_child_that_died_is_replaced() {
        let mut native = Native::new().unwrap();
        let nop = state("code 90\nrip 0x10000000");
        let first = native.child.as_ref().unwrap().pid();
        native.child.as_mut().unwrap().process.kill().unwrap();
        let error = native.step(&nop).unwrap_err();
        assert!(native.child.is_none(), "{error}");
        let outcome = native.step(&nop).unwrap();
        assert_eq!(outcome.after.cpu.rip, 0x1000_0001);
        assert_ne!(native.child.unwrap().pid(), first);
    }

    #[test]
    fn an_unknown_exception_has_no_name() {
        assert_eq!(exception(17, 0, 0), None);
        assert_eq!(
            exception(14, 0b1_0100, 7),
            Some(Exception::PageFault {
                address: 7,
                access: Some(Access::Fetch)
            })
        );
    }
}
