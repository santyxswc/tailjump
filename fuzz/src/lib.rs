/*
 * @file lib.rs
 * @brief Checks shared by the fuzz targets, written without the code under test.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Checks shared by the fuzz targets.
//!
//! What is read here from the raw bytes does not go through the decoders of
//! `tailjump-elf`, so that a mistake in them cannot confirm itself.

use std::path::Path;
use std::process::ExitCode;
use std::{env, fs, io};

use tailjump_elf::{Header, Refusal, Segment};

/// @brief Reads a little-endian field.
///
/// @param bytes Where to read.
///
/// @param at Offset of the field.
///
/// @param size Size of the field, at most 8.
///
/// @return The value.
///
/// @pre The field is inside `bytes`.
#[must_use]
pub fn field(bytes: &[u8], at: usize, size: usize) -> u64 {
    bytes[at..at + size]
        .iter()
        .rev()
        .fold(0, |value, byte| (value << 8) | u64::from(*byte))
}

/// @brief The first 64 bytes of a file as the kernel sees them.
///
/// @param file Contents of the file.
///
/// @return The bytes, with zeros for those that a short file does not have.
#[must_use]
pub fn kernel_header(file: &[u8]) -> [u8; Header::SIZE] {
    let mut out = [0; Header::SIZE];
    let length = file.len().min(Header::SIZE);
    out[..length].copy_from_slice(&file[..length]);
    out
}

/// @brief Asserts that a refusal reports what the file really says.
///
/// @param file The refused file.
///
/// @param refusal What `parse` returned for it.
pub fn check_refusal(file: &[u8], refusal: &Refusal) {
    let header = kernel_header(file);
    let length = file.len() as u64;
    assert!(
        matches!(refusal.errno().code(), 5 | 8 | 22),
        "undocumented errno"
    );
    match *refusal {
        Refusal::BadMagic { found } => assert_eq!(found, header[..4]),
        Refusal::UnsupportedType { value } => assert_eq!(u64::from(value), field(&header, 16, 2)),
        Refusal::UnsupportedMachine { value } => {
            assert_eq!(u64::from(value), field(&header, 18, 2));
        }
        Refusal::SegmentEntrySize { value } => {
            assert_eq!(u64::from(value), field(&header, 54, 2));
        }
        Refusal::SegmentCount { value } => assert_eq!(u64::from(value), field(&header, 56, 2)),
        Refusal::SegmentTableOutsideFile {
            offset,
            size,
            file_size,
        } => {
            assert_eq!(offset, field(&header, 32, 8));
            assert_eq!(size, field(&header, 56, 2) * Segment::SIZE as u64);
            assert_eq!(file_size, length);
            assert!(offset.checked_add(size).is_none_or(|end| end > length));
        }
        _ => {}
    }
}

/// @brief Asserts that a value can be shown in a terminal as it is.
///
/// @param value Anything that the parser reports.
pub fn check_text(value: &(impl std::fmt::Display + std::fmt::Debug)) {
    for text in [value.to_string(), format!("{value:?}")] {
        assert_ne!(text, "");
        assert!(!text.chars().any(char::is_control), "{text:?}");
    }
}

/// @brief Writes seeds into a directory, which is created if needed.
///
/// @param directory Destination.
///
/// @param seeds Names and contents.
///
/// @return Nothing.
///
/// @retval `Err(_)` The directory or a file cannot be written.
fn write_seeds(directory: &Path, seeds: &[(String, Vec<u8>)]) -> io::Result<()> {
    fs::create_dir_all(directory)?;
    for (name, bytes) in seeds {
        fs::write(directory.join(name), bytes)?;
    }
    Ok(())
}

/// @brief Body of the programs that generate a corpus: writes seeds into the
/// directory given as the only argument.
///
/// @param seeds Names and contents.
///
/// @return Failure without that argument or if a file cannot be written.
pub fn seeds_main(seeds: &[(String, Vec<u8>)]) -> ExitCode {
    let mut arguments = env::args_os().skip(1);
    let (Some(directory), None) = (arguments.next(), arguments.next()) else {
        eprintln!("usage: seeds DIRECTORY");
        return ExitCode::FAILURE;
    };
    match write_seeds(Path::new(&directory), seeds) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("seeds: {error}");
            ExitCode::FAILURE
        }
    }
}
