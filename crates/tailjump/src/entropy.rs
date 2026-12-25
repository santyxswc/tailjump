/*
 * @file entropy.rs
 * @brief Measures the entropy of many parts of a file in one pass.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Measures the entropy of many parts of a file in one pass.

use std::collections::BTreeMap;
use std::ops::Range;

/// @brief How often each byte value occurs.
type Histogram = [u64; 256];

/// @brief Computes the Shannon entropy of several ranges of a file.
///
/// The file is read once, however many ranges there are and however much they
/// overlap. A hostile file can declare 1170 segments that all cover the whole
/// file, and measuring them one by one would take minutes.
///
/// @param file Contents of the whole file.
///
/// @param ranges The ranges. What is outside the file is not counted.
///
/// @return Bits per byte for each range, rounded to two decimals, or `None` for
/// a range without bytes in the file.
pub(crate) fn of_ranges(file: &[u8], ranges: &[Range<usize>]) -> Vec<Option<f64>> {
    // What was counted from the start of the file up to each end of a range.
    let mut counted: BTreeMap<usize, Histogram> = ranges
        .iter()
        .flat_map(|range| [range.start, range.end])
        .map(|position| (position, [0; 256]))
        .collect();
    let mut running = [0; 256];
    let mut done = 0;
    for (position, histogram) in &mut counted {
        for byte in file.get(done..*position).unwrap_or_default() {
            if let Some(count) = running.get_mut(usize::from(*byte)) {
                *count = u64::saturating_add(*count, 1);
            }
        }
        done = *position;
        *histogram = running;
    }
    ranges
        .iter()
        .map(|range| {
            let (before, after) = (counted.get(&range.start)?, counted.get(&range.end)?);
            let mut inside = *after;
            for (count, earlier) in inside.iter_mut().zip(before) {
                *count = count.saturating_sub(*earlier);
            }
            entropy(&inside)
        })
        .collect()
}

/// @brief Computes the Shannon entropy of a histogram.
///
/// @param histogram How often each byte value occurs.
///
/// @return Bits per byte, rounded to two decimals, or `None` if it is empty.
#[expect(
    clippy::cast_precision_loss,
    clippy::as_conversions,
    reason = "counts below 2^53 are exact, and no file is that large"
)]
fn entropy(histogram: &Histogram) -> Option<f64> {
    let total: u64 = histogram.iter().sum();
    if total == 0 {
        return None;
    }
    let total = total as f64;
    let bits: f64 = histogram
        .iter()
        .filter(|count| **count != 0)
        .map(|count| {
            let count = *count as f64;
            count / total * (total / count).log2()
        })
        .sum();
    Some((bits * 100.0).round() / 100.0)
}
