/*
 * @file main.rs
 * @brief Tests that run the tailjump program.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Tests that run the `tailjump` program.

mod disasm;
mod errors;
mod hostile;
#[path = "../../../tailjump/tests/suite/library_packer.rs"]
mod library_packer;
mod mutation;
mod observing;
#[path = "../../../tailjump/tests/suite/packer.rs"]
mod packer;
mod random;
mod report;
mod run;
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod sandbox;
mod schema;
mod support;
mod unpack;
