/*
 * @file lib.rs
 * @brief Differential testing of single instructions.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Differential testing of single instructions.
//!
//! A [`Case`] is one instruction together with the state of the processor and
//! the memory before it. Every [`Processor`] executes it, exactly one step, and
//! the outcomes are compared field by field. What the architecture leaves
//! undefined is masked ([`undefined`]), a difference that was investigated has
//! its reason in a list ([`explain`]), and any other one is a failure.
//!
//! The crate knows nothing about how a processor is implemented. The two
//! references are in `oracle-native`, which is the processor of this machine,
//! and `oracle-unicorn`, and the emulator is in `emulated`. To add another one,
//! implement [`Processor`] for it in a crate of its own, check it with
//! [`contract::check`] and add it to the list in `examples/campaign.rs`.
//!
//! See ADR 0005 and `docs/fidelity.md`.

pub mod campaign;
pub mod compare;
pub mod contract;
pub mod explain;
pub mod fidelity;
pub mod sequence;
pub mod undefined;

mod case;
mod generate;
mod operation;
mod prepare;
mod processor;
mod random;
mod reduce;
mod state;
mod subject;

pub use case::{Case, Patch};
pub use generate::Generator;
pub use operation::operations;
pub use processor::{HarnessError, Processor, Vendor};
pub use reduce::reduce;
pub use state::{
    Access, CpuState, End, Exception, FLAGS_ALWAYS_SET, Flag, INITIAL_MXCSR, MachineState, Memory,
    Outcome, REGIONS, REGISTER_NAMES, Region, STATUS_FLAGS, layout,
};
pub use subject::Subject;
