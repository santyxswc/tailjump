/*
 * @file random.rs
 * @brief The random bytes that a program receives, which are not random.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The random bytes that a program receives, which are not random.
//!
//! They come from a seed, so a run can be repeated. The generator is SplitMix64:
//! its numbers look random to a program, and are not a secret for anybody.

/// @brief A generator of bytes.
///
/// ```
/// use tailjump_linux::random::Random;
///
/// let (mut one, mut other) = (Random::new(1), Random::new(1));
/// assert_eq!(one.block(), other.block());
/// assert_ne!(one.block(), Random::new(2).block());
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Random {
    /// @brief The state. Every value is valid.
    state: u64,
}

impl Random {
    /// @brief Starts a sequence.
    ///
    /// @param seed Which one.
    ///
    /// @return The generator.
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// @brief Gives the next number.
    ///
    /// @return The number.
    const fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mixed = (self.state ^ (self.state >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    /// @brief Fills a buffer.
    ///
    /// @param\[out\] buffer Receives the bytes.
    pub fn fill(&mut self, buffer: &mut [u8]) {
        for chunk in buffer.chunks_mut(8) {
            let bytes = self.next().to_le_bytes();
            for (to, from) in chunk.iter_mut().zip(bytes) {
                *to = from;
            }
        }
    }

    /// @brief Gives the bytes for `AT_RANDOM`.
    ///
    /// @return The next 16 bytes.
    #[must_use]
    pub fn block(&mut self) -> [u8; 16] {
        let mut block = [0; 16];
        self.fill(&mut block);
        block
    }
}
