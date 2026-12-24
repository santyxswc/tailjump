/*
 * @file workspace.rs
 * @brief Finds the root of the repository.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Finds the root of the repository.

use std::path::{Path, PathBuf};

/// @brief Finds the root of the workspace that this crate belongs to.
///
/// @return The directory that contains the `xtask` directory.
///
/// @retval `Err(_)` The program was not started by cargo, which sets
/// `CARGO_MANIFEST_DIR`.
pub fn root() -> Result<PathBuf, String> {
    std::env::var_os("CARGO_MANIFEST_DIR")
        .as_deref()
        .and_then(|directory| Path::new(directory).parent())
        .map(Path::to_path_buf)
        .ok_or_else(|| "CARGO_MANIFEST_DIR is not set, run this as `cargo xtask`".to_owned())
}
