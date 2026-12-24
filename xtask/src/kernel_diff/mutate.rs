/*
 * @file mutate.rs
 * @brief Seeded mutator: one to three aimed changes on a valid file.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief A small deterministic generator and the mutation operators:
//! truncation, a bit flip in the headers, or a new value in one header field.

use tailjump_elf::{Header, LoadLimits, Segment};

use super::limits::{TASK_SIZE_47, TASK_SIZE_56};

/// @brief Offset and size of the fields of the file header that are changed.
const HEADER_FIELDS: [(usize, usize); 17] = [
    (4, 1),
    (5, 1),
    (6, 1),
    (7, 1),
    (16, 2),
    (18, 2),
    (20, 4),
    (24, 8),
    (32, 8),
    (40, 8),
    (48, 4),
    (52, 2),
    (54, 2),
    (56, 2),
    (58, 2),
    (60, 2),
    (62, 2),
];
/// @brief Offset and size of the fields of a program header.
const SEGMENT_FIELDS: [(usize, usize); 8] = [
    (0, 4),
    (4, 4),
    (8, 8),
    (16, 8),
    (24, 8),
    (32, 8),
    (40, 8),
    (48, 8),
];
/// @brief Values that are interesting on every machine.
const FIXED_VALUES: [u64; 32] = [
    0,
    1,
    2,
    3,
    4,
    5,
    6,
    7,
    8,
    0x38,
    0x40,
    0x78,
    0xfff,
    0x1000,
    0x1001,
    0x2000,
    0xffff,
    0x20_0000,
    0x40_0000,
    0x40_0001,
    0x60_0000,
    0x7fff_ffff,
    0x8000_0000,
    0xffff_ffff,
    0x1_0000_0000,
    1 << 62,
    (1 << 63) - 1,
    1 << 63,
    (1 << 63) + 0x1000,
    u64::MAX - 0xfff,
    u64::MAX,
    0x6474_e551,
];
/// @brief What is added to the current value of a field.
const DELTAS: [u64; 5] = [0x1000_u64.wrapping_neg(), u64::MAX, 1, 0x1000, 0xfff];

/// @brief The xorshift64* generator.
pub struct Rng(u64);

impl Rng {
    /// @brief Seeds a generator.
    ///
    /// @param seed Any value. Zero, which the generator cannot leave, is
    /// replaced by a constant.
    ///
    /// @return The generator.
    pub fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9e37_79b9_7f4a_7c15
        } else {
            seed
        })
    }

    /// @brief Advances the generator.
    ///
    /// @return The next 64 bits.
    pub fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    /// @brief A number in `0..bound`, taken from the high bits.
    ///
    /// @param bound Upper limit, excluded. Zero gives zero.
    ///
    /// @return The number.
    pub fn below(&mut self, bound: usize) -> usize {
        let wide = u128::from(self.next_u64()) * bound as u128;
        // The result is below `bound`, so the conversion cannot fail.
        usize::try_from(wide >> 64).unwrap_or(0)
    }

    /// @brief One element of a slice.
    ///
    /// @param items The slice.
    ///
    /// @return A copy of the element, or the default for an empty slice.
    fn pick<T: Copy + Default>(&mut self, items: &[T]) -> T {
        items
            .get(self.below(items.len()))
            .copied()
            .unwrap_or_default()
    }
}

/// @brief The values that a field can receive. The size of the file and its
/// neighbours are added to them when one is chosen.
///
/// @param limits Address space of the machine that runs the files.
///
/// @return The fixed values, `PT_GNU_PROPERTY`, those around the minimum
/// address, and those around both task sizes, so that the one that is not in
/// use is exercised as an ordinary address.
pub fn values(limits: &LoadLimits) -> Vec<u64> {
    let mut values = FIXED_VALUES.to_vec();
    values.push(0x6474_e553);
    let minimum = limits.minimum_address;
    values.extend([minimum.wrapping_sub(1), minimum, minimum.wrapping_add(1)]);
    for size in [TASK_SIZE_47, TASK_SIZE_56] {
        values.extend([size - 0x1000, size - 1, size, size + 1, size + 0x1000]);
    }
    values
}

/// @brief Chooses a value for a field.
///
/// @param rng The generator.
///
/// @param current Value the field has.
///
/// @param size Size of the file.
///
/// @param values The pool.
///
/// @return The new value, to be cut to the width of the field.
fn value(rng: &mut Rng, current: u64, size: u64, values: &[u64]) -> u64 {
    match rng.below(10) {
        0..7 => {
            let index = rng.below(values.len() + 3);
            values.get(index).copied().unwrap_or_else(|| {
                // size - 1, size, size + 1
                size.wrapping_add((index - values.len()) as u64)
                    .wrapping_sub(1)
            })
        }
        7..9 => current.wrapping_add(rng.pick(&DELTAS)),
        _ => rng.next_u64(),
    }
}

/// @brief Applies one operator.
///
/// @param file The file being changed.
///
/// @param segments Number of program headers of the original file.
///
/// @param values Pool of field values.
///
/// @param rng The generator.
fn change(file: &mut Vec<u8>, segments: usize, values: &[u64], rng: &mut Rng) {
    let operator = rng.below(100);
    if operator < 4 {
        file.truncate(rng.below(file.len() + 1));
        return;
    }
    if operator < 12 {
        let headers = file.len().min(Header::SIZE + Segment::SIZE * segments);
        let at = rng.below(headers);
        let bit = 1_u8 << rng.below(8);
        if let Some(byte) = file.get_mut(at) {
            *byte ^= bit;
        }
        return;
    }
    let (at, width) = if rng.below(10) < 3 {
        rng.pick(&HEADER_FIELDS)
    } else {
        let (at, width) = rng.pick(&SEGMENT_FIELDS);
        let entry = rng.below(segments.max(1));
        (Header::SIZE + Segment::SIZE * entry + at, width)
    };
    let size = file.len() as u64;
    let Some(field) = file.get_mut(at..at + width) else {
        return;
    };
    let mut bytes = [0; 8];
    for (to, from) in bytes.iter_mut().zip(field.iter()) {
        *to = *from;
    }
    let new = value(rng, u64::from_le_bytes(bytes), size, values).to_le_bytes();
    for (to, from) in field.iter_mut().zip(new) {
        *to = from;
    }
}

/// @brief Makes one mutant from one of the base files.
///
/// @param bases Valid files with a whole header.
///
/// @param values Pool of field values, from [`values`].
///
/// @param rng The generator.
///
/// @return The mutant.
pub fn mutant(bases: &[Vec<u8>], values: &[u64], rng: &mut Rng) -> Vec<u8> {
    let mut file = bases
        .get(rng.below(bases.len()))
        .cloned()
        .unwrap_or_default();
    let segments = match file.get(56..58) {
        Some(&[low, high]) => usize::from(u16::from_le_bytes([low, high])),
        _ => 0,
    };
    let changes = rng.pick(&[1, 1, 1, 1, 1, 1, 2, 2, 2, 3]);
    for _ in 0..changes {
        change(&mut file, segments, values, rng);
    }
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    /// @brief The generator is xorshift64* and repeats itself for a seed.
    #[test]
    fn generator_is_deterministic() {
        let take = |seed| {
            let mut rng = Rng::new(seed);
            [rng.next_u64(), rng.next_u64(), rng.next_u64()]
        };
        assert_eq!(take(5), take(5));
        assert_ne!(take(5), take(6));
        assert_ne!(take(0), [0; 3]);
        // For the state 1: x ^= x << 25 gives 0x2000001, the rest changes
        // nothing above bit 0 except x >> 27, which is zero.
        assert_eq!(
            Rng::new(1).next_u64(),
            0x0200_0001_u64.wrapping_mul(0x2545_f491_4f6c_dd1d)
        );
    }

    /// @brief `below` stays in range.
    #[test]
    fn below_is_bounded() {
        let mut rng = Rng::new(3);
        assert!((0..1000).all(|_| rng.below(7) < 7));
        assert_eq!(rng.below(0), 0);
    }

    /// @brief The pool has both task sizes and the minimum address.
    #[test]
    fn pool_follows_the_limits() {
        let limits = LoadLimits {
            minimum_address: 4096,
            ..LoadLimits::default()
        };
        let pool = values(&limits);
        for value in [4095, 4096, 4097, TASK_SIZE_47, TASK_SIZE_56, 1 << 56] {
            assert!(pool.contains(&value), "{value:#x}");
        }
    }

    /// @brief The same seed gives the same bytes, and mutants differ from the base.
    #[test]
    fn mutants_are_deterministic() {
        let bases = vec![vec![0; 200]];
        let values = values(&LoadLimits::default());
        let make = || {
            let mut rng = Rng::new(9);
            (0..500)
                .map(|_| mutant(&bases, &values, &mut rng))
                .collect::<Vec<_>>()
        };
        let mutants = make();
        assert_eq!(mutants, make());
        assert!(mutants.iter().filter(|m| **m != bases[0]).count() > 250);
        assert!(mutants.iter().all(|m| m.len() <= 200));
    }
}
