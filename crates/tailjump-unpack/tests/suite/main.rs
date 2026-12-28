/*
 * @file main.rs
 * @brief Integration tests of the unpacking engine, with small programs.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Integration tests of the unpacking engine, with small programs.
//!
//! `programs` has the programs, and `kernel` a system with the few calls that
//! they need. `machine` joins both. The fuzz target uses the last two as well.

mod endings;
mod kernel;
mod limits;
mod machine;
mod programs;
mod scenarios;
mod watching;
