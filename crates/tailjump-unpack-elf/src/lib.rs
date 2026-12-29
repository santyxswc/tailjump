/*
 * @file lib.rs
 * @brief What the tailjump unpacker knows of ELF files and Linux programs.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief What the tailjump unpacker knows of ELF files and Linux programs.
//!
//! `tailjump-unpack` finds where a packed program starts without knowing any
//! file format. This crate gives it what it is told by one:
//!
//! * [`strategies()`] adds evidence that only a Linux program leaves: the stack
//!   that the kernel makes, the auxiliary vector, the ELF header in memory and
//!   the first instructions.
//! * [`DynamicStart`] recognizes a dynamic program that is in memory and waits
//!   for its dynamic linker.
//! * [`ReuseHeader`] and [`SynthesizeHeader`] make a file from the dump.
//!
//! The dump is as hostile as the sample. The crate does not use the standard
//! library, and its lints deny panics, unchecked indexing, unchecked arithmetic
//! and `as` conversions.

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

mod dynamic;
mod image;
pub mod library;
mod memory;
mod rebuild;
mod stack;
pub mod strategies;

pub use dynamic::DynamicStart;
pub use library::{LoadedLibrary, RebuildLibrary, library_strategies};
pub use rebuild::{RebuildError, ReuseHeader, SynthesizeHeader};
pub use stack::StartStack;
pub use strategies::strategies;

/// @brief Makes the example of the README a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
