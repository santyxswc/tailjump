/*
 * @file rows.rs
 * @brief The techniques, and what is recorded of each one.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

//! @brief The techniques, and what is recorded of each one.

use super::Verdict::{self, Noticed, Stopped, Unnoticed};

/// @brief `T1497.001`, System Checks.
const SYSTEM: &str = "T1497.001";
/// @brief `T1497.003`, Time Based Checks.
const TIME: &str = "T1497.003";
/// @brief `T1622`, Debugger Evasion.
const DEBUGGER: &str = "T1622";
/// @brief `T1027.002`, Software Packing: it hides the code and detects nothing.
const PACKING: &str = "T1027.002";
/// @brief No technique of ATT&CK describes it.
const NONE: &str = "—";

/// @brief A technique.
#[derive(Debug)]
pub struct Row {
    /// @brief Name of the program in `samples/redpills`.
    pub name: &'static str,
    /// @brief What it does.
    pub technique: &'static str,
    /// @brief The technique of ATT&CK, content version 20.2.
    pub attack: &'static str,
    /// @brief The result of the last recorded run.
    pub recorded: Verdict,
    /// @brief What it would take to close the gap, if there is one.
    pub note: &'static str,
}

/// @brief Makes a row.
///
/// @param name See [`Row::name`].
///
/// @param technique See [`Row::technique`].
///
/// @param attack See [`Row::attack`].
///
/// @param recorded See [`Row::recorded`].
///
/// @param note See [`Row::note`].
///
/// @return The row.
const fn row(
    name: &'static str,
    technique: &'static str,
    attack: &'static str,
    recorded: Verdict,
    note: &'static str,
) -> Row {
    Row {
        name,
        technique,
        attack,
        recorded,
        note,
    }
}

/// @brief Every technique.
#[rustfmt::skip]
pub const ROWS: [Row; 35] = [
    row("sleep", "Sleep, and see whether the clocks advanced", TIME, Unnoticed, ""),
    row("slow", "Time a loop with `rdtsc`", TIME, Unnoticed, ""),
    row("clocks", "Compare the clocks, the date and the time since the start", TIME, Unnoticed, ""),
    row("steady", "Time the same thing 1,000,000 times with `rdtsc`", TIME, Noticed,
        "A model of the noise of a processor, made from the seed. Whoever knows the model finds it"),
    row("cheap-call", "Time a system call with `rdtsc`", TIME, Noticed,
        "A cost for each kind of instruction and for the kernel. Cheap for this program, and the next one measures a cache miss"),
    row("frequency", "Compare `rdtsc` with the clock", TIME, Noticed,
        "Another unit for the counter, such as the 2 GHz of the processor that is announced. It changes every report, and ADR 0022"),
    row("patience", "Compute 3,000 million instructions first", TIME, Stopped,
        "`--max-instructions` and `--timeout` are the answer: it is a limit and not an error, and the report says so"),
    row("hypervisor", "The bit and the name of the hypervisor in `cpuid`", SYSTEM, Unnoticed, ""),
    row("brand", "The vendor and the name in `cpuid`", SYSTEM, Unnoticed, ""),
    row("features", "Compare `AT_HWCAP` with `cpuid`", SYSTEM, Unnoticed, ""),
    row("old-processor", "Ask `cpuid` for AVX", SYSTEM, Noticed,
        "AVX and everything between SSE3 and it, a few hundred instructions. ADR 0021 says why an old processor is announced"),
    row("x87", "Compute with x87", SYSTEM, Stopped,
        "The whole unit, with its 80-bit numbers. ADR 0001 leaves it out of 1.0"),
    row("undefined", "What `bsf` and `bsr` do with zero", SYSTEM, Unnoticed, ""),
    row("modified", "Change the next instruction, in one page and across two", SYSTEM, Unnoticed, ""),
    row("int80", "A system call with `int 0x80`", SYSTEM, Stopped,
        "The table of system calls of 32 bits, with their structures. It is a second kernel interface"),
    row("vdso", "Look for the vDSO", SYSTEM, Noticed,
        "An own ELF image with its functions, mapped at the hole that is reserved for it"),
    row("common-calls", "Make system calls that need nothing", SYSTEM, Noticed,
        "Each call is small and there is always one more. They are added when a program needs them"),
    row("proc", "Open `/proc/self/maps`, `/proc/cpuinfo` and `/proc/version`", SYSTEM, Noticed,
        "Files made when they are opened, `maps` from the memory of that moment. They have to agree with `cpuid` and `uname`"),
    row("own-file", "Compare its own file with its memory", SYSTEM, Unnoticed, ""),
    row("loopback", "Connect to a closed port of the same machine", SYSTEM, Unnoticed, ""),
    row("layout", "Where the stack, the heap and `mmap` are", SYSTEM, Unnoticed, ""),
    row("environment", "Its name, its variables and its parent", SYSTEM, Unnoticed, ""),
    row("constants", "The fixed numbers of tailjump: process, parent and machine name", SYSTEM, Noticed,
        "Options for them, or values made from the seed. Any default can be recognized by who reads the source"),
    row("random", "The bytes of `AT_RANDOM` with the usual seed", SYSTEM, Noticed,
        "Nothing to write: `--seed` gives other bytes. The default is fixed so that reports can be compared"),
    row("resources", "Count the processors and the memory", SYSTEM, Noticed,
        "`sched_getaffinity` and `sysinfo`, with the numbers of a machine that has to be invented"),
    row("randomization", "See whether the addresses are random", DEBUGGER, Noticed,
        "Addresses made from the seed. ADR 0012 keeps them fixed, to compare them with the kernel and between runs"),
    row("trace-me", "`ptrace(PTRACE_TRACEME)`", DEBUGGER, Unnoticed, ""),
    row("tracer-pid", "`TracerPid` in `/proc/self/status`", DEBUGGER, Unnoticed, ""),
    row("breakpoints", "Look for `int3` and changes in its own code", DEBUGGER, Unnoticed, ""),
    row("trap", "Handle the `SIGTRAP` of `int3`", DEBUGGER, Stopped,
        "Signals that are delivered: a frame in the stack, `rt_sigreturn` and masks. The next three rows need the same"),
    row("single-step", "Set the trap flag and handle `SIGTRAP`", DEBUGGER, Stopped,
        "`pushfq` and `popfq`, the trap flag in the processor, and signals"),
    row("fault", "Go on after a `SIGSEGV`", NONE, Stopped, "Signals"),
    row("child", "Work in another process", NONE, Noticed,
        "More than one process, with their memory and their order. Out of 1.0"),
    row("thread", "Work in another thread", NONE, Noticed,
        "A scheduler and `futex`. Out of 1.0"),
    row("memfd", "Execute code that was written to a file in memory", PACKING, Unnoticed, ""),
];
