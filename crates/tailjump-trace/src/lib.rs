/*
 * @file lib.rs
 * @brief Execution traces and coverage for the tailjump emulator.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief Execution traces and coverage for the tailjump emulator.
//!
//! * A [`Record`] is something that happened in a run. A [`Writer`] writes them
//!   as JSON Lines, with a limit of bytes, and a [`Reader`] reads them back.
//! * The [hash](Written::hash) of a trace is that of what it says and not of how
//!   it is written. Two runs of a program with the same options have the same
//!   one.
//! * [`Coverage`] has the code that was executed, and writes it in the format of
//!   drcov, which Lighthouse and Cartographer read.
//! * A [`Recorder`] makes both from the [hooks](tailjump_core::machine::Hooks)
//!   of a machine. Its [`Level`] says at compile time what it observes.
//!
//! The crate knows no file format and no operating system. Whoever does gives it
//! the system calls as [records](SystemCall), with their arguments as text.
//!
//! The sample is assumed to be hostile, and a trace too when it is read. The
//! crate does not use the standard library, its lints deny panics, unchecked
//! indexing, unchecked arithmetic and `as` conversions, and what a sample can
//! make it keep has limits.

#![no_std]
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

extern crate alloc;

mod canonical;
mod coverage;
mod json;
mod reader;
mod record;
mod recorder;
mod sha256;
mod writer;

pub use coverage::{Coverage, Module};
pub use reader::{Checked, Last, ReadError, Reader, decode};
pub use record::{
    Argument, Block, Code, Detail, End, Instruction, Leave, Limits, Map, REGISTERS, Record,
    Registers, Span, Start, SystemCall, VECTORS,
};
pub use recorder::{Branches, Everything, Finished, Level, Look, Quiet, Recorder};
pub use sha256::{Digest, Sha256};
pub use writer::{Bounded, Refusal, Sink, Writer, Written, encode};

/// @brief Name and version of the format of a trace.
pub const SCHEMA: &str = "tailjump.trace/1";

/// @brief Turns a size into a number of 64 bits.
///
/// @param size The size.
///
/// @return The number.
fn wide(size: usize) -> u64 {
    u64::try_from(size).unwrap_or(u64::MAX)
}

/// @brief Makes the example of the README a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
