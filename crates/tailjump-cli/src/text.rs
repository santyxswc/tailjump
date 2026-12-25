/*
 * @file text.rs
 * @brief Lays out the description of a file as text.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Lays out the description of a file as text.

use std::fmt;

use tailjump::{Finding, Inspection, SegmentSummary, Verdict};

/// @brief The text form of an inspection.
pub struct Report<'a> {
    /// @brief Name of the file, already escaped.
    pub name: &'a str,
    /// @brief What is known about the file.
    pub inspection: &'a Inspection,
}

impl fmt::Display for Report<'_> {
    /// @brief Writes the report, with a line feed at the end.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Inspection {
            format,
            os,
            arch,
            file_size,
            header,
            segments,
            interpreter,
            verdict,
            anomalies,
            indicators,
            ..
        } = self.inspection;
        writeln!(f, "file         {}", self.name)?;
        writeln!(f, "format       {format} {os} {arch}")?;
        writeln!(f, "size         {file_size} bytes")?;
        writeln!(f, "type         {}", header.file_type)?;
        writeln!(f, "entry        {}", header.entry)?;
        writeln!(
            f,
            "headers      {} program, {} section",
            header.program_headers, header.section_headers
        )?;
        match interpreter {
            Some(path) => writeln!(f, "interpreter  {path}")?,
            None => writeln!(f, "interpreter  none")?,
        }
        match verdict {
            Verdict::Runs { message } => writeln!(f, "verdict      runs: {message}")?,
            Verdict::KilledWhileLoading { reason } => {
                writeln!(f, "verdict      killed while loading: {}", reason.message)?;
            }
        }
        writeln!(f, "\nsegments")?;
        write_segments(f, segments)?;
        writeln!(
            f,
            "\nanomalies (malformed or unusual, ignored by the kernel)"
        )?;
        write_findings(f, anomalies)?;
        writeln!(f, "\nindicators (evidence of packing, not proof)")?;
        write_findings(f, indicators)
    }
}

/// @brief Writes the program headers as an aligned table.
///
/// @param f Destination.
///
/// @param segments The program headers.
///
/// @return The result of writing.
///
/// @retval `Err(fmt::Error)` The destination failed.
fn write_segments(f: &mut fmt::Formatter<'_>, segments: &[SegmentSummary]) -> fmt::Result {
    let titles = [
        "#", "kind", "flags", "offset", "address", "file", "memory", "align", "entropy",
    ];
    let rows: Vec<[String; 9]> = std::iter::once(titles.map(str::to_owned))
        .chain(segments.iter().map(|segment| {
            [
                segment.index.to_string(),
                segment.kind.clone(),
                segment.flags.clone(),
                segment.offset.to_string(),
                segment.address.to_string(),
                segment.file_size.to_string(),
                segment.memory_size.to_string(),
                segment.alignment.to_string(),
                segment
                    .entropy
                    .map_or_else(|| "-".to_owned(), |bits| format!("{bits:.2}")),
            ]
        }))
        .collect();
    let mut widths = [0; 9];
    for row in &rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = cell.len().max(*width);
        }
    }
    for row in &rows {
        for (column, (cell, width)) in row.iter().zip(widths).enumerate() {
            // The kind and the flags are words; the rest are numbers.
            if matches!(column, 1 | 2) {
                write!(f, "  {cell:<width$}")?;
            } else {
                write!(f, "  {cell:>width$}")?;
            }
        }
        writeln!(f)?;
    }
    Ok(())
}

/// @brief Writes findings, one in each line, with their names aligned.
///
/// @param f Destination.
///
/// @param findings The findings.
///
/// @return The result of writing.
///
/// @retval `Err(fmt::Error)` The destination failed.
fn write_findings(f: &mut fmt::Formatter<'_>, findings: &[Finding]) -> fmt::Result {
    if findings.is_empty() {
        return writeln!(f, "  none");
    }
    let width = findings.iter().map(|finding| finding.kind.len()).max();
    let width = width.unwrap_or_default();
    for finding in findings {
        writeln!(f, "  {:<width$}  {}", finding.kind, finding.message)?;
    }
    Ok(())
}
