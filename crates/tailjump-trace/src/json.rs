/*
 * @file json.rs
 * @brief The JSON of a trace: writes objects, and reads lines.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The JSON of a trace: writes objects, and reads lines.
//!
//! It is small on purpose. What is written has only printable ASCII, and what
//! is read is any JSON with a limit of nesting.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write as _};

/// @brief The most levels of nesting that are read. A trace has three.
const DEEPEST: u8 = 8;

/// @brief The digits.
const DIGITS: &[u8; 16] = b"0123456789abcdef";

/// @brief Writes an object at the end of a text, member by member.
pub struct Object<'a> {
    /// @brief The text.
    text: &'a mut String,
    /// @brief Whether it has no members yet.
    empty: bool,
}

impl<'a> Object<'a> {
    /// @brief Opens an object.
    ///
    /// @param\[in,out\] text Where to write it.
    ///
    /// @return The object.
    pub fn new(text: &'a mut String) -> Self {
        text.push('{');
        Self { text, empty: true }
    }

    /// @brief Closes it.
    pub fn close(self) {
        self.text.push('}');
    }

    /// @brief Writes the name of a member.
    ///
    /// @param name The name, which needs no escapes.
    ///
    /// @return Where to write the value.
    fn name(&mut self, name: &str) -> &mut String {
        if !self.empty {
            self.text.push(',');
        }
        self.empty = false;
        self.text.push('"');
        self.text.push_str(name);
        self.text.push_str("\":");
        self.text
    }

    /// @brief Adds a number.
    ///
    /// @param name The name.
    ///
    /// @param value The number.
    pub fn number(&mut self, name: &str, value: u64) {
        // Writing to a String cannot fail.
        let _ = write!(self.name(name), "{value}");
    }

    /// @brief Adds a string.
    ///
    /// @param name The name.
    ///
    /// @param value The string, with any content.
    pub fn text(&mut self, name: &str, value: &str) {
        push_string(self.name(name), value);
    }

    /// @brief Adds a string if there is one.
    ///
    /// @param name The name.
    ///
    /// @param value The string.
    pub fn maybe_text(&mut self, name: &str, value: Option<&str>) {
        if let Some(value) = value {
            self.text(name, value);
        }
    }

    /// @brief Adds something as the string that it displays, which needs no
    /// escapes.
    ///
    /// @param name The name.
    ///
    /// @param value What to display.
    pub fn plain(&mut self, name: &str, value: impl fmt::Display) {
        let _ = write!(self.name(name), "\"{value}\"");
    }

    /// @brief Adds an address or the value of a register, as `"0x401000"`.
    ///
    /// @param name The name.
    ///
    /// @param value The value.
    pub fn hex(&mut self, name: &str, value: u64) {
        let text = self.name(name);
        text.push_str("\"0x");
        let size = 16_u32.saturating_sub(value.leading_zeros() / 4).max(1);
        for index in (0..size).rev() {
            push_digit(text, value >> index.saturating_mul(4));
        }
        text.push('"');
    }

    /// @brief Adds the value of a vector register, in the same way.
    ///
    /// @param name The name.
    ///
    /// @param value The value.
    pub fn hex_vector(&mut self, name: &str, value: u128) {
        // Writing to a String cannot fail.
        let _ = write!(self.name(name), "\"{value:#x}\"");
    }

    /// @brief Adds bytes, as `"0f05"`.
    ///
    /// @param name The name.
    ///
    /// @param bytes The bytes.
    pub fn bytes(&mut self, name: &str, bytes: &[u8]) {
        let text = self.name(name);
        text.push('"');
        for byte in bytes {
            push_digit(text, u64::from(byte >> 4));
            push_digit(text, u64::from(*byte));
        }
        text.push('"');
    }

    /// @brief Adds an object.
    ///
    /// @param name The name.
    ///
    /// @param write Writes its members.
    pub fn object(&mut self, name: &str, write: impl FnOnce(&mut Object<'_>)) {
        let mut object = Object::new(self.name(name));
        write(&mut object);
        object.close();
    }

    /// @brief Adds a list of objects.
    ///
    /// @param name The name.
    ///
    /// @param items What there is an object for.
    ///
    /// @param write Writes the members of the object of one of them.
    pub fn list<T>(&mut self, name: &str, items: &[T], write: impl Fn(&mut Object<'_>, &T)) {
        let text = self.name(name);
        text.push('[');
        for (index, item) in items.iter().enumerate() {
            if index > 0 {
                text.push(',');
            }
            let mut object = Object::new(text);
            write(&mut object, item);
            object.close();
        }
        text.push(']');
    }
}

/// @brief Writes the hexadecimal digit of the four lowest bits.
///
/// @param\[in,out\] text Where.
///
/// @param value The bits.
fn push_digit(text: &mut String, value: u64) {
    let index = usize::try_from(value & 0xf).unwrap_or(0);
    text.push(DIGITS.get(index).copied().unwrap_or(b'0').into());
}

/// @brief Writes a string in quotes, only with printable ASCII.
///
/// @param\[in,out\] text Where.
///
/// @param value The string.
fn push_string(text: &mut String, value: &str) {
    text.push('"');
    for c in value.chars() {
        match c {
            '"' | '\\' => {
                text.push('\\');
                text.push(c);
            }
            ' '..='~' => text.push(c),
            _ => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    let _ = write!(text, "\\u{unit:04x}");
                }
            }
        }
    }
    text.push('"');
}

/// @brief A JSON value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// @brief A number without sign, fraction or exponent that fits.
    Number(u64),
    /// @brief A string.
    Text(String),
    /// @brief A list.
    List(Vec<Self>),
    /// @brief An object, in the order of the text.
    Object(Vec<(String, Self)>),
    /// @brief `null`, a boolean or another number. No record has one.
    Other,
}

impl Value {
    /// @brief Gives a member of an object.
    ///
    /// @param name The name.
    ///
    /// @return The first one with that name.
    pub fn get(&self, name: &str) -> Option<&Self> {
        match self {
            Self::Object(members) => members
                .iter()
                .find(|(known, _)| known == name)
                .map(|(_, value)| value),
            _ => None,
        }
    }
}

/// @brief Reads a line as one value.
///
/// @param line The line.
///
/// @return The value, or `None` if it is not JSON or is nested too deeply.
pub fn parse(line: &str) -> Option<Value> {
    let mut input = Input(line);
    let value = input.value(DEEPEST)?;
    input.space();
    input.0.is_empty().then_some(value)
}

/// @brief What is left to read.
struct Input<'a>(&'a str);

impl Input<'_> {
    /// @brief Skips white space.
    fn space(&mut self) {
        self.0 = self.0.trim_start_matches([' ', '\t', '\n', '\r']);
    }

    /// @brief Reads a text if it comes now.
    ///
    /// @param text The text.
    ///
    /// @return `None` if it does not.
    fn expect(&mut self, text: &str) -> Option<()> {
        self.0 = self.0.strip_prefix(text)?;
        Some(())
    }

    /// @brief Reads a character.
    ///
    /// @return The character, or `None` at the end.
    fn next(&mut self) -> Option<char> {
        let mut chars = self.0.chars();
        let c = chars.next()?;
        self.0 = chars.as_str();
        Some(c)
    }

    /// @brief Reads a value.
    ///
    /// @param depth The levels that it can have.
    ///
    /// @return The value.
    fn value(&mut self, depth: u8) -> Option<Value> {
        self.space();
        match self.0.chars().next()? {
            '"' => self.string().map(Value::Text),
            '{' => {
                let depth = depth.checked_sub(1)?;
                let members = self.series('{', '}', |input| {
                    input.space();
                    let name = input.string()?;
                    input.space();
                    input.expect(":")?;
                    Some((name, input.value(depth)?))
                });
                members.map(Value::Object)
            }
            '[' => {
                let depth = depth.checked_sub(1)?;
                let items = self.series('[', ']', |input| input.value(depth));
                items.map(Value::List)
            }
            '0'..='9' | '-' => self.number(),
            _ => ["null", "true", "false"]
                .iter()
                .find_map(|word| self.expect(word))
                .map(|()| Value::Other),
        }
    }

    /// @brief Reads what is between two brackets, separated by commas.
    ///
    /// @param open The first bracket.
    ///
    /// @param close The last one.
    ///
    /// @param read Reads an item.
    ///
    /// @return The items.
    fn series<T>(
        &mut self,
        open: char,
        close: char,
        read: impl Fn(&mut Self) -> Option<T>,
    ) -> Option<Vec<T>> {
        let mut items = Vec::new();
        self.0 = self.0.strip_prefix(open)?;
        self.space();
        if let Some(rest) = self.0.strip_prefix(close) {
            self.0 = rest;
            return Some(items);
        }
        loop {
            items.push(read(self)?);
            self.space();
            match self.next()? {
                ',' => {}
                c if c == close => return Some(items),
                _ => return None,
            }
        }
    }

    /// @brief Reads digits.
    ///
    /// @return The digits, or `None` if there are none.
    fn digits(&mut self) -> Option<&str> {
        let size = self.0.bytes().take_while(u8::is_ascii_digit).count();
        let (digits, rest) = self.0.split_at_checked(size)?;
        self.0 = rest;
        (!digits.is_empty()).then_some(digits)
    }

    /// @brief Reads a number.
    ///
    /// @return The number.
    fn number(&mut self) -> Option<Value> {
        let mut whole = self.expect("-").is_none();
        let digits = self.digits()?;
        if digits.len() > 1 && digits.starts_with('0') {
            return None;
        }
        let value = digits.parse().ok();
        if self.expect(".").is_some() {
            whole = false;
            self.digits()?;
        }
        if self.expect("e").or_else(|| self.expect("E")).is_some() {
            whole = false;
            let _ = self.expect("+").or_else(|| self.expect("-"));
            self.digits()?;
        }
        let value = value.filter(|_| whole);
        Some(value.map_or(Value::Other, Value::Number))
    }

    /// @brief Reads a string in quotes.
    ///
    /// @return The string.
    fn string(&mut self) -> Option<String> {
        self.expect("\"")?;
        let mut text = String::new();
        loop {
            match self.next()? {
                '"' => return Some(text),
                '\\' => text.push(self.escape()?),
                '\0'..='\x1f' => return None,
                c => text.push(c),
            }
        }
    }

    /// @brief Reads an escape, after its backslash.
    ///
    /// @return The character.
    fn escape(&mut self) -> Option<char> {
        Some(match self.next()? {
            c @ ('"' | '\\' | '/') => c,
            'b' => '\x08',
            'f' => '\x0c',
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            'u' => {
                let first = self.unit()?;
                let mut units = Vec::from([first]);
                if matches!(first, 0xd800..=0xdbff) {
                    self.expect("\\u")?;
                    units.push(self.unit()?);
                }
                // Half of a pair is not a character.
                char::decode_utf16(units).next()?.ok()?
            }
            _ => return None,
        })
    }

    /// @brief Reads the four digits of an escape.
    ///
    /// @return The UTF-16 unit.
    fn unit(&mut self) -> Option<u16> {
        let (digits, rest) = self.0.split_at_checked(4)?;
        if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        self.0 = rest;
        u16::from_str_radix(digits, 16).ok()
    }
}
