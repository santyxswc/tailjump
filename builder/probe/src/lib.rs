/*
 * @file lib.rs
 * @brief Smallest crate that builds for the host and for a target without an operating system.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Throwaway crate that the smoke test of the builder images compiles.
#![cfg_attr(not(test), no_std)]

/// @brief Adds two numbers, wrapping on overflow.
///
/// @param left First term.
///
/// @param right Second term.
///
/// @return The sum modulo 2^64.
#[must_use]
pub fn add(left: u64, right: u64) -> u64 {
    left.wrapping_add(right)
}

#[cfg(test)]
mod tests {
    use super::add;

    /// @brief The sum of two small numbers is exact.
    #[test]
    fn adds() {
        assert_eq!(add(2, 2), 4);
    }
}
