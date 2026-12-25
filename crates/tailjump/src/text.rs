/*
 * @file text.rs
 * @brief Escapes text that a hostile file controls.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Escapes text that a hostile file controls.

use std::fmt::{self, Write as _};

use serde::{Serialize, Serializer};

/// @brief Text read from the file, kept as the bytes it had there.
///
/// The bytes can be terminal control sequences or invalid UTF-8. They only
/// leave this type through [`escape_data`], both in `Display` and in the
/// serialized report, unless [`FileText::as_bytes`] is called on purpose.
///
/// ```
/// use tailjump::FileText;
///
/// let path = FileText::new(b"/lib\x1b[31m\n\xff");
/// assert_eq!(path.to_string(), r"/lib\x1b[31m\x0a\xff");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FileText(Vec<u8>);

impl FileText {
    /// @brief Copies bytes of the file.
    ///
    /// @param bytes The bytes, with any content.
    ///
    /// @return The text.
    #[must_use]
    pub fn new(bytes: &[u8]) -> Self {
        Self(bytes.to_vec())
    }

    /// @brief Gives the bytes as they are in the file.
    ///
    /// @return The bytes, not escaped.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Display for FileText {
    /// @brief Writes the escaped text.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(&escape_data(&self.0))
    }
}

impl Serialize for FileText {
    /// @brief Serializes the escaped text as a string.
    ///
    /// @param serializer Destination.
    ///
    /// @return What the serializer returns.
    ///
    /// @retval `Err(S::Error)` The serializer failed.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&escape_data(&self.0))
    }
}

/// @brief Escapes a value controlled by a hostile file, for use inside a line.
///
/// Printable characters are kept. Every other byte becomes `\xNN`, and so does
/// the backslash, so that the original bytes can be recovered and a file cannot
/// fake an escape.
///
/// @param bytes Any bytes.
///
/// @return Printable text without line breaks.
///
/// ```
/// assert_eq!(tailjump::escape_data(b"a\nb\\c"), r"a\x0ab\x5cc");
/// ```
#[must_use]
pub fn escape_data(bytes: &[u8]) -> String {
    escape(bytes, |c| c != '\\' && is_printable(c))
}

/// @brief Escapes complete text on its way to a terminal.
///
/// It is the last barrier, for text that is already formatted: it keeps line
/// feeds and backslashes, and does not change what [`escape_data`] returns.
///
/// @param bytes Any bytes.
///
/// @return Text whose only control character is the line feed.
///
/// ```
/// assert_eq!(tailjump::escape_text(b"a\x1b[2J\\\n"), "a\\x1b[2J\\\n");
/// ```
#[must_use]
pub fn escape_text(bytes: &[u8]) -> String {
    escape(bytes, |c| c == '\n' || is_printable(c))
}

/// @brief Replaces what is not kept with the `\xNN` form of its bytes.
///
/// @param bytes Any bytes.
///
/// @param keep Tells whether a character stays as it is.
///
/// @return The escaped text.
fn escape(bytes: &[u8], keep: impl Fn(char) -> bool) -> String {
    let mut text = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        for c in chunk.valid().chars() {
            if keep(c) {
                text.push(c);
            } else {
                push_escaped(&mut text, c.encode_utf8(&mut [0; 4]).as_bytes());
            }
        }
        push_escaped(&mut text, chunk.invalid());
    }
    text
}

/// @brief Appends bytes in the `\xNN` form.
///
/// @param text Receives the escapes.
///
/// @param bytes The bytes.
fn push_escaped(text: &mut String, bytes: &[u8]) {
    for byte in bytes {
        // Writing to a String cannot fail.
        let _ = write!(text, "\\x{byte:02x}");
    }
}

/// @brief Tells whether a character is visible and harmless in a terminal.
///
/// Outside ASCII the answer is that of [`char::escape_debug`]. It escapes
/// control and format characters, among them the ones that reverse the
/// direction of the text, and combining marks.
///
/// @param c The character.
///
/// @return `true` for printable characters and the ASCII space.
fn is_printable(c: char) -> bool {
    if c.is_ascii() {
        c == ' ' || c.is_ascii_graphic()
    } else {
        c.escape_debug().next() == Some(c)
    }
}
