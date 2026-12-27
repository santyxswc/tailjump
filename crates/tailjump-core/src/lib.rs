/*
 * @file lib.rs
 * @brief Crate root: lints and module list.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief The domain of the tailjump emulator: what an x86-64 machine is,
//! without any file format or operating system.
//!
//! * [`mem`]: the address space of a program.
//! * [`cpu`]: the registers and the flags.
//! * [`inst`]: the instructions the emulator executes, and the trait of the
//!   decoder that produces them.
//! * [`exec`]: what each instruction does to the registers and the memory.
//! * [`machine`]: the processor and the memory together, and the loop that runs
//!   a program until something needs attention.
//!
//! The sample is assumed to be hostile, and it decides the arguments of almost
//! every operation. The crate has no dependencies and names no type of a third
//! party. It does not use the standard library, and its lints deny panics,
//! unchecked indexing, unchecked arithmetic and `as` conversions.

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

pub mod cpu;
pub mod exec;
pub mod inst;
pub mod machine;
pub mod mem;

/// @brief Makes the example of the README a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
