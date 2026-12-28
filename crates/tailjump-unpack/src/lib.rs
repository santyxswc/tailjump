/*
 * @file lib.rs
 * @brief Finds where a packed program really starts, inside the tailjump emulator.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Finds where a packed program really starts, inside the tailjump emulator.
//!
//! A packed program writes its code and then executes it. This crate runs one
//! and follows both things for each byte, whatever addresses it goes through:
//!
//! * Generated code is in [layers](Layer). What code of a layer writes is in the
//!   next one.
//! * Each arrival at generated code that is new is a [`Candidate`]. The state of
//!   the program at the best ones is kept, and the run goes on.
//! * [Strategies](evidence::OepStrategy) look for evidence about every
//!   candidate, and the [`Verdict`] needs two pieces that are independent.
//! * The [`Dump`] is the memory at the chosen moment, before the program has
//!   executed anything. A [`Rebuilder`] makes a file from it.
//!
//! [`Session`] joins them. The crate knows no file format and no operating
//! system: the first is a matter of strategies and rebuilders, and the second of
//! whoever implements [`System`].
//!
//! The sample is assumed to be hostile. The crate does not use the standard
//! library, its lints deny panics, unchecked indexing, unchecked arithmetic and
//! `as` conversions, and what a sample can make it spend has
//! [limits](AnalysisLimits).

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

mod candidate;
mod dump;
pub mod evidence;
mod layer;
mod limits;
pub mod session;
mod shadow;
mod tracker;
mod verdict;
mod watcher;

pub use candidate::{Candidate, Departure, Standing};
pub use dump::{Dump, DumpTooLarge, Piece, Rebuilder, Region};
pub use layer::{Layer, LayerRegion, LayerSummary, Transition};
pub use limits::{AnalysisLimit, AnalysisLimits};
pub use session::{Config, Effects, Ending, Pause, Report, Session, System};
pub use verdict::{Doubt, PackerType, Verdict};
pub use watcher::Watcher;

/// @brief Makes the example of the README a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
