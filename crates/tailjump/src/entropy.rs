/*
 * @file entropy.rs
 * @brief Measures the entropy of parts of a file, and finds compressed data.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Measures the entropy of parts of a file, and finds compressed data.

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

/// @brief Size of the window that slides over the code, in bytes.
///
/// The entropy of a whole segment mixes the packed data with the code that
/// unpacks it. A window is measured where the data is. With 512 bytes, data
/// that does not compress gives about 7.6 bits per byte. Compiled code without
/// embedded data stayed below 6.8 in every program that was measured.
pub const COMPRESSED_WINDOW: usize = 512;

/// @brief Entropy from which a window counts as compressed, in bits per byte.
///
/// It is not [`crate::HIGH_ENTROPY`], which is for whole segments: a short
/// window reaches lower values than a long one with the same kind of data.
pub const COMPRESSED_ENTROPY: f64 = 7.0;

/// @brief Distance between the starts of two windows, in bytes.
const STEP: usize = 64;

/// @brief One, in the fixed-point numbers of [`compressed_run`].
const SCALE: f64 = 1_048_576.0;

/// @brief What the sliding window found.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct CompressedRun {
    /// @brief Highest entropy of a window, rounded to two decimals. `None` if
    /// there are fewer bytes than a window has.
    pub highest: Option<f64>,
    /// @brief Position of the first byte of the longest run.
    pub start: usize,
    /// @brief Size of the longest run of windows that are all compressed, or 0.
    pub size: usize,
}

/// @brief Finds the longest stretch of bytes that looks compressed or encrypted.
///
/// The sums are kept in integers, so the result does not depend on the order of
/// the additions, and each byte costs the same whatever the file holds.
///
/// @param bytes The bytes.
///
/// @return The highest entropy, and the longest run of consecutive windows with
/// [`COMPRESSED_ENTROPY`] or more. On equal sizes it is the first one.
pub(crate) fn compressed_run(bytes: &[u8]) -> CompressedRun {
    let costs = costs();
    let cost = |count: usize| costs.get(count).copied().unwrap_or_default();
    // With n bytes in the window the entropy is log2(n) - sum / n, where the
    // sum is that of count * log2(count): the lower the sum, the higher it is.
    let limit = fixed((WINDOW_BITS - COMPRESSED_ENTROPY) * WINDOW_SIZE);
    let mut counts = [0_usize; 256];
    let mut sum = 0_u64;
    let mut lowest = None;
    let mut run: Option<usize> = None;
    let mut found = CompressedRun::default();

    for (at, byte) in bytes.iter().enumerate() {
        if let Some(count) = counts.get_mut(usize::from(*byte)) {
            let next = count.saturating_add(1);
            sum = sum.saturating_add(cost(next)).saturating_sub(cost(*count));
            *count = next;
        }
        let end = at.saturating_add(1);
        let Some(start) = end.checked_sub(COMPRESSED_WINDOW) else {
            continue;
        };
        if start.is_multiple_of(STEP) {
            lowest = Some(lowest.map_or(sum, |least: u64| least.min(sum)));
            if sum <= limit {
                let first = *run.get_or_insert(start);
                let size = end.saturating_sub(first);
                if size > found.size {
                    found.start = first;
                    found.size = size;
                }
            } else {
                run = None;
            }
        }
        // The first byte of this window is not in the next one.
        if let Some(count) = bytes
            .get(start)
            .and_then(|byte| counts.get_mut(usize::from(*byte)))
        {
            let next = count.saturating_sub(1);
            sum = sum.saturating_add(cost(next)).saturating_sub(cost(*count));
            *count = next;
        }
    }
    found.highest = lowest.map(|sum| {
        let bits = WINDOW_BITS - float(sum) / SCALE / WINDOW_SIZE;
        (bits * 100.0).round() / 100.0
    });
    found
}

/// @brief [`COMPRESSED_WINDOW`] as a real number.
const WINDOW_SIZE: f64 = 512.0;

/// @brief Base-2 logarithm of [`COMPRESSED_WINDOW`].
const WINDOW_BITS: f64 = 9.0;

/// @brief Computes `count * log2(count)` for every count a window can have.
///
/// @return The values in fixed point, by count.
fn costs() -> Vec<u64> {
    let mut costs = vec![0];
    let mut count = 0.0;
    for _ in 0..COMPRESSED_WINDOW {
        count += 1.0;
        costs.push(fixed(count * f64::log2(count)));
    }
    costs
}

/// @brief Converts to fixed point.
///
/// @param value A number between 0 and a few thousand.
///
/// @return The number times [`SCALE`], rounded.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::as_conversions,
    reason = "the values are positive and far below 2^53"
)]
fn fixed(value: f64) -> u64 {
    (value * SCALE).round() as u64
}

/// @brief Converts an integer to a real number.
///
/// @param value An integer below 2^53.
///
/// @return The same value.
#[expect(
    clippy::cast_precision_loss,
    clippy::as_conversions,
    reason = "a sum is at most 9 * 512 * 2^20"
)]
const fn float(value: u64) -> f64 {
    value as f64
}
