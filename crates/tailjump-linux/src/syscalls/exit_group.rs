/*
 * @file exit_group.rs
 * @brief The system call exit_group.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The system call exit_group.

use super::{SystemCall, exit};

/// @brief The entry of the table. With one thread it is the same as `exit`.
pub const CALL: SystemCall = SystemCall {
    number: 231,
    support: "ends the program",
    run: exit::run,
};
