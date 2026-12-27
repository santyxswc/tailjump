/*
 * @file lib.rs
 * @brief The processor of this machine as a reference.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The processor of this machine as a reference.
//!
//! A child process is traced with `ptrace` and executes one instruction at a
//! time. How it is kept harmless is in the module `child`. It exists on x86-64
//! Linux only; elsewhere [`create`] says so.

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod child;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod image;
#[cfg(any(test, all(target_os = "linux", target_arch = "x86_64")))]
mod model;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod sys;

use difftest::Processor;

/// @brief Name of this processor in the reports.
pub const NAME: &str = "native";

/// @brief Starts the child process.
///
/// The result has to be used in the thread that calls this, because the kernel
/// only lets that one trace the child.
///
/// @return The processor.
///
/// @retval `Err` The child cannot be created or traced.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn create() -> Result<Box<dyn Processor>, String> {
    let native = child::Native::new().map_err(|error| error.to_string())?;
    Ok(Box::new(native))
}

/// @brief Says that this machine cannot be the reference.
///
/// @return Nothing.
///
/// @retval `Err` Always.
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub fn create() -> Result<Box<dyn Processor>, String> {
    Err("not available: it needs an x86-64 processor and Linux".to_owned())
}
