/*
 * @file output.rs
 * @brief Writes to the terminal without letting control sequences through.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Writes to the terminal without letting control sequences through.

use std::io::{self, BufWriter, ErrorKind, Write};

use tailjump::escape_text;

use crate::exit::Exit;

/// @brief A writer that escapes everything a terminal could interpret.
///
/// Printable characters and line feeds pass. Every other byte is written as
/// `\xNN`, so that ESC becomes `\x1b`. All the output of the program goes
/// through this type. JSON does too: its strings are escaped before, so nothing
/// in it changes.
///
/// @note A character of several bytes that is split between two calls to
/// `write` is escaped. The formatting macros never split one.
pub struct EscapingWriter<W: Write> {
    /// @brief Destination of the escaped text.
    inner: W,
}

impl<W: Write> EscapingWriter<W> {
    /// @brief Wraps a writer.
    ///
    /// @param inner Destination of the escaped text.
    ///
    /// @return The writer.
    pub const fn new(inner: W) -> Self {
        Self { inner }
    }
}

impl<W: Write> Write for EscapingWriter<W> {
    /// @brief Escapes and writes all the bytes.
    ///
    /// @param buf The bytes.
    ///
    /// @return The number of bytes taken, always all of them.
    ///
    /// @retval `Err(io::Error)` The destination failed.
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.inner.write_all(escape_text(buf).as_bytes())?;
        Ok(buf.len())
    }

    /// @brief Flushes the destination.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(io::Error)` The destination failed.
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// @brief Writes text to the standard output.
///
/// A reader that closes the pipe, such as `head -1`, has what it wanted, so that
/// is not an error.
///
/// @param text The text, with its final line feed.
///
/// @return Nothing.
///
/// @retval `Err(io::Error)` The output cannot be written.
pub fn print(text: &str) -> io::Result<()> {
    let mut out = EscapingWriter::new(io::stdout().lock());
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Err(error) if error.kind() == ErrorKind::BrokenPipe => Ok(()),
        result => result,
    }
}

/// @brief Writes a report as one indented JSON object and a line feed.
///
/// @param report The report.
///
/// @return Nothing.
///
/// @retval `Err(io::Error)` The report cannot be serialized or written.
pub fn print_json(report: &impl serde::Serialize) -> io::Result<()> {
    let mut json = serde_json::to_string_pretty(report)?;
    json.push('\n');
    print(&json)
}

/// @brief Size of the buffer of [`stream`] in bytes.
const BUFFER: usize = 1 << 16;

/// @brief Writes to the standard output little by little, for what is too long
/// to be kept in memory.
///
/// A closed pipe is not an error, as in [`print`], and it ends the writing.
///
/// @param write Writes everything. It must return the first error it gets.
///
/// @return Nothing.
///
/// @retval `Err(io::Error)` The output cannot be written.
pub fn stream(write: impl FnOnce(&mut dyn Write) -> io::Result<()>) -> io::Result<()> {
    let mut out = BufWriter::with_capacity(BUFFER, EscapingWriter::new(io::stdout().lock()));
    match write(&mut out).and_then(|()| out.flush()) {
        Err(error) if error.kind() == ErrorKind::BrokenPipe => Ok(()),
        result => result,
    }
}

/// @brief Writes text to the standard error.
///
/// @param text The text, with its final line feed.
pub fn print_error(text: &str) {
    // There is nowhere left to report a failure of the standard error.
    let _ = EscapingWriter::new(io::stderr().lock()).write_all(text.as_bytes());
}

/// @brief Reports an error in one line of the standard error.
///
/// @param message What happened. Its line breaks become spaces.
pub fn complain(message: &str) {
    let lines: Vec<_> = message.lines().map(str::trim).collect();
    print_error(&format!("tailjump: {}\n", lines.join(" ")));
}

/// @brief Decides the exit code after writing the output.
///
/// @param written Result of writing.
///
/// @param exit Exit code if it was written.
///
/// @return `exit`, or [`Exit::Failure`] after reporting the error.
pub fn finish(written: io::Result<()>, exit: Exit) -> Exit {
    match written {
        Ok(()) => exit,
        Err(error) => {
            complain(&format!("cannot write the output: {error}"));
            Exit::Failure
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// @brief What reaches the terminal for some bytes.
    fn shown(bytes: &[u8]) -> io::Result<String> {
        let mut out = EscapingWriter::new(Vec::new());
        out.write_all(bytes)?;
        out.flush()?;
        String::from_utf8(out.inner).map_err(io::Error::other)
    }

    #[test]
    fn printable_text_and_line_feeds_pass() -> io::Result<()> {
        let text = "a \\ ~ 'x' \"y\"\nñ 漢 é\n";
        assert_eq!(shown(text.as_bytes())?, text);
        Ok(())
    }

    #[test]
    fn terminal_controls_are_escaped() -> io::Result<()> {
        let cases: [(&[u8], &str); 11] = [
            // Colour, clear the screen, move the cursor.
            (b"\x1b[31mred\x1b[0m", r"\x1b[31mred\x1b[0m"),
            (b"\x1b[2J\x1b[H", r"\x1b[2J\x1b[H"),
            // OSC 8 hyperlink, ended with ST and with BEL.
            (
                b"\x1b]8;;http://a\x1b\\text\x1b]8;;\x07",
                r"\x1b]8;;http://a\x1b\text\x1b]8;;\x07",
            ),
            (b"ok\rno", r"ok\x0dno"),
            (b"a\0b", r"a\x00b"),
            (b"\x07\x08\t\x7f", r"\x07\x08\x09\x7f"),
            // Invalid UTF-8: a stray byte that is CSI in Latin-1, a cut one.
            (b"\x9b31m\xff", r"\x9b31m\xff"),
            (b"\xe6\xbc", r"\xe6\xbc"),
            // The same CSI as a valid character.
            ("\u{9b}31m".as_bytes(), r"\xc2\x9b31m"),
            // Right-to-left override, and a line separator.
            ("\u{202e}gpj".as_bytes(), r"\xe2\x80\xaegpj"),
            ("\u{2028}".as_bytes(), r"\xe2\x80\xa8"),
        ];
        for (bytes, expected) in cases {
            assert_eq!(shown(bytes)?, expected);
        }
        Ok(())
    }

    #[test]
    fn every_single_byte_is_harmless() -> io::Result<()> {
        for byte in 0..=u8::MAX {
            let text = shown(&[byte])?;
            assert!(
                text.bytes()
                    .all(|b| b == b'\n' || (0x20..0x7f).contains(&b)),
                "{byte:#x} gives {text:?}"
            );
        }
        Ok(())
    }
}
