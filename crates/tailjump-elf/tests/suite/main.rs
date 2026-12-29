/*
 * @file main.rs
 * @brief Integration tests of the ELF parser.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Integration tests of the ELF parser.

mod anomalies;
mod build;
mod dynamic;
mod kernel_cases;
mod load_failures;
mod mutation;
mod random;
mod refusals;
mod round_trip;
mod writing;
