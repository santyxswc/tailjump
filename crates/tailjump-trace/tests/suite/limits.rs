/*
 * @file limits.rs
 * @brief A trace that reaches its limit, and a sink that fails.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief A trace that reaches its limit, and a sink that fails.

use tailjump_trace::{Last, Reader, Record, Sink, Writer, Written};

use crate::support::{end, start};

/// @brief Writes a trace with many records.
///
/// @param limit The most bytes.
///
/// @param records How many.
///
/// @return What was written, and the file.
fn trace(limit: u64, records: u64) -> (Written, String) {
    let mut writer = Writer::new(Vec::new(), limit, start());
    for index in 0..records {
        let record = Record::Unmap {
            start: index << 12,
            end: (index + 1) << 12,
        };
        writer.record(&record);
    }
    let Ok((written, file)) = writer.finish(end());
    (written, String::from_utf8(file).expect("ASCII"))
}

#[test]
fn a_trace_never_has_more_bytes_than_its_limit() {
    let (whole, _) = trace(u64::MAX, 100);
    assert!(!whole.cut);
    for limit in 1000..whole.bytes + 300 {
        let (written, file) = trace(limit, 100);
        assert!(written.bytes <= limit, "{limit}: {}", written.bytes);
        assert_eq!(written.bytes, file.len() as u64);
        let mut reader = Reader::default();
        for line in file.lines() {
            reader.line(line).expect("a record");
        }
        let checked = reader.finish();
        assert_eq!(checked.hash, written.hash);
        assert_eq!(checked.records, written.records);
        let last = if written.cut { Last::Cut } else { Last::End };
        assert_eq!(checked.end, Some(last), "{limit}");
        if written.cut {
            assert!(file.ends_with(&format!("{{\"type\":\"cut\",\"limit\":{limit}}}\n")));
        } else {
            assert_eq!(written.hash, whole.hash);
        }
    }
}

#[test]
fn the_first_and_the_last_record_are_always_there() {
    let (written, file) = trace(0, 100);
    assert!(written.cut);
    assert_eq!(written.records, 2);
    assert_eq!(file.lines().count(), 2);
    // Without anything in between there is nothing to cut.
    let (written, _) = trace(0, 0);
    assert!(!written.cut);
    assert_eq!(written.records, 2);
}

/// @brief A sink that takes some lines and then fails.
struct Broken(u32);

impl Sink for Broken {
    type Error = &'static str;

    /// @brief Counts the line.
    ///
    /// @param _line Not used.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(&str)` It had enough.
    fn line(&mut self, _line: &str) -> Result<(), &'static str> {
        self.0 = self.0.checked_sub(1).ok_or("no space left")?;
        Ok(())
    }
}

#[test]
fn an_error_of_the_sink_is_not_lost() {
    for lines in 0..3 {
        let mut writer = Writer::new(Broken(lines), 1 << 20, start());
        writer.record(&Record::Unmap { start: 0, end: 1 });
        assert_eq!(writer.is_open(), lines >= 2);
        assert_eq!(writer.finish(end()).err(), Some("no space left"));
    }
}
