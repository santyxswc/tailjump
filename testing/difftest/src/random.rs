/*
 * @file random.rs
 * @brief Deterministic pseudo-random numbers with a taste for edge values.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Deterministic pseudo-random numbers with a taste for edge values.

/// @brief The SplitMix64 generator. The same seed gives the same cases.
pub struct Random(u64);

/// @brief The step of SplitMix64.
const STEP: u64 = 0x9e37_79b9_7f4a_7c15;

/// @brief The output function of SplitMix64, which mixes all the bits.
///
/// @param value The number.
///
/// @return Another number. Different arguments give different results.
pub const fn mix(value: u64) -> u64 {
    let value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

impl Random {
    /// @brief Starts the sequence of one case.
    ///
    /// @param seed Seed of the campaign.
    ///
    /// @param name Name of the operation.
    ///
    /// @param index Number of the case.
    ///
    /// @return The generator. It does not depend on the cases before this one,
    /// so that any of them can be produced alone.
    pub fn for_case(seed: u64, name: &str, index: u32) -> Self {
        let mut state = mix(seed.wrapping_add(STEP));
        for byte in name.bytes() {
            state = mix(state ^ u64::from(byte)).wrapping_add(STEP);
        }
        Self(mix(state ^ u64::from(index)))
    }

    /// @brief The next 64 bits.
    ///
    /// @return The number.
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(STEP);
        mix(self.0)
    }

    /// @brief A number below a limit, which must not be zero.
    ///
    /// @param limit The limit.
    ///
    /// @return The number.
    pub fn below(&mut self, limit: u64) -> u64 {
        self.next() % limit
    }

    /// @brief Decides something with a probability.
    ///
    /// @param percent How often the answer is yes, from 0 to 100.
    ///
    /// @return The answer.
    pub fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    /// @brief One element of a slice.
    ///
    /// @param items The slice, which must not be empty.
    ///
    /// @return A copy of the element.
    pub fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[usize::try_from(self.below(items.len() as u64)).expect("an index")]
    }

    /// @brief A number that is often at an edge of some width.
    ///
    /// @return 0, 1, -1, a sign bit or its neighbours, a small number, or 64
    /// random bits.
    pub fn value(&mut self) -> u64 {
        let width = self.pick(&[8_u32, 16, 32, 64]);
        let sign = 1_u64 << (width - 1);
        match self.below(10) {
            0 => 0,
            1 => 1,
            2 => u64::MAX,
            3 => sign,
            4 => sign - 1,
            // All the bits of the width.
            5 => sign | (sign - 1),
            // A negative number of that width, extended.
            6 => sign.wrapping_neg(),
            7 => self.below(256),
            _ => self.next(),
        }
    }

    /// @brief The contents of a vector register.
    ///
    /// @return Two numbers of [`Random::value`], one of its bytes or of its halves
    /// repeated, or 128 random bits.
    pub fn vector(&mut self) -> u128 {
        let whole = u128::from(self.value()) << 64 | u128::from(self.value());
        match self.below(6) {
            0 => u128::from_le_bytes([whole.to_le_bytes()[0]; 16]),
            1 => whole << 64 | whole & u128::from(u64::MAX),
            2 | 3 => whole,
            _ => u128::from(self.next()) << 64 | u128::from(self.next()),
        }
    }

    /// @brief A value that is another one with a few changed bytes, so that some
    /// elements are equal.
    ///
    /// @param other The other one.
    ///
    /// @return The value.
    pub fn similar(&mut self, other: u128) -> u128 {
        let mut bytes = other.to_le_bytes();
        for _ in 0..self.below(5) {
            let index = self.pick(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);
            bytes[index] = self.next().to_le_bytes()[0];
        }
        u128::from_le_bytes(bytes)
    }

    /// @brief A value for MXCSR.
    ///
    /// @return The initial one, often with some of the flags that stay set.
    pub fn mxcsr(&mut self) -> u32 {
        let flags = if self.chance(50) { self.below(64) } else { 0 };
        crate::INITIAL_MXCSR | u32::try_from(flags).unwrap_or_default()
    }

    /// @brief A shift count that is often at an edge.
    ///
    /// @return A number that fits in a byte.
    pub fn count(&mut self) -> u8 {
        let width = self.pick(&[8_u8, 16, 32, 64]);
        match self.below(6) {
            0 => 0,
            1 => 1,
            2 => width - 1,
            3 => width,
            4 => width + 1,
            _ => self.next().to_le_bytes()[0],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Random;

    #[test]
    fn a_case_has_its_own_sequence() {
        let first = |seed, name, index| Random::for_case(seed, name, index).next();
        assert_eq!(first(1, "add", 7), first(1, "add", 7));
        let others = [first(2, "add", 7), first(1, "adc", 7), first(1, "add", 8)];
        assert!(!others.contains(&first(1, "add", 7)));
    }

    #[test]
    fn edges_are_frequent() {
        let mut random = Random::for_case(1, "x", 0);
        let values: Vec<u64> = (0..1000).map(|_| random.value()).collect();
        for edge in [0, 1, u64::MAX, 0x80, 0x7fff, 0xffff_ffff, 1 << 63] {
            assert!(values.contains(&edge), "{edge:#x}");
        }
        let counts: Vec<u8> = (0..1000).map(|_| random.count()).collect();
        for edge in [0, 1, 7, 8, 9, 31, 32, 33, 63, 64, 65] {
            assert!(counts.contains(&edge), "{edge}");
        }
    }
}
