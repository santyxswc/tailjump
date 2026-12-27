/*
 * @file execution.rs
 * @brief Runs a program inside the emulator until it ends or something stops it.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Runs a program inside the emulator until it ends or something stops it.

use std::error::Error;
use std::fmt;
use std::num::NonZeroU64;
use std::ops::ControlFlow;
use std::time::{Duration, Instant};

use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};
use tailjump_core::cpu::Cpu;
use tailjump_core::exec::Exception;
use tailjump_core::inst::Gpr;
use tailjump_core::machine::{Budget, Exhausted, Exit, Machine};
use tailjump_core::mem::{AddressSpace, Limits};
use tailjump_decode_iced::IcedDecoder;
use tailjump_elf::parse;
use tailjump_linux::binfmt::{self, Launch, Layout, LoadError, StackError, fill_stack, map_stack};
use tailjump_linux::process::{Call, Process, Stream};
use tailjump_linux::signal::Signal;
use tailjump_linux::syscalls::{self, End};

use crate::disassembly::{Encoding, SEGMENT_ROOM};
use crate::finding::Hex;
use crate::rejected::Rejected;
use crate::text::FileText;

/// @brief Instructions between two looks at the clock: a few hundredths of a
/// second.
const SLICE: NonZeroU64 = NonZeroU64::MIN.saturating_add((1 << 18) - 1);

/// @brief The bytes at `AT_RANDOM`. They are always the same, so that a program
/// that uses them does the same every time.
const RANDOM: [u8; 16] = *b"tailjump AT_RAND";

/// @brief What a run can take, and what the program receives.
///
/// The defaults are for a file that nobody trusts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOptions {
    /// @brief The arguments of the program. The first one is its name, and is
    /// also what it finds as its path. The program can read all of them.
    pub arguments: Vec<Vec<u8>>,
    /// @brief The most instructions that are executed. Each iteration of a
    /// repeated string instruction is one. 500 million by default.
    pub max_instructions: u64,
    /// @brief The most time that the run takes. A minute by default.
    pub timeout: Duration,
    /// @brief The most bytes that the program can write to its outputs. 1 MiB by
    /// default.
    pub max_output: usize,
    /// @brief The most bytes of memory that the program can fill, apart from
    /// those of its file. 256 MiB by default.
    pub max_memory: usize,
    /// @brief Whether a system call that the emulator does not have ends the
    /// run. By default it returns `ENOSYS` to the program.
    pub strict_syscalls: bool,
}

impl Default for RunOptions {
    /// @brief The defaults of each field, and a program called `sample`.
    ///
    /// @return The options.
    fn default() -> Self {
        Self {
            arguments: vec![b"sample".to_vec()],
            max_instructions: 500_000_000,
            timeout: Duration::from_secs(60),
            max_output: 1 << 20,
            max_memory: 256 << 20,
            strict_syscalls: false,
        }
    }
}

/// @brief What happened in a run.
///
/// It serializes to the report with the schema `tailjump.run/1`. Two runs of
/// one file with the same options give the same report, unless the time ended
/// one of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Run {
    /// @brief Name and version of the report: `tailjump.run/1`.
    pub schema: &'static str,
    /// @brief How it ended.
    pub outcome: Outcome,
    /// @brief Instructions executed. `None` if the time ended the run, because
    /// the number would be another one each time.
    pub instructions: Option<u64>,
    /// @brief What the program wrote, in order. Two pieces in a row are of
    /// different streams.
    pub output: Vec<Piece>,
    /// @brief The system calls that the emulator does not have.
    pub unknown_system_calls: UnknownSystemCalls,
}

/// @brief How a run ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum Outcome {
    /// @brief The program ended by itself.
    Exited {
        /// @brief Its exit code.
        code: u8,
    },
    /// @brief The processor raised an exception, and Linux would kill the
    /// program.
    Killed {
        /// @brief Name of the signal, such as `SIGSEGV`.
        signal: String,
        /// @brief Name of the exception, such as `page_fault`.
        exception: &'static str,
        /// @brief The exception as a sentence.
        message: String,
        /// @brief Address of the instruction, which was not executed.
        address: Hex,
    },
    /// @brief The emulator does not have the instruction. Nothing is known about
    /// what the program would do.
    UnsupportedInstruction {
        /// @brief Its address.
        address: Hex,
        /// @brief Its bytes.
        bytes: Encoding,
        /// @brief Its name, without prefixes and operands.
        mnemonic: String,
    },
    /// @brief The emulator does not have the system call, and
    /// [`RunOptions::strict_syscalls`] was given.
    UnsupportedSystemCall(SystemCallRecord),
    /// @brief A limit was reached. The program had not ended.
    Limit {
        /// @brief Which one.
        limit: RunLimit,
    },
}

/// @brief The limits of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum RunLimit {
    /// @brief [`RunOptions::max_instructions`].
    Instructions,
    /// @brief [`RunOptions::timeout`].
    Time,
    /// @brief [`RunOptions::max_output`].
    Output,
    /// @brief [`RunOptions::max_memory`].
    Memory,
}

/// @brief Something that the program wrote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Piece {
    /// @brief `stdout` or `stderr`.
    pub stream: &'static str,
    /// @brief The bytes. They are escaped in the report without losing any.
    pub data: FileText,
}

/// @brief A system call that the emulator does not have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct SystemCallRecord {
    /// @brief Address of the instruction.
    pub address: Hex,
    /// @brief The number.
    pub number: u32,
    /// @brief The name in Linux, or `None` if Linux does not have it either.
    pub name: Option<&'static str>,
    /// @brief The six registers that can have arguments. Most calls use fewer,
    /// and then the rest mean nothing.
    pub arguments: [Hex; 6],
}

/// @brief The system calls that the emulator does not have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct UnknownSystemCalls {
    /// @brief How many the program made.
    pub total: u64,
    /// @brief The first 256.
    pub first: Vec<SystemCallRecord>,
}

/// @brief Why a program did not start.
///
/// It serializes to a report with the schema `tailjump.error/1`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum NoRun {
    /// @brief The kernel would refuse to execute the file.
    Refused(Rejected),
    /// @brief The file was not mapped. [`LoadError::is_kill`] tells whether the
    /// kernel would kill the process.
    Failed(LoadError),
    /// @brief The stack was not made.
    Stack(StackError),
    /// @brief The program is dynamically linked. It starts in its interpreter,
    /// which the emulator does not load.
    Interpreter {
        /// @brief Path of the interpreter.
        path: FileText,
    },
}

impl fmt::Display for NoRun {
    /// @brief Writes a sentence that explains the error.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(rejected) => rejected.fmt(f),
            Self::Failed(error) => error.fmt(f),
            Self::Stack(error) => error.fmt(f),
            Self::Interpreter { path } => write!(
                f,
                "it is dynamically linked, and the emulator does not load its interpreter {path}"
            ),
        }
    }
}

impl Error for NoRun {}

impl From<LoadError> for NoRun {
    /// @brief Wraps an error of the loader.
    ///
    /// @param error The error.
    ///
    /// @return The reason.
    fn from(error: LoadError) -> Self {
        Self::Failed(error)
    }
}

impl From<StackError> for NoRun {
    /// @brief Wraps an error about the stack.
    ///
    /// @param error The error.
    ///
    /// @return The reason.
    fn from(error: StackError) -> Self {
        Self::Stack(error)
    }
}

impl NoRun {
    /// @brief Gives the name of the reason in the report.
    ///
    /// @return `refused`, `killed_while_loading`, `limit`, `arguments` or
    /// `interpreter`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Refused(_) => "refused",
            Self::Failed(LoadError::Limit(_)) | Self::Stack(StackError::Limit(_)) => "limit",
            Self::Stack(StackError::TooLong | StackError::Nul) => "arguments",
            Self::Failed(_) | Self::Stack(_) => "killed_while_loading",
            Self::Interpreter { .. } => "interpreter",
        }
    }
}

impl Serialize for NoRun {
    /// @brief Serializes the error report. Only a refusal has an `errno`.
    ///
    /// @param serializer Destination.
    ///
    /// @return What the serializer returns.
    ///
    /// @retval `Err(S::Error)` The serializer failed.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if let Self::Refused(rejected) = self {
            return rejected.serialize(serializer);
        }
        let mut report = serializer.serialize_struct("NoRun", 3)?;
        report.serialize_field("schema", "tailjump.error/1")?;
        report.serialize_field("kind", self.kind())?;
        report.serialize_field("message", &self.to_string())?;
        report.end()
    }
}

/// @brief Gives the name of an exception in the report.
///
/// @param exception The exception.
///
/// @return The name.
const fn exception_name(exception: &Exception) -> &'static str {
    match exception {
        Exception::DivideError => "divide_error",
        Exception::InvalidOpcode => "invalid_opcode",
        Exception::StackFault { .. } => "stack_fault",
        Exception::PageFault(_) => "page_fault",
        // The enum is open, and this version has no other one.
        _ => "general_protection",
    }
}

impl From<Call> for SystemCallRecord {
    /// @brief Describes a system call.
    ///
    /// @param call The call.
    ///
    /// @return The description.
    fn from(call: Call) -> Self {
        Self {
            // The instruction has two bytes.
            address: Hex(call.next.wrapping_sub(2)),
            number: call.number,
            name: syscalls::name(call.number),
            arguments: call.arguments.map(Hex),
        }
    }
}

/// @brief A program that is in memory and has not ended.
struct Emulation {
    /// @brief The processor and the memory.
    machine: Machine<IcedDecoder>,
    /// @brief What the simulated kernel knows about it.
    process: Process,
}

impl Emulation {
    /// @brief Puts a program in memory.
    ///
    /// @param file Contents of the whole file.
    ///
    /// @param options What it can take.
    ///
    /// @return The program, before its first instruction.
    ///
    /// @retval `Err(NoRun)` It cannot start.
    fn load(file: &[u8], options: &RunOptions) -> Result<Self, NoRun> {
        let elf = parse(file).map_err(|refusal| NoRun::Refused(refusal.into()))?;
        let layout = Layout::default();
        let limits = Limits {
            pages: file
                .len()
                .div_ceil(4096)
                .saturating_add(options.max_memory.div_ceil(4096)),
            mapping_size: u64::MAX,
            mappings: SEGMENT_ROOM,
            object_size: u64::try_from(file.len()).unwrap_or(u64::MAX),
            objects: 1,
        };
        // The default layout has usable addresses.
        let bounds = layout.bounds().ok_or(LoadError::NoFreeRange { size: 0 })?;
        let mut space = AddressSpace::new(bounds, limits);
        map_stack(&mut space, &layout)?;
        let image = binfmt::load(file, &elf, &mut space, &layout)?;
        if let Some(path) = &image.interpreter {
            let path = FileText::new(path);
            return Err(NoRun::Interpreter { path });
        }
        let launch = Launch {
            path: options.arguments.first().map_or(&[], Vec::as_slice),
            arguments: &options.arguments,
            random: RANDOM,
        };
        let stack = fill_stack(&mut space, &layout, &elf, &image, &launch)?;

        let mut cpu = Cpu::new();
        cpu.set_rip(image.entry);
        cpu.set_gpr(Gpr::Rsp, stack);
        Ok(Self {
            machine: Machine::new(cpu, space, IcedDecoder),
            process: Process::new(options.max_output).with_strict_calls(options.strict_syscalls),
        })
    }

    /// @brief Runs to the end.
    ///
    /// @param options What the program can take.
    ///
    /// @return How it ended.
    fn run(&mut self, options: &RunOptions) -> Outcome {
        let start = Instant::now();
        let mut budget = Budget {
            instructions: options.max_instructions,
            slice: SLICE,
        };
        loop {
            match self.machine.run(&mut budget, &mut ()) {
                Exit::Syscall => {
                    let (cpu, space) = self.machine.parts_mut();
                    let answer = syscalls::dispatch(cpu, space, &mut self.process);
                    if let ControlFlow::Break(end) = answer {
                        return ended(end);
                    }
                }
                Exit::Slice => {}
                // Nothing here handles a signal, so the program does not go on.
                Exit::Exception(exception) => {
                    return Outcome::Killed {
                        signal: Signal::of(&exception).to_string(),
                        exception: exception_name(&exception),
                        message: exception.to_string(),
                        address: Hex(self.machine.cpu().rip()),
                    };
                }
                Exit::Unsupported { length, mnemonic } => {
                    return self.unsupported(length, mnemonic);
                }
                Exit::Limit(exhausted) => {
                    let limit = match exhausted {
                        Exhausted::Instructions => RunLimit::Instructions,
                        Exhausted::Memory(_) => RunLimit::Memory,
                    };
                    return Outcome::Limit { limit };
                }
                Exit::Hook(never) => match never {},
            }
            // A slice starts again after each system call, so a program that
            // makes many would never reach the end of one.
            if start.elapsed() >= options.timeout {
                let limit = RunLimit::Time;
                return Outcome::Limit { limit };
            }
        }
    }

    /// @brief Describes the instruction at RIP, which the emulator does not have.
    ///
    /// @param length Its size.
    ///
    /// @param mnemonic Its name.
    ///
    /// @return The outcome.
    fn unsupported(&self, length: u8, mnemonic: String) -> Outcome {
        let address = self.machine.cpu().rip();
        let mut bytes = vec![0; length.into()];
        // It was just read from there.
        if self.machine.space().peek(address, &mut bytes).is_err() {
            bytes.clear();
        }
        Outcome::UnsupportedInstruction {
            address: Hex(address),
            bytes: Encoding::new(bytes),
            mnemonic,
        }
    }
}

/// @brief Turns the end that a system call decided into the outcome.
///
/// @param end The end.
///
/// @return The outcome.
fn ended(end: End) -> Outcome {
    match end {
        End::Exit { code } => Outcome::Exited { code },
        End::Unknown(call) => Outcome::UnsupportedSystemCall(call.into()),
        // The enum is open. The other end is the limit of the output.
        _ => Outcome::Limit {
            limit: RunLimit::Output,
        },
    }
}

/// @brief Runs a program inside the emulator.
///
/// The program never runs on this machine, and nothing that it does leaves the
/// emulator: what it writes is in the result.
///
/// ```
/// use tailjump::{Outcome, RunOptions, run};
/// use tailjump_elf::{Header, Segment};
///
/// // A program of one segment: headers, and exit(3).
/// let header = Header { e_entry: 0x40_0078, e_phnum: 1, ..Header::default() };
/// let code = Segment {
///     p_type: 1, p_flags: 5, p_vaddr: 0x40_0000, p_filesz: 132, p_memsz: 132,
///     ..Segment::default()
/// };
/// let program = b"\xb8\x3c\0\0\0\xbf\x03\0\0\0\x0f\x05";
/// let file = [&header.to_bytes()[..], &code.to_bytes(), program].concat();
///
/// let result = run(&file, &RunOptions::default())?;
/// assert_eq!(result.outcome, Outcome::Exited { code: 3 });
/// assert_eq!(result.instructions, Some(3));
/// # Ok::<(), tailjump::NoRun>(())
/// ```
///
/// @param file Contents of the whole file.
///
/// @param options What the program can take and what it receives.
///
/// @return What happened. A program that crashes or reaches a limit is a result
/// and not an error.
///
/// @retval `Err(NoRun)` The program cannot start.
pub fn run(file: &[u8], options: &RunOptions) -> Result<Run, NoRun> {
    let mut emulation = Emulation::load(file, options)?;
    let outcome = emulation.run(options);
    let Emulation { machine, process } = emulation;
    let timed = Outcome::Limit {
        limit: RunLimit::Time,
    };
    let unknown = process.unknown_calls();
    Ok(Run {
        schema: "tailjump.run/1",
        instructions: (outcome != timed).then_some(machine.executed()),
        outcome,
        output: process
            .output()
            .pieces()
            .map(|(stream, bytes)| Piece {
                stream: match stream {
                    Stream::Stdout => "stdout",
                    Stream::Stderr => "stderr",
                },
                data: FileText::new(bytes),
            })
            .collect(),
        unknown_system_calls: UnknownSystemCalls {
            total: unknown.total(),
            first: unknown.first().iter().map(|call| (*call).into()).collect(),
        },
    })
}
