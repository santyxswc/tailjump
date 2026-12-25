/*
 * @file entropy.rs
 * @brief The entropy of each loadable segment.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief The entropy of each loadable segment.

use tailjump_elf::{Header, Segment};

use crate::build::{BASE, DATA, R, accept, file, load};

/// @brief Entropy reported for a segment with these contents.
///
/// @param data Bytes of the segment.
///
/// @return Bits per byte, or `None` if it was not measured.
fn of(data: &[u8]) -> Option<f64> {
    let segment = load(DATA, data.len() as u64, R);
    accept(&file(Header::default(), &[segment], data)).segments[0].entropy
}

#[test]
fn known_contents_have_known_entropy() {
    let every_value: Vec<u8> = (0..=255).collect();
    assert_eq!(of(&[0; 4096]), Some(0.0));
    assert_eq!(of(&every_value), Some(8.0));
    assert_eq!(of(&every_value.repeat(16)), Some(8.0));
    assert_eq!(of(b"abababab"), Some(1.0));
    // 1/4 * log2(4) + 3/4 * log2(4/3) = 0.8113
    assert_eq!(of(b"aaab"), Some(0.81));
}

#[test]
fn only_bytes_of_loadable_segments_in_the_file_count() {
    let mut past_the_end = load(DATA, 0x10_0000, R);
    let outside = load(0x10_0000, 16, R);
    let empty = load(DATA, 0, R);
    let note = Segment {
        p_type: 4,
        ..load(DATA, 4, R)
    };
    let wrapping = load(DATA, u64::MAX, R);
    past_the_end.p_vaddr = BASE;
    let file = file(
        Header::default(),
        &[past_the_end, outside, empty, note, wrapping],
        b"abab",
    );
    let entropy: Vec<_> = accept(&file).segments.iter().map(|s| s.entropy).collect();
    assert_eq!(entropy, [Some(1.0), None, None, None, Some(1.0)]);
}

/// @brief Measuring each segment on its own would read almost 5 GB here.
#[test]
fn many_segments_over_the_whole_file_are_measured_in_one_pass() {
    let header = Header {
        e_phnum: 1170,
        ..Header::default()
    };
    let mut file = header.to_bytes().to_vec();
    let size = 4 << 20;
    for start in 0..1170 {
        file.extend(load(start, size - start, R).to_bytes());
    }
    file.resize(usize::try_from(size).expect("small"), 0);
    let inspection = accept(&file);
    assert_eq!(inspection.segments.len(), 1170);
    assert!(inspection.segments.iter().all(|s| s.entropy.is_some()));
}
