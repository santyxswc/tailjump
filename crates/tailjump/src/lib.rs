/*
 * @file lib.rs
 * @brief Crate root: lints, module list and re-exports.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Inspects a hostile ELF file without executing it.
//!
//! This crate is the entry point of tailjump for other programs. It has two
//! operations:
//!
//! * [`inspect`] takes the bytes of a file and returns an [`Inspection`], plain
//!   data that serializes to the report of `tailjump info`.
//! * [`Program::load`] maps a file as the kernel does, and [`Program::sweep`]
//!   disassembles its executable memory one [`Line`] at a time.
//!
//! The file is assumed to be hostile. The work is bounded by the size of the
//! file, whatever its headers declare, and text that comes from the file is
//! escaped wherever it is displayed or serialized. See [`FileText`].
//!
//! ```
//! use tailjump::inspect;
//!
//! let rejected = inspect(b"#!/bin/sh\n").unwrap_err();
//! assert_eq!(rejected.errno().to_string(), "ENOEXEC");
//! ```

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::unreachable,
    clippy::todo,
    clippy::unimplemented,
    clippy::as_conversions
)]

mod disassembly;
mod entropy;
mod finding;
mod indicators;
mod inspection;
mod packing;
mod rejected;
mod text;

pub use disassembly::{
    Encoding, ImageSummary, Line, NoListing, Program, SkipReason, Stop, Summary, Sweep,
    SweepOptions,
};
pub use entropy::{COMPRESSED_ENTROPY, COMPRESSED_WINDOW};
pub use finding::{Finding, Hex, Value};
pub use indicators::{HIGH_ENTROPY, UPX_MAGIC};
pub use inspection::{HeaderSummary, Inspection, SegmentSummary, Verdict, inspect};
pub use packing::{
    Attribution, COMPRESSED_RUN, Measured, Packing, PackingVerdict, RESERVED_MEMORY,
};
pub use rejected::Rejected;
pub use tailjump_elf::{Errno, Refusal};
pub use tailjump_linux::binfmt::LoadError;
pub use text::{FileText, escape_data, escape_text};

/// @brief Makes the example of the README a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
