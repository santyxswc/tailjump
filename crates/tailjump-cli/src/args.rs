/*
 * @file args.rs
 * @brief Definition of the command line arguments.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Definition of the command line arguments.
//!
//! The texts of the help are given in attributes. Without them clap would take
//! the documentation comments, tags included.

use std::ffi::OsString;
use std::num::ParseIntError;
use std::path::PathBuf;

use clap::builder::{OsStringValueParser, TypedValueParser};
use clap::{Args, Parser, Subcommand, ValueEnum};

use crate::observing::{ObservationOptions, RawOptions};
use crate::sandbox::Sandbox;

/// @brief Default of `--max-size`: 256 MiB.
const DEFAULT_MAX_SIZE: u64 = 256 << 20;

/// @brief Default of `--max-instructions` in `disasm`: ten million.
const DEFAULT_MAX_INSTRUCTIONS: u64 = 10_000_000;

/// @brief Default of `--max-instructions` in `run`: 500 million.
const DEFAULT_RUN_INSTRUCTIONS: u64 = 500_000_000;

/// @brief Default of `--lookahead`: 200 million.
const DEFAULT_LOOKAHEAD: u64 = 200_000_000;

/// @brief Default of `--timeout`: a minute.
const DEFAULT_TIMEOUT: u64 = 60;

/// @brief Default of `--max-output`: 1 MiB.
const DEFAULT_MAX_OUTPUT: usize = 1 << 20;

/// @brief The arguments of the program.
#[derive(Debug, Parser)]
#[command(
    name = "tailjump",
    version,
    about = "Inspects and unpacks hostile ELF files, and runs them inside an emulator"
)]
pub struct Arguments {
    /// @brief The command to run.
    #[command(subcommand)]
    pub command: Command,
}

/// @brief The commands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// @brief `tailjump info`.
    #[command(
        about = "Describe an ELF file: headers, what Linux would do with it, signs of packing"
    )]
    Info(InfoOptions),
    /// @brief `tailjump disasm`.
    #[command(about = "Disassemble the executable memory of an ELF file, as Linux would map it")]
    Disasm(DisasmOptions),
    /// @brief `tailjump run`.
    #[command(about = "Run a static program inside the emulator and report what it does")]
    Run(EmulationOptions),
    /// @brief `tailjump unpack`.
    #[command(
        about = "Run a packed program inside the emulator and rebuild the original as a new file"
    )]
    Unpack(UnpackArguments),
    /// @brief `tailjump support`.
    #[command(about = "List the instructions and system calls that the emulator has")]
    Support(SupportOptions),
    /// @brief `tailjump doctor`.
    #[command(about = "Say whether this machine can confine the other commands, and how")]
    Doctor(DoctorOptions),
}

/// @brief The arguments of `tailjump info`.
#[derive(Debug, Args)]
pub struct InfoOptions {
    /// @brief The file to describe.
    #[arg(value_name = "FILE", help = "File to describe")]
    pub file: PathBuf,
    /// @brief How to write the description.
    #[arg(long, value_enum, default_value_t = Format::Text, help = "Format of the output")]
    pub format: Format,
    /// @brief Largest input that is read, in bytes.
    #[arg(
        long,
        value_name = "BYTES",
        default_value_t = DEFAULT_MAX_SIZE,
        help = "Refuse to read files larger than this"
    )]
    pub max_size: u64,
    /// @brief Whether the process is confined.
    #[command(flatten)]
    pub sandbox: Sandbox,
}

/// @brief The arguments of `tailjump disasm`.
#[derive(Debug, Args)]
pub struct DisasmOptions {
    /// @brief The file to disassemble.
    #[arg(value_name = "FILE", help = "File to disassemble")]
    pub file: PathBuf,
    /// @brief How to write the listing.
    #[arg(long, value_enum, default_value_t = Format::Text, help = "Format of the output")]
    pub format: Format,
    /// @brief Whether the file is code and nothing else.
    #[arg(long, help = "The file is bare x86-64 code, such as shellcode")]
    pub raw: bool,
    /// @brief Address of that code.
    #[arg(
        long,
        requires = "raw",
        value_name = "ADDR",
        value_parser = address,
        help = "Address of the bare code, a multiple of 4096 [default: 0x400000]"
    )]
    pub base: Option<u64>,
    /// @brief First address of the listing.
    #[arg(
        long,
        value_name = "ADDR",
        value_parser = address,
        help = "Start at this address in memory (decimal, or hexadecimal with 0x)"
    )]
    pub start_address: Option<u64>,
    /// @brief First address after the listing.
    #[arg(
        long,
        value_name = "ADDR",
        value_parser = address,
        help = "Stop before this address in memory"
    )]
    pub stop_address: Option<u64>,
    /// @brief Whether to start at the entry point.
    #[arg(
        long,
        conflicts_with = "start_address",
        help = "Start at the entry point of the file"
    )]
    pub entry: bool,
    /// @brief Largest number of instructions and undecodable bytes listed.
    #[arg(
        long,
        value_name = "COUNT",
        default_value_t = DEFAULT_MAX_INSTRUCTIONS,
        help = "End the listing after this many instructions"
    )]
    pub max_instructions: u64,
    /// @brief Largest input that is read, in bytes.
    #[arg(
        long,
        value_name = "BYTES",
        default_value_t = DEFAULT_MAX_SIZE,
        help = "Refuse to read files larger than this"
    )]
    pub max_size: u64,
    /// @brief Whether the process is confined.
    #[command(flatten)]
    pub sandbox: Sandbox,
}

/// @brief The arguments of `tailjump run`, which `tailjump unpack` has too.
#[derive(Debug, Args)]
pub struct EmulationOptions {
    /// @brief The file to run.
    #[arg(value_name = "FILE", help = "File to run")]
    pub file: PathBuf,
    /// @brief How to write the result.
    #[arg(long, value_enum, default_value_t = Format::Text, help = "Format of the output")]
    pub format: Format,
    /// @brief Largest input that is read, in bytes.
    #[arg(
        long,
        value_name = "BYTES",
        default_value_t = DEFAULT_MAX_SIZE,
        help = "Refuse to read files larger than this"
    )]
    pub max_size: u64,
    /// @brief Whether the process is confined.
    #[command(flatten)]
    pub sandbox: Sandbox,
    /// @brief The most instructions that are executed.
    #[arg(
        long,
        value_name = "COUNT",
        default_value_t = DEFAULT_RUN_INSTRUCTIONS,
        help = "Stop after this many instructions"
    )]
    pub max_instructions: u64,
    /// @brief The most seconds that the run takes.
    #[arg(
        long,
        value_name = "SECONDS",
        default_value_t = DEFAULT_TIMEOUT,
        help = "Stop after this time"
    )]
    pub timeout: u64,
    /// @brief The most bytes that the program can write.
    #[arg(
        long,
        value_name = "BYTES",
        default_value_t = DEFAULT_MAX_OUTPUT,
        help = "Stop when the program writes more than this"
    )]
    pub max_output: usize,
    /// @brief Where the random bytes of the program come from.
    #[arg(
        long,
        value_name = "NUMBER",
        default_value_t = 0,
        help = "Seed of the random bytes that the program receives"
    )]
    pub seed: u64,
    /// @brief Whether an unknown system call ends the run.
    #[arg(
        long,
        help = "Stop at a system call that the emulator does not have, instead of returning ENOSYS"
    )]
    pub strict_syscalls: bool,
    /// @brief The path that the program sees as its own.
    #[arg(
        long,
        value_name = "PATH",
        help = "Path that the program sees as its own [default: /home/user/program]"
    )]
    pub program_path: Option<OsString>,
    /// @brief The name of the program, its argument 0.
    #[arg(
        long,
        value_name = "NAME",
        help = "Argument 0 of the program, instead of its path"
    )]
    pub argv0: Option<OsString>,
    /// @brief Variables for the environment of the program.
    #[arg(
        long,
        value_name = "NAME=VALUE",
        value_parser = OsStringValueParser::new().try_map(variable),
        help = "Add or replace a variable in the environment of the program"
    )]
    pub env: Vec<OsString>,
    /// @brief Whether the environment starts empty.
    #[arg(long, help = "Start without the default environment")]
    pub clear_env: bool,
    /// @brief The files that the program can open.
    #[arg(
        long = "file",
        value_name = "GUEST=HOST",
        value_parser = given_file,
        help = "Let the program read the file HOST of this machine as GUEST, for example its dynamic linker"
    )]
    pub files: Vec<GivenFile>,
    /// @brief The options for bare code.
    #[command(flatten)]
    pub raw: RawOptions,
    /// @brief What to write down.
    #[command(flatten)]
    pub observation: ObservationOptions,
    /// @brief The arguments of the program, after its name.
    #[arg(last = true, value_name = "ARGS", help = "Arguments for the program")]
    pub arguments: Vec<OsString>,
}

/// @brief The arguments of `tailjump unpack`.
#[derive(Debug, Args)]
pub struct UnpackArguments {
    /// @brief The same as in `tailjump run`.
    #[command(flatten)]
    pub emulation: EmulationOptions,
    /// @brief Where the rebuilt program goes.
    #[arg(
        long,
        short,
        value_name = "OUT",
        help = "New file for the rebuilt program, which is live code; it is not made executable"
    )]
    pub output: Option<PathBuf>,
    /// @brief Where the JSON report goes, whatever the format of the output is.
    #[arg(
        long,
        value_name = "REPORT",
        help = "New file for the report in JSON, apart from the output"
    )]
    pub report: Option<PathBuf>,
    /// @brief Where the program starts, if the analyst knows.
    #[arg(
        long,
        value_name = "ADDR",
        value_parser = address,
        help = "Take this address as the original entry point, whatever the evidence says"
    )]
    pub oep: Option<u64>,
    /// @brief How the file starts, if the analyst knows better than the file.
    #[arg(
        long = "as",
        value_name = "KIND",
        value_enum,
        conflicts_with = "raw",
        help = "Start the file as a program, or call its DT_INIT as a dynamic linker does [default: what the file is]"
    )]
    pub start_as: Option<Kind>,
    /// @brief Instructions without news after which the analysis ends.
    #[arg(
        long,
        value_name = "COUNT",
        default_value_t = DEFAULT_LOOKAHEAD,
        help = "Stop after this many instructions without new code"
    )]
    pub lookahead: u64,
}

/// @brief The arguments of `tailjump support`.
#[derive(Debug, Args)]
pub struct SupportOptions {
    /// @brief How to write the list.
    #[arg(long, value_enum, default_value_t = SupportFormat::Md, help = "Format of the output")]
    pub format: SupportFormat,
}

/// @brief The arguments of `tailjump doctor`.
#[derive(Debug, Args)]
pub struct DoctorOptions {
    /// @brief Whether to write JSON.
    #[arg(long, help = "Write one JSON object instead of text")]
    pub json: bool,
}

/// @brief Reads an address of the command line.
///
/// @param text The argument.
///
/// @return The address.
///
/// @retval `Err(ParseIntError)` It is not a 64-bit number.
pub fn address(text: &str) -> Result<u64, ParseIntError> {
    match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(digits) => u64::from_str_radix(digits, 16),
        None => text.parse(),
    }
}

/// @brief A file of this machine that the program can read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GivenFile {
    /// @brief The path that the program sees.
    pub guest: String,
    /// @brief The path in this machine. The program never sees it.
    pub host: PathBuf,
}

/// @brief Reads a file of the command line.
///
/// @param text The argument.
///
/// @return The two paths. The first one ends at the first `=`.
///
/// @retval `Err(&str)` One is missing, or the first one is not absolute.
fn given_file(text: &str) -> Result<GivenFile, &'static str> {
    match text.split_once('=') {
        Some((guest, host)) if guest.starts_with('/') && !host.is_empty() => Ok(GivenFile {
            guest: guest.to_owned(),
            host: host.into(),
        }),
        Some((_, host)) if !host.is_empty() => Err("the path for the program is not absolute"),
        _ => Err("it is not GUEST=HOST"),
    }
}

/// @brief Checks a variable of the command line.
///
/// @param text The argument.
///
/// @return The same argument.
///
/// @retval `Err(&str)` It has no name or no value.
fn variable(text: OsString) -> Result<OsString, &'static str> {
    match text
        .as_encoded_bytes()
        .iter()
        .position(|byte| *byte == b'=')
    {
        None | Some(0) => Err("it is not NAME=VALUE"),
        Some(_) => Ok(text),
    }
}

/// @brief What a file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Kind {
    /// @brief It starts at its entry point.
    #[value(help = "It starts at its entry point")]
    Program,
    /// @brief It starts in its `DT_INIT`.
    #[value(help = "A shared library, which starts in its DT_INIT")]
    Library,
}

/// @brief Formats of the output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Format {
    /// @brief Aligned text for people.
    #[value(help = "Text for people")]
    Text,
    /// @brief One JSON object, or one in each line for a listing.
    #[value(help = "JSON for programs")]
    Json,
}

/// @brief Formats of the list of what the emulator has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SupportFormat {
    /// @brief Tables in Markdown.
    #[value(help = "Markdown")]
    Md,
    /// @brief One JSON object.
    #[value(help = "JSON for programs")]
    Json,
}
