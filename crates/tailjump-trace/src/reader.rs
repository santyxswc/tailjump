/*
 * @file reader.rs
 * @brief Reads a trace, and computes its hash.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief Reads a trace, and computes its hash.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::error::Error;
use core::fmt;

use tailjump_core::mem::Permissions;

use crate::SCHEMA;
use crate::canonical::Canonical;
use crate::json::{self, Value};
use crate::record::{
    Argument, Block, Code, Detail, End, Instruction, Leave, Limits, Map, Record, Registers, Span,
    Start, SystemCall,
};
use crate::sha256::Digest;

/// @brief Why a line is not a record of a trace.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ReadError {
    /// @brief It is not a JSON object.
    NotJson,
    /// @brief It is a trace of a version that is not this one.
    Schema,
    /// @brief The type of the record is not known. A later release can have more.
    Type,
    /// @brief A field is missing or has a value that it cannot have.
    Field(&'static str),
    /// @brief It is not the first record and has to be, or the opposite.
    Order,
    /// @brief There is something after the last record.
    AfterEnd,
}

impl fmt::Display for ReadError {
    /// @brief Writes a sentence that explains it.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotJson => f.write_str("it is not a JSON object"),
            Self::Schema => write!(f, "its schema is not {SCHEMA}"),
            Self::Type => f.write_str("its type is not known"),
            Self::Field(name) => write!(f, "the field {name} is missing or is not valid"),
            Self::Order => f.write_str("the record of the start is not the first one"),
            Self::AfterEnd => f.write_str("it is after the last record"),
        }
    }
}

impl Error for ReadError {}

/// @brief What a trace turned out to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Checked {
    /// @brief Records.
    pub records: u64,
    /// @brief The hash, to compare with that of the report.
    pub hash: Digest,
    /// @brief The last record, if the trace has one. Without it, whoever wrote
    /// the trace was interrupted.
    pub end: Option<Last>,
}

/// @brief The last record of a trace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Last {
    /// @brief The run ended.
    End,
    /// @brief The trace reached its limit.
    Cut,
}

/// @brief Reads a trace line by line.
///
/// It checks the order of the records and computes the hash. Members that it
/// does not know are ignored and are not in the hash.
///
/// ```
/// use tailjump_trace::{ReadError, Reader};
///
/// let mut reader = Reader::default();
/// assert_eq!(reader.line("{\"type\":\"cut\",\"limit\":1}"), Err(ReadError::Order));
/// ```
#[derive(Debug, Clone, Default)]
pub struct Reader {
    /// @brief The hash of the records.
    hash: Canonical,
    /// @brief How many there were.
    records: u64,
    /// @brief The last one, if it was read.
    end: Option<Last>,
}

impl Reader {
    /// @brief Reads a line.
    ///
    /// @param line The line. It takes a few times its size of memory.
    ///
    /// @return The record.
    ///
    /// @retval `Err(ReadError)` It is not a record, or cannot be there. It does
    /// not count.
    pub fn line(&mut self, line: &str) -> Result<Record, ReadError> {
        if self.end.is_some() {
            return Err(ReadError::AfterEnd);
        }
        let record = decode(line)?;
        if matches!(record, Record::Start(_)) != (self.records == 0) {
            return Err(ReadError::Order);
        }
        self.hash.record(&record);
        self.records = self.records.saturating_add(1);
        self.end = match record {
            Record::End(_) => Some(Last::End),
            Record::Cut { .. } => Some(Last::Cut),
            _ => None,
        };
        Ok(record)
    }

    /// @brief Ends the trace.
    ///
    /// @return What it is.
    #[must_use]
    pub fn finish(self) -> Checked {
        Checked {
            records: self.records,
            hash: self.hash.finish(),
            end: self.end,
        }
    }
}

/// @brief The members of an object that is a record or a part of one.
struct Fields<'a>(&'a Value);

impl<'a> Fields<'a> {
    /// @brief Reads a member.
    ///
    /// @param name The name.
    ///
    /// @param read Turns the value into what it has to be.
    ///
    /// @return What it is.
    ///
    /// @retval `Err(ReadError::Field)` It is missing or is not that.
    fn get<T>(
        &self,
        name: &'static str,
        read: impl FnOnce(&'a Value) -> Option<T>,
    ) -> Result<T, ReadError> {
        self.0
            .get(name)
            .and_then(read)
            .ok_or(ReadError::Field(name))
    }

    /// @brief Reads a member that can be missing.
    ///
    /// @param name The name.
    ///
    /// @param read Turns the value into what it has to be.
    ///
    /// @return What it is, if it is there.
    ///
    /// @retval `Err(ReadError::Field)` It is there and is not that.
    fn maybe<T>(
        &self,
        name: &'static str,
        read: impl FnOnce(&'a Value) -> Option<T>,
    ) -> Result<Option<T>, ReadError> {
        self.0
            .get(name)
            .map(|value| read(value).ok_or(ReadError::Field(name)))
            .transpose()
    }
}

/// @brief Reads a string.
///
/// @param value The value.
///
/// @return The string.
fn text(value: &Value) -> Option<&str> {
    match value {
        Value::Text(text) => Some(text),
        _ => None,
    }
}

/// @brief Reads a string and copies it.
///
/// @param value The value.
///
/// @return The string.
fn owned(value: &Value) -> Option<String> {
    text(value).map(ToString::to_string)
}

/// @brief Reads a number.
///
/// @param value The value.
///
/// @return The number.
const fn number(value: &Value) -> Option<u64> {
    match value {
        Value::Number(number) => Some(*number),
        _ => None,
    }
}

/// @brief Reads an address, as `"0x401000"`.
///
/// @param value The value.
///
/// @return The address.
fn hex(value: &Value) -> Option<u64> {
    u64::try_from(hex_vector(value)?).ok()
}

/// @brief Reads the value of a vector register, in the same way.
///
/// @param value The value.
///
/// @return The number.
fn hex_vector(value: &Value) -> Option<u128> {
    let digits = text(value)?.strip_prefix("0x")?;
    // The standard library accepts a sign.
    if digits.starts_with('+') {
        return None;
    }
    u128::from_str_radix(digits, 16).ok()
}

/// @brief Reads bytes, as `"0f05"`.
///
/// @param value The value.
///
/// @return The bytes.
fn bytes(value: &Value) -> Option<Vec<u8>> {
    let (pairs, rest) = text(value)?.as_bytes().as_chunks::<2>();
    let digit = |digit: u8| char::from(digit).to_digit(16);
    let pair = |[high, low]: &[u8; 2]| {
        let value = digit(*high)?.checked_mul(16)?.checked_add(digit(*low)?)?;
        u8::try_from(value).ok()
    };
    let bytes = pairs.iter().map(pair).collect();
    rest.is_empty().then_some(bytes)?
}

/// @brief Reads permissions, as `"r-x"`.
///
/// @param value The value.
///
/// @return The permissions.
fn permissions(value: &Value) -> Option<Permissions> {
    let [read, write, execute] = *text(value)?.as_bytes() else {
        return None;
    };
    let one = |letter, expected, permission| match letter {
        b'-' => Some(Permissions::NONE),
        _ if letter == expected => Some(permission),
        _ => None,
    };
    Some(
        one(read, b'r', Permissions::READ)?
            | one(write, b'w', Permissions::WRITE)?
            | one(execute, b'x', Permissions::EXECUTE)?,
    )
}

/// @brief Reads one of a list of things that have names.
///
/// @param all The things.
///
/// @param name Gives the name of one.
///
/// @return A function that reads it.
fn named<T: Copy>(all: &[T], name: impl Fn(T) -> &'static str) -> impl FnOnce(&Value) -> Option<T> {
    move |value| {
        let wanted = text(value)?;
        all.iter().copied().find(|one| name(*one) == wanted)
    }
}

/// @brief Reads a line as a record.
///
/// @param line The line, with its line feed or without it.
///
/// @return The record.
///
/// @retval `Err(ReadError)` It is not one.
///
/// ```
/// use tailjump_trace::{Record, decode};
///
/// let record = decode("{ \"limit\": 100, \"type\": \"cut\" }");
/// assert_eq!(record, Ok(Record::Cut { limit: 100 }));
/// ```
pub fn decode(line: &str) -> Result<Record, ReadError> {
    let value = json::parse(line).ok_or(ReadError::NotJson)?;
    if !matches!(value, Value::Object(_)) {
        return Err(ReadError::NotJson);
    }
    let fields = Fields(&value);
    Ok(match fields.get("type", text)? {
        "start" => Record::Start(decode_start(&fields)?),
        "map" => Record::Map(Map {
            start: fields.get("start", hex)?,
            end: fields.get("end", hex)?,
            permissions: fields.get("permissions", permissions)?,
            source: fields.get("source", owned)?,
            offset: fields.maybe("offset", hex)?,
        }),
        "unmap" => Record::Unmap {
            start: fields.get("start", hex)?,
            end: fields.get("end", hex)?,
        },
        "protect" => Record::Protect {
            start: fields.get("start", hex)?,
            end: fields.get("end", hex)?,
            permissions: fields.get("permissions", permissions)?,
        },
        "block" => Record::Block(Block {
            address: fields.get("address", hex)?,
            size: fields.get("size", number)?,
            exit: fields.get("exit", named(&Leave::ALL, Leave::name))?,
            to: fields.maybe("to", hex)?,
        }),
        "instruction" => Record::Instruction(decode_instruction(&fields)?),
        "system_call" => Record::SystemCall(decode_call(&fields)?),
        "exception" => Record::Exception {
            address: fields.get("address", hex)?,
            name: fields.get("name", owned)?,
            message: fields.get("message", owned)?,
        },
        "end" => Record::End(End {
            outcome: fields.get("outcome", owned)?,
            code: fields.maybe("code", |code| number(code)?.try_into().ok())?,
            limit: fields.maybe("limit", owned)?,
            instructions: fields.maybe("instructions", number)?,
        }),
        "cut" => Record::Cut {
            limit: fields.get("limit", number)?,
        },
        _ => return Err(ReadError::Type),
    })
}

/// @brief Reads the first record.
///
/// @param fields Its members.
///
/// @return The record.
///
/// @retval `Err(ReadError)` It is not one.
fn decode_start(fields: &Fields<'_>) -> Result<Start, ReadError> {
    if fields.get("schema", text)? != SCHEMA {
        return Err(ReadError::Schema);
    }
    let limits = Fields(fields.get("limits", Some)?);
    let hash = |value| bytes(value)?.try_into().ok();
    Ok(Start {
        detail: fields.get("detail", named(&Detail::ALL, Detail::name))?,
        format: fields.get("format", owned)?,
        os: fields.get("os", owned)?,
        arch: fields.get("arch", owned)?,
        sha256: Digest(fields.get("sha256", hash)?),
        size: fields.get("size", number)?,
        program: fields.get("program", owned)?,
        entry: fields.get("entry", hex)?,
        seed: fields.maybe("seed", hex)?,
        limits: Limits {
            instructions: limits.get("instructions", number)?,
            memory: limits.get("memory", number)?,
            output: limits.get("output", number)?,
            trace: limits.get("trace", number)?,
        },
    })
}

/// @brief Reads an instruction.
///
/// @param fields Its members.
///
/// @return The instruction.
///
/// @retval `Err(ReadError)` It is not one.
fn decode_instruction(fields: &Fields<'_>) -> Result<Instruction, ReadError> {
    let registers = |value: &Value| {
        let Value::Object(members) = value else {
            return None;
        };
        let mut registers = Registers::default();
        for (name, value) in members {
            if name.starts_with("xmm") {
                registers.set_vector(name, hex_vector(value)?)?;
            } else {
                registers.set(name, hex(value)?)?;
            }
        }
        Some(registers)
    };
    let write = fields.maybe("write", Some)?.map(|write| {
        let write = Fields(write);
        Ok(Span {
            address: write.get("address", hex)?,
            length: write.get("length", number)?,
        })
    });
    Ok(Instruction {
        address: fields.get("address", hex)?,
        code: fields.get("bytes", |value| Code::new(&bytes(value)?))?,
        times: fields.maybe("times", number)?.unwrap_or(1),
        registers: fields.maybe("registers", registers)?.unwrap_or_default(),
        write: write.transpose()?,
    })
}

/// @brief Reads a system call.
///
/// @param fields Its members.
///
/// @return The call.
///
/// @retval `Err(ReadError)` It is not one.
fn decode_call(fields: &Fields<'_>) -> Result<SystemCall, ReadError> {
    let list = fields.get("arguments", |value| match value {
        Value::List(list) => Some(list),
        _ => None,
    })?;
    let argument = |value| {
        let fields = Fields(value);
        Ok(Argument {
            name: fields.get("name", owned)?,
            value: fields.get("value", hex)?,
            text: fields.maybe("text", owned)?,
        })
    };
    Ok(SystemCall {
        address: fields.get("address", hex)?,
        number: fields.get("number", |value| number(value)?.try_into().ok())?,
        name: fields.maybe("name", owned)?,
        arguments: list.iter().map(argument).collect::<Result<_, _>>()?,
        result: fields.maybe("result", hex)?,
        error: fields.maybe("error", owned)?,
    })
}
