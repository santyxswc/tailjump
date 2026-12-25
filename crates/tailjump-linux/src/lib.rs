/*
 * @file lib.rs
 * @brief Crate root: lints and module list.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief What the Linux kernel does for a process, inside the tailjump
//! emulator.
//!
//! * [`binfmt`]: maps an ELF file into memory as `execve` does.
//!
//! The sample is assumed to be hostile, and nothing here reaches the kernel of
//! the host. The crate does not use the standard library, and its lints deny
//! panics, unchecked indexing, unchecked arithmetic and `as` conversions.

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

pub mod binfmt;

/// @brief Makes the example of the README a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
