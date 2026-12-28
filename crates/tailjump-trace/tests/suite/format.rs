/*
 * @file format.rs
 * @brief How a trace is written, and what is read.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief How a trace is written, and what is read.

use tailjump_trace::{Last, ReadError, Reader, Record, Writer, decode, encode};

use crate::support::{end, every_record, start};

/// @brief The file of every record. A change here is a change of the format.
const GOLDEN: &str = include_str!("every_record.jsonl");

/// @brief Writes a record as a line.
///
/// @param record The record.
///
/// @return The line.
fn line(record: &Record) -> String {
    let mut line = "what was there".to_owned();
    encode(record, &mut line);
    line
}

#[test]
fn every_record_is_written_as_it_was_published() {
    let text: String = every_record().iter().map(line).collect();
    assert_eq!(text, GOLDEN);
}

#[test]
fn what_is_read_is_what_was_written() {
    let mut reader = Reader::default();
    for (record, line) in every_record().iter().zip(GOLDEN.lines()) {
        assert_eq!(reader.line(line).as_ref(), Ok(record));
    }
    let checked = reader.finish();
    assert_eq!(checked.records, 13);
    assert_eq!(checked.end, Some(Last::End));
}

#[test]
fn a_trace_is_printable_ascii_whatever_it_says() {
    let hostile = "\u{1b}]8;;http://a\u{7}\u{9b}31m\u{202e}\u{7f}\0\r\n\"\\";
    let mut start = start();
    start.program = hostile.into();
    let record = Record::Start(start);
    let line = line(&record);
    let body = line.strip_suffix('\n').expect("a line feed");
    assert!(
        body.bytes().all(|byte| (b' '..=b'~').contains(&byte)),
        "{body}"
    );
    assert_eq!(decode(&line), Ok(record));
}

#[test]
fn the_hash_is_the_one_that_the_writer_gave() {
    let records = every_record();
    let mut writer = Writer::new(Vec::new(), 1 << 20, start());
    for record in &records[1..records.len() - 1] {
        writer.record(record);
    }
    let Ok((written, file)) = writer.finish(end());
    assert_eq!(file, GOLDEN.as_bytes());
    assert_eq!(written.bytes, GOLDEN.len() as u64);
    assert_eq!(written.records, 13);
    assert!(!written.cut);

    let mut reader = Reader::default();
    for line in GOLDEN.lines() {
        reader.line(line).expect("a record");
    }
    assert_eq!(reader.finish().hash, written.hash);
}

/// @brief The hash of some lines.
///
/// @param text The lines.
///
/// @return The hash.
fn hash(text: &str) -> String {
    let mut reader = Reader::default();
    for line in text.lines() {
        reader.line(line).expect("a record");
    }
    reader.finish().hash.to_string()
}

#[test]
fn the_hash_depends_on_what_is_said_and_not_on_how() {
    let usual = hash(GOLDEN);
    // A published value: a change breaks the hashes of the traces that exist.
    assert_eq!(usual, include_str!("every_record.sha256").trim());

    let spaced = GOLDEN.replace("\",\"", "\" ,\t\"");
    assert_ne!(spaced, GOLDEN);
    assert_eq!(hash(&spaced), usual);
    let reordered = GOLDEN.replace(
        "{\"type\":\"unmap\",\"start\":\"0x70000000\"",
        "{\"new\":[null,-1.5e3],\"start\":\"0x70000000\",\"type\":\"unmap\"",
    );
    assert_ne!(reordered, GOLDEN);
    assert_eq!(hash(&reordered), usual);
    // The limits only matter when they are reached.
    let limits = GOLDEN.replace("\"memory\":4096", "\"memory\":8192");
    assert_ne!(limits, GOLDEN);
    assert_eq!(hash(&limits), usual);

    for (from, to) in [
        ("0x3c\"", "0x3d\""),
        ("\"times\":4096", "\"times\":4095"),
        ("\"ENOENT\"", "\"EACCES\""),
        ("\"permissions\":\"rwx\"", "\"permissions\":\"rw-\""),
        ("\"error\":\"ENOENT\"", "\"other\":\"ENOENT\""),
        ("\"instructions\":2}", "\"instructions\":3}"),
        ("\"exit\":\"jump\"", "\"exit\":\"call\""),
    ] {
        let changed = GOLDEN.replace(from, to);
        assert_ne!(changed, GOLDEN, "{from}");
        assert_ne!(hash(&changed), usual, "{from}");
    }
}

#[test]
fn what_is_not_a_record_is_refused() {
    let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
    for (line, error) in [
        ("", ReadError::NotJson),
        ("[]", ReadError::NotJson),
        ("{} {}", ReadError::NotJson),
        ("{\"type\":\"cut\",}", ReadError::NotJson),
        ("{\"type\":\"cut\",\"limit\":01}", ReadError::NotJson),
        ("{\"type\":\"cut\",\"a\":\"\\ud800\"}", ReadError::NotJson),
        ("{\"type\":\"cut\",\"a\":\"\\u+123\"}", ReadError::NotJson),
        ("{\"type\":\"cut\",\"a\":\"\x01\"}", ReadError::NotJson),
        (&deep, ReadError::NotJson),
        ("{}", ReadError::Field("type")),
        ("{\"type\":\"dance\"}", ReadError::Type),
        ("{\"type\":\"cut\"}", ReadError::Field("limit")),
        ("{\"type\":\"cut\",\"limit\":-1}", ReadError::Field("limit")),
        (
            "{\"type\":\"cut\",\"limit\":1.0}",
            ReadError::Field("limit"),
        ),
        (
            "{\"type\":\"cut\",\"limit\":18446744073709551616}",
            ReadError::Field("limit"),
        ),
        (
            "{\"type\":\"unmap\",\"start\":\"0x+1\",\"end\":\"0x2\"}",
            ReadError::Field("start"),
        ),
        (
            "{\"type\":\"protect\",\"start\":\"0x1\",\"end\":\"0x2\",\"permissions\":\"xwr\"}",
            ReadError::Field("permissions"),
        ),
        (
            "{\"type\":\"start\",\"schema\":\"tailjump.trace/2\"}",
            ReadError::Schema,
        ),
        (
            "{\"type\":\"instruction\",\"address\":\"0x1\",\"bytes\":\"00000000000000000000000000000000\"}",
            ReadError::Field("bytes"),
        ),
        (
            "{\"type\":\"instruction\",\"address\":\"0x1\",\"bytes\":\"0\"}",
            ReadError::Field("bytes"),
        ),
        (
            "{\"type\":\"instruction\",\"address\":\"0x1\",\"bytes\":\"90\",\"registers\":{\"rax\":\"0x1\",\"rax\":\"0x1\"}}",
            ReadError::Field("registers"),
        ),
    ] {
        assert_eq!(decode(line), Err(error), "{line:.80}");
    }
}

#[test]
fn a_trace_has_a_start_and_nothing_after_its_end() {
    let lines: Vec<_> = GOLDEN.lines().collect();
    let mut reader = Reader::default();
    assert_eq!(reader.line(lines[1]), Err(ReadError::Order));
    reader.line(lines[0]).expect("the start");
    assert_eq!(reader.line(lines[0]), Err(ReadError::Order));
    // Without an end, whoever wrote it was interrupted.
    assert_eq!(reader.clone().finish().end, None);
    reader.line(lines[12]).expect("the end");
    assert_eq!(reader.line(lines[1]), Err(ReadError::AfterEnd));
    assert_eq!(reader.finish().records, 2);
}
