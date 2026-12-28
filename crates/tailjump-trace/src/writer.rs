/*
 * @file writer.rs
 * @brief Writes a trace as JSON Lines, up to a limit.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief Writes a trace as JSON Lines, up to a limit.

use alloc::string::String;
use alloc::vec::Vec;
use core::convert::Infallible;

use crate::canonical::Canonical;
use crate::json::Object;
use crate::record::{End, Instruction, Record, Start, SystemCall};
use crate::sha256::Digest;
use crate::{SCHEMA, wide};

/// @brief Bytes that are kept for the last record. None is larger, because its
/// texts are names.
const CLOSING: u64 = 256;

/// @brief Where the lines of a trace go.
pub trait Sink {
    /// @brief Why a line was not written.
    type Error;

    /// @brief Writes a line.
    ///
    /// @param line The line, with its line feed. It is printable ASCII.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(Self::Error)` It was not written.
    fn line(&mut self, line: &str) -> Result<(), Self::Error>;
}

/// @brief Keeps the trace in memory.
impl Sink for Vec<u8> {
    type Error = Infallible;

    /// @brief Adds the line at the end.
    ///
    /// @param line The line.
    ///
    /// @return Nothing.
    fn line(&mut self, line: &str) -> Result<(), Infallible> {
        self.extend_from_slice(line.as_bytes());
        Ok(())
    }
}

/// @brief Why a [`Bounded`] sink did not write a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal<E> {
    /// @brief It does not fit in what is left.
    Full,
    /// @brief The sink failed.
    Sink(E),
}

/// @brief A sink that takes a number of bytes and no more.
///
/// ```
/// use tailjump_trace::{Bounded, Refusal, Sink};
///
/// let mut sink = Bounded::new(Vec::new(), 10);
/// assert_eq!(sink.line("{\"a\":1}\n"), Ok(()));
/// assert_eq!(sink.line("{}\n"), Err(Refusal::Full));
/// assert_eq!(sink.into_inner(), b"{\"a\":1}\n");
/// ```
#[derive(Debug, Clone)]
pub struct Bounded<S> {
    /// @brief The sink.
    sink: S,
    /// @brief Bytes that it can still take.
    left: u64,
}

impl<S> Bounded<S> {
    /// @brief Puts a limit on a sink.
    ///
    /// @param sink The sink.
    ///
    /// @param limit The most bytes.
    ///
    /// @return The sink with a limit.
    pub const fn new(sink: S, limit: u64) -> Self {
        Self { sink, left: limit }
    }

    /// @brief Lets it take more.
    ///
    /// @param bytes How many bytes more.
    const fn extend(&mut self, bytes: u64) {
        self.left = self.left.saturating_add(bytes);
    }

    /// @brief Takes the limit away.
    ///
    /// @return The sink.
    pub fn into_inner(self) -> S {
        self.sink
    }
}

impl<S: Sink> Sink for Bounded<S> {
    type Error = Refusal<S::Error>;

    /// @brief Writes the line if it fits whole.
    ///
    /// @param line The line.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(Refusal)` It was not written.
    fn line(&mut self, line: &str) -> Result<(), Self::Error> {
        let left = self.left.checked_sub(wide(line.len()));
        let left = left.ok_or(Refusal::Full)?;
        self.sink.line(line).map_err(Refusal::Sink)?;
        self.left = left;
        Ok(())
    }
}

/// @brief What was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Written {
    /// @brief Records.
    pub records: u64,
    /// @brief Bytes.
    pub bytes: u64,
    /// @brief The hash of the records. [`Reader`](crate::Reader) gives the same
    /// one.
    pub hash: Digest,
    /// @brief Whether the trace ends at its limit and not at the end of the run.
    pub cut: bool,
}

/// @brief Writes the records of a trace.
///
/// Once the limit is reached, the trace has a last record that says so and the
/// others are ignored. The run does not have to stop for that.
#[derive(Debug)]
pub struct Writer<S: Sink> {
    /// @brief Where the lines go.
    sink: Bounded<S>,
    /// @brief The limit.
    limit: u64,
    /// @brief The last line. It is kept only to use its memory again.
    line: String,
    /// @brief The hash of what was written.
    hash: Canonical,
    /// @brief Records written.
    records: u64,
    /// @brief Bytes written.
    bytes: u64,
    /// @brief Whether the last record was written.
    closed: bool,
    /// @brief Whether that is because of the limit.
    cut: bool,
    /// @brief The first error of the sink. Nothing is written after it.
    error: Option<S::Error>,
}

impl<S: Sink> Writer<S> {
    /// @brief Starts a trace.
    ///
    /// @param sink Where it goes.
    ///
    /// @param limit The most bytes. The first record is written whatever its
    /// size, and there is always room for the last one.
    ///
    /// @param start The first record.
    ///
    /// @return The writer.
    pub fn new(sink: S, limit: u64, start: Start) -> Self {
        let mut writer = Self {
            sink: Bounded::new(sink, 0),
            limit,
            line: String::new(),
            hash: Canonical::default(),
            records: 0,
            bytes: 0,
            closed: false,
            cut: false,
            error: None,
        };
        let start = Record::Start(start);
        encode(&start, &mut writer.line);
        let size = wide(writer.line.len());
        writer.sink.extend(size);
        writer.put(&start);
        let rest = limit.saturating_sub(size).saturating_sub(CLOSING);
        writer.sink.extend(rest);
        writer
    }

    /// @brief Tells whether another record would be written.
    ///
    /// @return `false` after the limit or an error.
    #[must_use]
    pub const fn is_open(&self) -> bool {
        !self.closed
    }

    /// @brief Writes the line that is ready, which is that of a record.
    ///
    /// @param record The record.
    ///
    /// @return `false` if it does not fit.
    fn put(&mut self, record: &Record) -> bool {
        match self.sink.line(&self.line) {
            Ok(()) => {
                self.hash.record(record);
                self.records = self.records.saturating_add(1);
                self.bytes = self.bytes.saturating_add(wide(self.line.len()));
                true
            }
            Err(Refusal::Full) => false,
            Err(Refusal::Sink(error)) => {
                self.error = Some(error);
                self.closed = true;
                true
            }
        }
    }

    /// @brief Writes a record. If it does not fit, writes that the trace was
    /// cut.
    ///
    /// @param record The record, which is neither the first nor the last one.
    pub fn record(&mut self, record: &Record) {
        if self.closed {
            return;
        }
        encode(record, &mut self.line);
        if !self.put(record) {
            self.cut = true;
            self.close(&Record::Cut { limit: self.limit });
        }
    }

    /// @brief Writes the last record.
    ///
    /// @param record The record.
    fn close(&mut self, record: &Record) {
        encode(record, &mut self.line);
        self.sink.extend(CLOSING);
        self.put(record);
        self.closed = true;
    }

    /// @brief Ends the trace.
    ///
    /// @param end How the run ended. A trace that was cut does not have it.
    ///
    /// @return What was written, and the sink.
    ///
    /// @retval `Err(S::Error)` The sink failed, and the trace is not whole.
    pub fn finish(mut self, end: End) -> Result<(Written, S), S::Error> {
        if !self.closed {
            self.close(&Record::End(end));
        }
        if let Some(error) = self.error {
            return Err(error);
        }
        let written = Written {
            records: self.records,
            bytes: self.bytes,
            hash: self.hash.finish(),
            cut: self.cut,
        };
        Ok((written, self.sink.into_inner()))
    }
}

/// @brief Writes a record as a line.
///
/// @param record The record.
///
/// @param\[out\] line Receives the line, with its line feed. What it had is
/// forgotten.
///
/// ```
/// use tailjump_trace::{Record, encode};
///
/// let mut line = String::new();
/// encode(&Record::Cut { limit: 100 }, &mut line);
/// assert_eq!(line, "{\"type\":\"cut\",\"limit\":100}\n");
/// ```
pub fn encode(record: &Record, line: &mut String) {
    line.clear();
    let mut object = Object::new(line);
    match record {
        Record::Start(start) => encode_start(&mut object, start),
        Record::Map(map) => {
            object.plain("type", "map");
            object.hex("start", map.start);
            object.hex("end", map.end);
            object.plain("permissions", map.permissions);
            object.text("source", &map.source);
            if let Some(offset) = map.offset {
                object.hex("offset", offset);
            }
        }
        Record::Unmap { start, end } => {
            object.plain("type", "unmap");
            object.hex("start", *start);
            object.hex("end", *end);
        }
        Record::Protect {
            start,
            end,
            permissions,
        } => {
            object.plain("type", "protect");
            object.hex("start", *start);
            object.hex("end", *end);
            object.plain("permissions", permissions);
        }
        Record::Block(block) => {
            object.plain("type", "block");
            object.hex("address", block.address);
            object.number("size", block.size);
            object.plain("exit", block.exit.name());
            if let Some(to) = block.to {
                object.hex("to", to);
            }
        }
        Record::Instruction(instruction) => encode_instruction(&mut object, instruction),
        Record::SystemCall(call) => encode_call(&mut object, call),
        Record::Exception {
            address,
            name,
            message,
        } => {
            object.plain("type", "exception");
            object.hex("address", *address);
            object.text("name", name);
            object.text("message", message);
        }
        Record::End(end) => {
            object.plain("type", "end");
            object.text("outcome", &end.outcome);
            if let Some(code) = end.code {
                object.number("code", code.into());
            }
            object.maybe_text("limit", end.limit.as_deref());
            if let Some(instructions) = end.instructions {
                object.number("instructions", instructions);
            }
        }
        Record::Cut { limit } => {
            object.plain("type", "cut");
            object.number("limit", *limit);
        }
    }
    object.close();
    line.push('\n');
}

/// @brief Writes the members of the first record.
///
/// @param\[in,out\] object Where.
///
/// @param start The record.
fn encode_start(object: &mut Object<'_>, start: &Start) {
    object.plain("type", "start");
    object.plain("schema", SCHEMA);
    object.plain("detail", start.detail);
    object.text("format", &start.format);
    object.text("os", &start.os);
    object.text("arch", &start.arch);
    object.plain("sha256", start.sha256);
    object.number("size", start.size);
    object.text("program", &start.program);
    object.hex("entry", start.entry);
    if let Some(seed) = start.seed {
        object.hex("seed", seed);
    }
    object.object("limits", |limits| {
        limits.number("instructions", start.limits.instructions);
        limits.number("memory", start.limits.memory);
        limits.number("output", start.limits.output);
        limits.number("trace", start.limits.trace);
    });
}

/// @brief Writes the members of an instruction.
///
/// @param\[in,out\] object Where.
///
/// @param instruction The instruction.
fn encode_instruction(object: &mut Object<'_>, instruction: &Instruction) {
    object.plain("type", "instruction");
    object.hex("address", instruction.address);
    object.bytes("bytes", instruction.code.as_bytes());
    if instruction.times != 1 {
        object.number("times", instruction.times);
    }
    let registers = &instruction.registers;
    if registers.iter().next().is_some() || registers.vectors().next().is_some() {
        object.object("registers", |members| {
            for (name, value) in registers.iter() {
                members.hex(name, value);
            }
            for (name, value) in registers.vectors() {
                members.hex_vector(name, value);
            }
        });
    }
    if let Some(span) = instruction.write {
        object.object("write", |write| {
            write.hex("address", span.address);
            write.number("length", span.length);
        });
    }
}

/// @brief Writes the members of a system call.
///
/// @param\[in,out\] object Where.
///
/// @param call The call.
fn encode_call(object: &mut Object<'_>, call: &SystemCall) {
    object.plain("type", "system_call");
    object.hex("address", call.address);
    object.number("number", call.number.into());
    object.maybe_text("name", call.name.as_deref());
    object.list("arguments", &call.arguments, |object, argument| {
        object.text("name", &argument.name);
        object.hex("value", argument.value);
        object.maybe_text("text", argument.text.as_deref());
    });
    if let Some(result) = call.result {
        object.hex("result", result);
    }
    object.maybe_text("error", call.error.as_deref());
}
