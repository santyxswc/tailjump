/*
 * @file main.rs
 * @brief Integration tests of the ELF profile, with whole programs.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Integration tests of the ELF profile, with whole programs.
//!
//! `samples` needs the programs of `samples/build.sh`, and it is ignored unless
//! it is asked for. The other modules make what they need.

mod library;
mod packed;
mod rebuilding;
mod samples;
mod support;
