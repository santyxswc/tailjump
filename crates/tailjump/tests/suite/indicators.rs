/*
 * @file indicators.rs
 * @brief Each indicator appears for its reason and only for it.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Each indicator appears for its reason and only for it.

use tailjump::{HIGH_ENTROPY, Hex, Value};
use tailjump_elf::{Header, Segment};

use crate::build::{BASE, DATA, R, RWX, RX, accept, file, kinds, load, with_sections};

/// @brief The indicators of a file, by name.
///
/// @param file Contents of a file that must be accepted.
///
/// @return The names, in the order of the report.
fn found(file: &[u8]) -> Vec<&'static str> {
    kinds(&accept(file).indicators)
}

#[test]
fn an_ordinary_program_has_none() {
    let segments = [load(0, 0x100, R), load(DATA, 16, RX), load(2 * DATA, 16, R)];
    let file = file(with_sections(BASE + DATA), &segments, &[0x90; 0x1010]);
    assert_eq!(found(&file), [""; 0]);
}

#[test]
fn a_missing_section_table_is_reported() {
    let file = file(Header::default(), &[load(0, 0x100, RX)], b"");
    assert_eq!(found(&file), ["no_section_table"]);
}

#[test]
fn entropy_is_reported_from_the_threshold_on() {
    // n values that occur equally often have log2(n) bits: 147 is the first
    // count that reaches 7.2.
    for (values, expected) in [(146, 0), (147, 1), (255, 1)] {
        let data: Vec<u8> = (0..values).collect();
        let segments = [
            load(DATA, u64::from(values), R),
            // The same bytes in a segment that is not loaded do not count.
            Segment {
                p_type: 4,
                ..load(DATA, u64::from(values), R)
            },
        ];
        let inspection = accept(&file(with_sections(0), &segments, &data));
        assert_eq!(inspection.indicators.len(), expected, "{values} values");
        for indicator in inspection.indicators {
            assert_eq!(indicator.kind, "high_entropy");
            assert_eq!(indicator.values[0], ("segment", Value::Number(0)));
            let Value::Decimal(bits) = indicator.values[1].1 else {
                panic!("the entropy is a decimal");
            };
            assert!(bits >= HIGH_ENTROPY);
            assert!(indicator.message.contains(&format!("{bits:.2}")));
        }
    }
}

#[test]
fn a_writable_and_executable_segment_is_reported() {
    let stack = Segment {
        p_type: 0x6474_e551,
        p_flags: RWX,
        ..Segment::default()
    };
    let inspection = accept(&file(with_sections(0), &[load(0, 0x100, RWX), stack], b""));
    // An executable stack is an anomaly and says nothing about packing.
    assert_eq!(kinds(&inspection.indicators), ["writable_and_executable"]);
    assert_eq!(
        kinds(&inspection.anomalies)
            .iter()
            .filter(|kind| **kind == "writable_and_executable")
            .count(),
        2
    );
}

#[test]
fn the_first_upx_mark_is_reported() {
    let contents = b"..UPX?.UPX!..UPX!";
    let inspection = accept(&file(with_sections(0), &[load(0, 0x100, R)], contents));
    assert_eq!(kinds(&inspection.indicators), ["upx_magic"]);
    assert_eq!(
        inspection.indicators[0].values,
        [("offset", Value::Hex(Hex(DATA + 7)))]
    );
}

#[test]
fn an_entry_point_in_the_last_segment_is_reported() {
    let (low, high) = (load(0, 0x100, RX), load(DATA, 16, RX));
    let entry = with_sections(BASE + DATA + 15);
    assert_eq!(
        found(&file(entry, &[low, high], &[0; 16])),
        ["entry_in_last_segment"]
    );
    // The order of the addresses counts, not that of the table.
    assert_eq!(
        found(&file(entry, &[high, low], &[0; 16])),
        ["entry_in_last_segment"]
    );
    // With one segment there is no other place to be in.
    assert_eq!(found(&file(entry, &[high], &[0; 16])), [""; 0]);
    // Past the end, and in the first one.
    for address in [BASE + DATA + 16, BASE] {
        assert_eq!(
            found(&file(with_sections(address), &[low, high], &[0; 16])),
            [""; 0]
        );
    }
}
