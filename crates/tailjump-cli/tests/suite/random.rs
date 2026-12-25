/*
 * @file random.rs
 * @brief Deterministic pseudo-random numbers for the tests.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Deterministic pseudo-random numbers for the tests.

/// @brief The xorshift64 generator. The same seed gives the same tests.
pub struct Random(u64);

impl Random {
    /// @brief Starts a sequence. The seed must not be zero.
    ///
    /// @param seed First state of the generator.
    ///
    /// @return The generator.
    pub fn new(seed: u64) -> Self {
        assert_ne!(seed, 0, "xorshift64 stays at zero");
        Self(seed)
    }

    /// @brief The next 64 bits.
    ///
    /// @return The number, which is never zero.
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// @brief A number below a limit, which must not be zero.
    ///
    /// @param limit First number that is not allowed.
    ///
    /// @return The number, from 0 to `limit - 1`.
    pub fn below(&mut self, limit: usize) -> usize {
        usize::try_from(self.next() % limit as u64).expect("fits, it is below a usize")
    }
}
