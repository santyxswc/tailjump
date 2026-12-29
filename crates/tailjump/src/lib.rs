/*
 * @file lib.rs
 * @brief Crate root: lints, module list and re-exports.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Inspects a hostile ELF file, and runs it inside an emulator.
//!
//! This crate is the entry point of tailjump for other programs. It has four
//! operations:
//!
//! * [`inspect`] takes the bytes of a file and returns an [`Inspection`], plain
//!   data that serializes to the report of `tailjump info`.
//! * [`Program::load`] maps a file as the kernel does, and [`Program::sweep`]
//!   disassembles its executable memory one [`Line`] at a time.
//! * [`run()`] executes a program inside the emulator and returns a [`Run`]: how
//!   it ended, what it wrote and what it asked the kernel for. [`run_with()`]
//!   also writes a trace and collects the coverage. [`support()`] lists what the
//!   emulator has.
//! * [`unpack()`] does the same with a packed program, finds where the original
//!   one starts and returns an [`Unpacking`], with a file made from its memory.
//!
//! The file is assumed to be hostile and never runs on this machine. The work is
//! bounded by the size of the file, whatever its headers declare, or by the
//! limits in [`RunOptions`] and [`UnpackOptions`]. Text that comes from the file is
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

mod behaviour;
mod disassembly;
mod entropy;
mod execution;
mod finding;
mod indicators;
mod inspection;
mod linker;
mod observing;
mod packing;
mod rejected;
mod support;
mod text;
mod unpacking;

pub use behaviour::{ArgumentReport, SocketReport, SystemCallReport, SystemCalls};
pub use disassembly::{
    Encoding, ImageSummary, Line, NoListing, Program, SkipReason, Stop, Summary, Sweep,
    SweepOptions,
};
pub use entropy::{COMPRESSED_ENTROPY, COMPRESSED_WINDOW};
pub use execution::{
    MissingFiles, NoRun, Outcome, Piece, RawCode, Run, RunLimit, RunOptions, SystemCallRecord,
    UnknownSystemCalls, run, run_with,
};
pub use finding::{Finding, Hex, Value};
pub use indicators::{HIGH_ENTROPY, UPX_MAGIC};
pub use inspection::{HeaderSummary, Inspection, SegmentSummary, Verdict, inspect};
pub use observing::{CoverageSummary, ModuleReport, Observation, TraceOptions, TraceSummary};
pub use packing::{
    Attribution, COMPRESSED_RUN, Measured, Packing, PackingVerdict, RESERVED_MEMORY,
};
pub use rejected::Rejected;
pub use support::{InstructionSupport, Support, SystemCallSupport, support};
pub use tailjump_elf::{Errno, Refusal};
pub use tailjump_linux::binfmt::{LoadError, StackError};
pub use tailjump_trace::Detail;
pub use tailjump_unpack::{AnalysisLimits, Doubt};
pub use text::{FileText, escape_data, escape_text};
pub use unpacking::{
    BranchRecord, CandidateRecord, EvidenceRecord, HandOffRecord, LayerRecord, LibraryRecord,
    RebuiltFile, RegionRecord, StartAs, TransitionRecord, UnpackOptions, UnpackVerdict, Unpacking,
    unpack, unpack_as, unpack_with,
};

/// @brief Makes the example of the README a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
