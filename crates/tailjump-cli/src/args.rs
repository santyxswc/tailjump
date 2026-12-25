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

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

/// @brief Default of `--max-size`: 256 MiB.
const DEFAULT_MAX_SIZE: u64 = 256 << 20;

/// @brief The arguments of the program.
#[derive(Debug, Parser)]
#[command(
    name = "tailjump",
    version,
    about = "Inspects packed and hostile ELF files without executing them"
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
}

/// @brief Formats of the output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Format {
    /// @brief Aligned text for people.
    #[value(help = "Text for people")]
    Text,
    /// @brief One JSON object.
    #[value(help = "One JSON object for programs")]
    Json,
}
