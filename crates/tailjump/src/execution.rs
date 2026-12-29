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
use tailjump_core::exec::Exception;
use tailjump_core::machine::{Budget, Exhausted, Exit, Machine};
use tailjump_core::mem::{AddressSpace, Limit, Limits};
use tailjump_decode_iced::IcedDecoder;
use tailjump_elf::parse;
use tailjump_linux::binfmt::{Image, Launch, Layout, LoadError, StackError};
use tailjump_linux::description;
use tailjump_linux::exec::{ExecError, Program, Started, exec};
use tailjump_linux::files;
use tailjump_linux::library::exec_library;
use tailjump_linux::process::{Call, Process, Stream, UnknownCalls};
use tailjump_linux::random::Random;
use tailjump_linux::raw::{Raw, RawError, exec_raw};
use tailjump_linux::signal::Signal;
use tailjump_linux::syscalls::{self, End};
use tailjump_trace::{Branches, Detail, Everything, Level, Quiet};

use crate::behaviour::SystemCalls;
use crate::disassembly::{Encoding, SEGMENT_ROOM};
use crate::finding::Hex;
use crate::linker;
use crate::observing::{CoverageSummary, Mappings, Observation, TraceSummary, Watch, Watched};
use crate::rejected::Rejected;
use crate::text::FileText;

/// @brief Instructions between two looks at the clock: a few hundredths of a
/// second.
pub(crate) const SLICE: NonZeroU64 = NonZeroU64::MIN.saturating_add((1 << 18) - 1);

/// @brief The path that a program sees as its own if nobody gives another one.
const PROGRAM_PATH: &[u8] = b"/home/user/program";

/// @brief The environment of a program if nobody gives another one.
const ENVIRONMENT: [&[u8]; 7] = [
    b"SHELL=/bin/sh",
    b"PWD=/home/user",
    b"LOGNAME=user",
    b"HOME=/home/user",
    b"LANG=C.UTF-8",
    b"USER=user",
    b"PATH=/usr/local/bin:/usr/bin:/bin",
];

/// @brief The most descriptors that a process can have open. Each one can be an
/// object of its own.
const DESCRIPTORS: usize = 1024;

/// @brief What a run can take, and what the program receives.
///
/// The defaults are for a file that nobody trusts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOptions {
    /// @brief The path that the program sees as its own, for example in
    /// `/proc/self/exe`. `/home/user/program` by default. Nothing opens it: the
    /// program can read it, so it should not be the one of the analyst.
    pub program_path: Vec<u8>,
    /// @brief The name of the program, its argument 0. It is the path by default.
    pub program_name: Option<Vec<u8>>,
    /// @brief The arguments of the program, after its name.
    pub arguments: Vec<Vec<u8>>,
    /// @brief The environment, `NAME=VALUE` in each string. By default it is a
    /// small one that says nothing about this machine.
    pub environment: Vec<Vec<u8>>,
    /// @brief Path and contents of each file that the program can open, besides
    /// itself. It can read them and not write them. There is none by default,
    /// and no other file exists for the program.
    pub files: Vec<(Vec<u8>, Vec<u8>)>,
    /// @brief Where the random bytes that the program receives come from: those
    /// at `AT_RANDOM` and those of `getrandom`. The same seed gives the same
    /// ones. 0 by default.
    pub seed: u64,
    /// @brief The most instructions that are executed. Each iteration of a
    /// repeated string instruction is one. 500 million by default.
    pub max_instructions: u64,
    /// @brief The most time that the run takes. A minute by default.
    pub timeout: Duration,
    /// @brief The most bytes that the program can write to its outputs. 1 MiB by
    /// default.
    pub max_output: usize,
    /// @brief The most bytes of memory that the program can fill, apart from
    /// those of the files. 256 MiB by default.
    pub max_memory: usize,
    /// @brief Whether a system call that the emulator does not have ends the
    /// run. By default it returns `ENOSYS` to the program.
    pub strict_syscalls: bool,
    /// @brief Where to put the file if it is bare code and not an executable.
    /// By default it has to be an ELF file.
    pub raw: Option<RawCode>,
}

/// @brief Where bare code goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RawCode {
    /// @brief Address of its first byte, a multiple of 4096.
    pub base: u64,
    /// @brief Distance from there to the first instruction.
    pub entry: u64,
}

impl Default for RawCode {
    /// @brief The code at 0x400000, where most programs that are not position
    /// independent have theirs, from its first byte.
    ///
    /// @return The place.
    fn default() -> Self {
        Self {
            base: 0x40_0000,
            entry: 0,
        }
    }
}

impl RunOptions {
    /// @brief Names the format that the file has to have.
    ///
    /// @return `raw` or `elf64`.
    pub(crate) const fn format(&self) -> &'static str {
        if self.raw.is_some() { "raw" } else { "elf64" }
    }
}

impl Default for RunOptions {
    /// @brief The defaults of each field.
    ///
    /// @return The options.
    fn default() -> Self {
        Self {
            program_path: PROGRAM_PATH.to_vec(),
            program_name: None,
            arguments: Vec::new(),
            environment: ENVIRONMENT.map(<[u8]>::to_vec).to_vec(),
            files: Vec::new(),
            seed: 0,
            max_instructions: 500_000_000,
            timeout: Duration::from_secs(60),
            max_output: 1 << 20,
            max_memory: 256 << 20,
            strict_syscalls: false,
            raw: None,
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
    /// @brief Executable format: `elf64`, or `raw` for bare code.
    pub format: &'static str,
    /// @brief Operating system of the program.
    pub os: &'static str,
    /// @brief Processor of the program.
    pub arch: &'static str,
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
    /// @brief The files that the program asked for and do not exist for it.
    pub missing_files: MissingFiles,
    /// @brief The system calls that the program made, with what their arguments
    /// mean, whether the emulator has them or not.
    pub system_calls: SystemCalls,
    /// @brief The trace, if there is one.
    pub trace: Option<TraceSummary>,
    /// @brief Why the trace was not written to its end.
    #[serde(skip)]
    pub trace_error: Option<String>,
    /// @brief The code that was executed, if it was asked for.
    pub coverage: Option<CoverageSummary>,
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
    /// @brief The program asked for another one to take its place, with
    /// `execve`. The emulator does not run it, so this is all that the program
    /// does by itself.
    Executed {
        /// @brief The path of the other program.
        path: FileText,
        /// @brief Its arguments, its name first. They are the first 32.
        arguments: Vec<FileText>,
        /// @brief Whether something is missing: there are more arguments, or one is
        /// longer than 256 bytes, or the path is longer than 512.
        truncated: bool,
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
        /// @brief Value of RIP: the address of the instruction, which was not
        /// executed, or for a breakpoint that of the next one.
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
    /// @brief Nothing new happened for a long time after the last candidate, so
    /// the analysis ended. The program had not. Only
    /// [`unpack()`](crate::unpack()) ends like this.
    Settled,
    /// @brief A dynamic linker takes over, so the analysis ended: a program was
    /// about to start the one of the original program, or a library returned to
    /// the one that called it. Only [`unpack()`](crate::unpack()) ends like this.
    HandedOff,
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
    /// @brief The number of pieces in which the memory can be divided, which has
    /// no option.
    Mappings,
    /// @brief `shadow_bytes`, of the limits of an analysis: the memory that
    /// says who wrote each byte.
    Tracking,
    /// @brief `layers`, of the limits of an analysis.
    Layers,
    /// @brief The number of candidates that an analysis can count.
    Candidates,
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

/// @brief The files that a program asked for and do not exist for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct MissingFiles {
    /// @brief How many times it asked for one.
    pub total: u64,
    /// @brief The first 256 paths, as the program wrote them.
    pub first: Vec<FileText>,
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
    /// @brief A path of [`RunOptions::files`] is empty or too long.
    GivenFile {
        /// @brief The path.
        path: FileText,
    },
    /// @brief The place of the bare code is not valid.
    RawCode {
        /// @brief Why.
        reason: String,
    },
    /// @brief It has to start as a library, and does not say where its
    /// initialization is. A linker would run nothing of it, or only what
    /// `DT_INIT_ARRAY` names, which the emulator does not do.
    NoInitialization,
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
            Self::GivenFile { path } => {
                write!(f, "the path of a file for the program is not valid: {path}")
            }
            Self::RawCode { reason } => f.write_str(reason),
            Self::NoInitialization => {
                f.write_str("it has no DT_INIT, which is where a library starts")
            }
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
    /// @return `refused`, `killed_while_loading`, `limit`, `arguments`,
    /// `raw_code`, `interpreter` or `no_initialization`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Refused(_) => "refused",
            Self::Failed(LoadError::Limit(_)) | Self::Stack(StackError::Limit(_)) => "limit",
            Self::Stack(StackError::TooLong | StackError::Nul) | Self::GivenFile { .. } => {
                "arguments"
            }
            Self::RawCode { .. } => "raw_code",
            Self::Failed(_) | Self::Stack(_) => "killed_while_loading",
            Self::Interpreter { .. } => "interpreter",
            Self::NoInitialization => "no_initialization",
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
        Exception::Breakpoint => "breakpoint",
        Exception::InvalidOpcode => "invalid_opcode",
        Exception::StackFault { .. } => "stack_fault",
        Exception::PageFault(_) => "page_fault",
        Exception::FloatingPoint => "floating_point",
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
            address: Hex(call.instruction()),
            number: call.number,
            name: syscalls::name(call.number),
            arguments: call.arguments.map(Hex),
        }
    }
}

/// @brief A program that is in memory and has not ended.
pub(crate) struct Emulation {
    /// @brief The processor and the memory.
    pub machine: Machine<IcedDecoder>,
    /// @brief What the simulated kernel knows about it.
    pub process: Process,
    /// @brief Where the program is.
    pub image: Image,
    /// @brief Where the initialization returns, if it is a library.
    pub linker: Option<u64>,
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
    pub fn load(file: &[u8], options: &RunOptions) -> Result<Self, NoRun> {
        Self::load_as(file, options, false)
    }

    /// @brief Puts a program or a library in memory.
    ///
    /// @param file Contents of the whole file.
    ///
    /// @param options What it can take.
    ///
    /// @param library Whether to call its initialization, as a dynamic linker
    /// does. Bare code is never a library.
    ///
    /// @return It, before its first instruction.
    ///
    /// @retval `Err(NoRun)` It cannot start.
    pub fn load_as(file: &[u8], options: &RunOptions, library: bool) -> Result<Self, NoRun> {
        let given = options.files.iter().map(|(_, content)| content.len());
        let pages = given
            .chain([file.len(), options.max_memory])
            .fold(0_usize, |sum, size| sum.saturating_add(size.div_ceil(4096)));
        let name = options.program_name.as_ref();
        let name = name.unwrap_or(&options.program_path).clone();
        let mut arguments = vec![name];
        arguments.extend_from_slice(&options.arguments);
        let mut random = Random::new(options.seed);
        let launch = Launch {
            path: &options.program_path,
            arguments: &arguments,
            environment: &options.environment,
            random: random.block(),
        };
        let limits = Limits {
            pages,
            mapping_size: u64::MAX,
            mappings: SEGMENT_ROOM,
            // What counts is the pages that are written.
            object_size: u64::MAX,
            objects: DESCRIPTORS
                .saturating_add(options.files.len())
                .saturating_add(1),
        };
        let mut linker = None;
        let started = if let Some(RawCode { base, entry }) = options.raw {
            exec_raw(&Raw {
                code: file,
                base,
                entry,
                launch,
                files: &options.files,
                layout: Layout::default(),
                limits,
                output_limit: options.max_output,
            })
        } else {
            let elf = parse(file).map_err(|refusal| NoRun::Refused(refusal.into()))?;
            let program = Program {
                file,
                elf: &elf,
                launch,
                files: &options.files,
                layout: Layout::default(),
                limits,
                output_limit: options.max_output,
            };
            let started = if library {
                exec_library(&program).map(|library| {
                    linker = Some(library.linker);
                    library.started
                })
            } else {
                exec(&program)
            };
            started.map_err(RawError::Exec)
        };
        let Started {
            cpu,
            space,
            process,
            image,
        } = started.map_err(|error| match error {
            RawError::Exec(error) => no_run(error, options),
            error => NoRun::RawCode {
                reason: error.to_string(),
            },
        })?;
        Ok(Self {
            machine: Machine::new(cpu, space, IcedDecoder),
            process: process
                .with_random(random)
                .with_strict_calls(options.strict_syscalls),
            image,
            linker,
        })
    }

    /// @brief Puts something where the program looks for a dynamic linker, for
    /// an analysis that ends when it starts.
    ///
    /// @return The same program.
    pub fn with_stand_in(mut self) -> Self {
        let files = self.process.files().clone();
        let files = linker::with_stand_in(self.machine.space_mut(), files);
        self.process = self.process.with_files(files);
        self
    }

    /// @brief Runs to the end.
    ///
    /// @param options What the program can take.
    ///
    /// @param watch Who watches it.
    ///
    /// @return How it ended.
    fn run<L: Level>(&mut self, options: &RunOptions, watch: &mut Watch<'_, L>) -> Outcome {
        let start = Instant::now();
        let mut budget = Budget {
            instructions: options.max_instructions,
            slice: SLICE,
        };
        let mut looks: u32 = 0;
        loop {
            match self.machine.run(&mut budget, watch) {
                Exit::Syscall => {
                    let (cpu, space) = self.machine.parts_mut();
                    watch.before_call(cpu, space);
                    let mut maps = Mappings::default();
                    let answer = syscalls::dispatch_with(cpu, space, &mut self.process, &mut maps);
                    watch.after_call(cpu, &maps, answer.is_break());
                    if let ControlFlow::Break(end) = answer {
                        return ended(end, space);
                    }
                }
                Exit::Slice => {}
                // Nothing here handles a signal, so the program does not go on.
                Exit::Exception(exception) => return killed(&exception, &self.machine),
                Exit::Unsupported { length, mnemonic } => {
                    return unsupported(&self.machine, length, mnemonic);
                }
                Exit::Limit(exhausted) => {
                    let limit = exhausted.into();
                    return Outcome::Limit { limit };
                }
                Exit::Hook(_) => {
                    watch.look(self.machine.cpu(), self.machine.space());
                    // Looking at the clock takes longer than the instruction.
                    looks = looks.wrapping_add(1);
                    if !looks.is_multiple_of(4096) {
                        continue;
                    }
                }
            }
            // A slice starts again after each system call, so a program that
            // makes many would never reach the end of one.
            if start.elapsed() >= options.timeout {
                let limit = RunLimit::Time;
                return Outcome::Limit { limit };
            }
        }
    }
}

/// @brief Describes an exception that nothing handles.
///
/// @param exception The exception.
///
/// @param machine The program.
///
/// @return The outcome.
pub(crate) fn killed(exception: &Exception, machine: &Machine<IcedDecoder>) -> Outcome {
    Outcome::Killed {
        signal: Signal::of(exception).to_string(),
        exception: exception_name(exception),
        message: exception.to_string(),
        address: Hex(machine.cpu().rip()),
    }
}

/// @brief Describes the instruction at RIP, which the emulator does not have.
///
/// @param machine The program.
///
/// @param length Its size.
///
/// @param mnemonic Its name.
///
/// @return The outcome.
pub(crate) fn unsupported(machine: &Machine<IcedDecoder>, length: u8, mnemonic: String) -> Outcome {
    let address = machine.cpu().rip();
    let mut bytes = vec![0; length.into()];
    // It was just read from there.
    if machine.space().peek(address, &mut bytes).is_err() {
        bytes.clear();
    }
    Outcome::UnsupportedInstruction {
        address: Hex(address),
        bytes: Encoding::new(bytes),
        mnemonic,
    }
}

impl From<Exhausted> for RunLimit {
    /// @brief Turns a limit of the machine into the one that the user knows.
    ///
    /// @param exhausted The limit.
    ///
    /// @return The one of the run.
    fn from(exhausted: Exhausted) -> Self {
        match exhausted {
            Exhausted::Instructions => Self::Instructions,
            Exhausted::Memory(limit) => memory_limit(limit),
        }
    }
}

impl From<&UnknownCalls> for UnknownSystemCalls {
    /// @brief Describes the calls.
    ///
    /// @param calls The calls.
    ///
    /// @return The description.
    fn from(calls: &UnknownCalls) -> Self {
        Self {
            total: calls.total(),
            first: calls.first().iter().map(|call| (*call).into()).collect(),
        }
    }
}

impl From<&files::MissingFiles> for MissingFiles {
    /// @brief Describes the paths.
    ///
    /// @param missing The paths.
    ///
    /// @return The description.
    fn from(missing: &files::MissingFiles) -> Self {
        Self {
            total: missing.total(),
            first: missing.first().iter().map(|it| FileText::new(it)).collect(),
        }
    }
}

/// @brief Turns a limit of the memory into one of the run.
///
/// @param limit The limit.
///
/// @return The one that the user knows.
const fn memory_limit(limit: Limit) -> RunLimit {
    match limit {
        Limit::Mappings | Limit::Objects => RunLimit::Mappings,
        _ => RunLimit::Memory,
    }
}

/// @brief Turns the reason of the simulated kernel into the one of the report.
///
/// @param error Why the program did not start.
///
/// @param options What was given to it.
///
/// @return The reason.
fn no_run(error: ExecError, options: &RunOptions) -> NoRun {
    match error {
        ExecError::Load(error) => NoRun::Failed(error),
        ExecError::Stack(error) => NoRun::Stack(error),
        ExecError::Limit(limit) => NoRun::Failed(LoadError::Limit(limit)),
        ExecError::Interpreter(path) => NoRun::Interpreter {
            path: FileText::new(&path),
        },
        ExecError::Path(index) => NoRun::GivenFile {
            path: FileText::new(options.files.get(index).map_or(&[], |(path, _)| path)),
        },
        ExecError::NoInitialization => NoRun::NoInitialization,
        // The enum is open, and this version has no other one.
        _ => NoRun::Failed(LoadError::NoFreeRange { size: 0 }),
    }
}

/// @brief Turns the end that a system call decided into the outcome.
///
/// @param end The end.
///
/// @param space The memory of the program.
///
/// @return The outcome.
pub(crate) fn ended(end: End, space: &AddressSpace) -> Outcome {
    match end {
        End::Executed(call) => {
            let asked = description::execution(&call, space);
            let cut = |text: &description::Text| text.more;
            Outcome::Executed {
                truncated: asked.more || asked.path.more || asked.arguments.iter().any(cut),
                path: FileText::new(&asked.path.bytes),
                arguments: asked
                    .arguments
                    .iter()
                    .map(|argument| FileText::new(&argument.bytes))
                    .collect(),
            }
        }
        End::Exit { code } => Outcome::Exited { code },
        End::Unknown(call) => Outcome::UnsupportedSystemCall(call.into()),
        End::Memory(limit) => Outcome::Limit {
            limit: memory_limit(limit),
        },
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
    run_with(file, options, Observation::default())
}

/// @brief Runs a program inside the emulator as [`run()`] does, and writes its
/// trace or collects its coverage.
///
/// ```
/// use tailjump::{Detail, Observation, RawCode, RunOptions, TraceOptions, run_with};
///
/// // mov eax, 60; syscall
/// let code = b"\xb8\x3c\0\0\0\x0f\x05";
/// let options = RunOptions { raw: Some(RawCode::default()), ..RunOptions::default() };
/// let mut trace = Vec::new();
/// let observation = Observation {
///     trace: Some(TraceOptions {
///         output: &mut trace,
///         detail: Detail::Blocks,
///         max_bytes: 1 << 20,
///     }),
///     coverage: true,
///     ..Observation::default()
/// };
///
/// let result = run_with(code, &options, observation)?;
/// assert_eq!(result.system_calls.calls[0].to_string(), "exit(status=0)");
/// assert_eq!(result.coverage.map(|coverage| coverage.blocks), Some(1));
/// assert!(trace.starts_with(b"{\"type\":\"start\",\"schema\":\"tailjump.trace/1\""));
/// # Ok::<(), tailjump::NoRun>(())
/// ```
///
/// @param file Contents of the whole file.
///
/// @param options What the program can take and what it receives.
///
/// @param observation What to write down.
///
/// @return What happened. If the trace could not be written, the run goes on
/// and [`Run::trace_error`] says why.
///
/// @retval `Err(NoRun)` The program cannot start. Nothing was written.
pub fn run_with(
    file: &[u8],
    options: &RunOptions,
    observation: Observation<'_>,
) -> Result<Run, NoRun> {
    let emulation = Emulation::load(file, options)?;
    let instructions = observation
        .trace
        .as_ref()
        .is_some_and(|trace| trace.detail == Detail::Instructions);
    let blocks = observation
        .trace
        .as_ref()
        .is_some_and(|trace| trace.detail == Detail::Blocks);
    // Each level is a machine of its own, without code for what is not wanted.
    Ok(if instructions {
        watched::<Everything>(file, emulation, options, observation)
    } else if blocks || observation.coverage {
        watched::<Branches>(file, emulation, options, observation)
    } else {
        watched::<Quiet>(file, emulation, options, observation)
    })
}

/// @brief Runs a program that is in memory, and makes the report.
///
/// @param file Contents of the whole file.
///
/// @param emulation The program.
///
/// @param options What it can take.
///
/// @param observation What to write down.
///
/// @return What happened.
fn watched<L: Level>(
    file: &[u8],
    mut emulation: Emulation,
    options: &RunOptions,
    observation: Observation<'_>,
) -> Run {
    let mut watch = Watch::<L>::new(file, &emulation, options, observation);
    let outcome = emulation.run(options, &mut watch);
    let Emulation {
        machine, process, ..
    } = emulation;
    let timed = Outcome::Limit {
        limit: RunLimit::Time,
    };
    let instructions = (outcome != timed).then_some(machine.executed());
    let Watched {
        calls,
        trace,
        coverage,
    } = watch.finish(machine.cpu(), &outcome, instructions);
    let (trace, trace_error) = split(trace);
    Run {
        schema: "tailjump.run/1",
        format: options.format(),
        os: "linux",
        arch: "x86-64",
        instructions,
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
        unknown_system_calls: process.unknown_calls().into(),
        missing_files: process.files().missing().into(),
        system_calls: calls,
        trace,
        trace_error,
        coverage: coverage.map(Into::into),
    }
}

/// @brief Separates a trace that was written from the reason why one was not.
///
/// @param trace What the writer says, if there was one.
///
/// @return The description, or the reason.
pub(crate) fn split(
    trace: Option<Result<TraceSummary, std::io::Error>>,
) -> (Option<TraceSummary>, Option<String>) {
    match trace {
        None => (None, None),
        Some(Ok(trace)) => (Some(trace), None),
        Some(Err(error)) => (None, Some(error.to_string())),
    }
}
