/*
 * @file lib.rs
 * @brief Crate root: lints, module list and re-exports.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Strict ELF64 parser that accepts exactly what the Linux kernel's
//! loader accepts on x86-64.
//!
//! An ELF file describes itself twice. The kernel only reads the file header
//! and the program header table, so a hostile file can fill everything else
//! with nonsense and still run. This crate reads what the kernel reads, applies
//! the checks of `load_elf_binary` in `fs/binfmt_elf.c` (tag v6.18) and keeps
//! the three ways in which a file can be wrong apart:
//!
//! * [`Refusal`]: `execve` returns an error. [`parse`] returns it.
//! * [`LoadFailure`]: the kernel accepts the file, replaces the process and
//!   then kills it while mapping. [`Elf::load_check`] returns it.
//! * [`Anomaly`]: a field is malformed and the kernel does not care.
//!   [`Elf::anomalies`] lists them.
//!
//! [`write()`] makes a file from headers and contents, and refuses to write
//! anything that [`parse`] would read differently.
//!
//! The input is assumed to be hostile. The crate has no dependencies and does
//! not use the standard library, and its lints deny panics, unchecked indexing,
//! unchecked arithmetic and `as` conversions.
//!
//! ```
//! use tailjump_elf::{Anomaly, Header, LoadLimits, Segment, SegmentFlags, SegmentKind, parse};
//!
//! let header = Header { e_entry: 0x40_0078, e_phnum: 1, ..Header::default() };
//! let code = Segment {
//!     p_type: SegmentKind::Load.to_raw(),
//!     p_flags: (SegmentFlags::READ | SegmentFlags::EXECUTE).bits(),
//!     p_vaddr: 0x40_0000,
//!     p_filesz: 121,
//!     p_memsz: 121,
//!     p_align: 4096,
//!     ..Segment::default()
//! };
//! let mut file = header.to_bytes().to_vec();
//! file.extend(code.to_bytes());
//! file.push(0xc3);
//!
//! let elf = parse(&file)?;
//! assert_eq!(elf.segments(), [code]);
//! assert_eq!(elf.load_check(&LoadLimits::default()), Ok(()));
//! // A file without sections runs, and the parser says that it has none.
//! assert_eq!(elf.anomalies(), [Anomaly::NoSectionTable { offset: 0 }]);
//! # Ok::<(), tailjump_elf::Refusal>(())
//! ```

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

mod anomaly;
mod bytes;
mod dynamic;
mod elf;
mod header;
mod load;
mod refusal;
mod segment;
mod write;

pub use anomaly::Anomaly;
pub use dynamic::Dynamic;
pub use elf::{Elf, parse};
pub use header::{FileType, Header};
pub use load::{LoadFailure, LoadLimits};
pub use refusal::{Errno, Refusal};
pub use segment::{Segment, SegmentFlags, SegmentKind};
pub use write::{Part, WriteError, write};

/// @brief Makes the example of the README a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
