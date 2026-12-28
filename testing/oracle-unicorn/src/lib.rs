/*
 * @file lib.rs
 * @brief The Unicorn emulator as a reference.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The Unicorn emulator as a reference.
//!
//! Unicorn is C and GPL-2.0. It is compiled only with the feature `unicorn`,
//! and nothing that is published depends on this crate. Without the feature,
//! [`create`] says that it is not available.

#[cfg(feature = "unicorn")]
mod machine;
#[cfg(feature = "unicorn")]
pub mod replay;
#[cfg(feature = "unicorn")]
mod tables;

use difftest::Processor;

/// @brief Name of this processor in the reports.
pub const NAME: &str = "unicorn";

/// @brief Creates an emulator.
///
/// @return The processor.
///
/// @retval `Err` Unicorn refused something.
#[cfg(feature = "unicorn")]
pub fn create() -> Result<Box<dyn Processor>, String> {
    let machine = machine::Machine::new().map_err(|error| error.to_string())?;
    Ok(Box::new(machine))
}

/// @brief Says that Unicorn was not compiled.
///
/// @return Nothing.
///
/// @retval `Err` Always.
#[cfg(not(feature = "unicorn"))]
pub fn create() -> Result<Box<dyn Processor>, String> {
    Err("not available: it was compiled without the feature `unicorn`".to_owned())
}
