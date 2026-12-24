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
    /// @param seed The seed.
    ///
    /// @return The generator.
    pub fn new(seed: u64) -> Self {
        assert_ne!(seed, 0, "xorshift64 stays at zero");
        Self(seed)
    }

    /// @brief The next 64 bits.
    ///
    /// @return The number.
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// @brief A number below a limit, which must not be zero.
    ///
    /// @param limit The limit.
    ///
    /// @return The number.
    pub fn below(&mut self, limit: usize) -> usize {
        usize::try_from(self.next() % limit as u64).expect("fits, it is below a usize")
    }

    /// @brief One element of a slice.
    ///
    /// @param items The slice, which must not be empty.
    ///
    /// @return A copy of the element.
    pub fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }

    /// @brief An array of random bytes.
    ///
    /// @return The array.
    pub fn bytes<const N: usize>(&mut self) -> [u8; N] {
        std::array::from_fn(|_| self.next().to_le_bytes()[3])
    }
}
