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
//! * [`binfmt`]: maps an ELF file into memory as `execve` does, and makes its
//!   stack.
//! * [`syscalls`]: answers the system calls of the program.
//! * [`effects`]: what those calls do to the memory, for whoever has to know.
//! * [`description`]: what those calls ask for, in words.
//! * [`exec`]: all of that at once, up to a process that is ready to run.
//! * [`library`]: the same for a shared library, up to the call that initializes
//!   it.
//! * [`raw`]: the same for code that is in no file, such as shellcode.
//! * [`process`]: what the simulated kernel keeps for it, such as its output.
//! * [`files`]: the only files that it can open.
//! * [`network`]: where it wanted to connect.
//! * [`clock`] and [`random`]: time and random bytes that are the same in every
//!   run.
//! * [`signal`]: what an exception of the processor becomes.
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
pub mod clock;
pub mod description;
mod descriptors;
pub mod effects;
pub mod errno;
pub mod exec;
pub mod files;
pub mod library;
mod limits;
pub mod network;
mod proc;
pub mod process;
pub mod random;
pub mod raw;
pub mod signal;
pub mod syscalls;

/// @brief Makes the example of the README a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
