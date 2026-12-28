/*
 * @file canonical.rs
 * @brief The form of a trace that is hashed.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The form of a trace that is hashed.
//!
//! The hash of a trace is that of what it says and not of how it is written, so
//! it does not change with the order of the members or the white space. Each
//! record is a byte for its type and then its fields in the order of the
//! structure:
//!
//! * a number is 8 bytes, the lowest one first, and a vector register 16;
//! * a text or a list has its length before, as a number;
//! * what can be missing has a byte before, which is 0 or 1.
//!
//! Every field says where it ends, so two traces that are different do not have
//! the same form. Before the first record there is the name of the schema and a
//! line feed.

use tailjump_core::mem::{Access, Permissions};

use crate::record::{Block, Instruction, Map, Record, Span, Start, SystemCall};
use crate::sha256::{Digest, Sha256};
use crate::{SCHEMA, wide};

/// @brief Hashes the records of a trace.
#[derive(Debug, Clone)]
pub struct Canonical(Sha256);

impl Default for Canonical {
    /// @brief The hash of a trace without records.
    ///
    /// @return The hasher.
    fn default() -> Self {
        let mut hasher = Sha256::new();
        hasher.update(SCHEMA.as_bytes());
        hasher.update(b"\n");
        Self(hasher)
    }
}

impl Canonical {
    /// @brief Ends the trace.
    ///
    /// @return The hash.
    pub fn finish(self) -> Digest {
        self.0.finish()
    }

    /// @brief Adds a number.
    ///
    /// @param value The number.
    fn number(&mut self, value: u64) {
        self.0.update(&value.to_le_bytes());
    }

    /// @brief Adds bytes and their length.
    ///
    /// @param bytes The bytes.
    fn bytes(&mut self, bytes: &[u8]) {
        self.number(wide(bytes.len()));
        self.0.update(bytes);
    }

    /// @brief Adds a text.
    ///
    /// @param text The text.
    fn text(&mut self, text: &str) {
        self.bytes(text.as_bytes());
    }

    /// @brief Adds something that can be missing.
    ///
    /// @param value It, if it is there.
    ///
    /// @param add Adds it.
    fn maybe<T>(&mut self, value: Option<T>, add: impl FnOnce(&mut Self, T)) {
        self.0.update(&[u8::from(value.is_some())]);
        if let Some(value) = value {
            add(self, value);
        }
    }

    /// @brief Adds permissions: 1 to read, 2 to write and 4 to execute.
    ///
    /// @param permissions The permissions.
    fn permissions(&mut self, permissions: Permissions) {
        let bits = [(Access::Read, 1), (Access::Write, 2), (Access::Execute, 4)];
        let bits = bits
            .iter()
            .filter(|(access, _)| permissions.allow(*access))
            .fold(0, |sum, (_, bit)| sum | bit);
        self.0.update(&[bits]);
    }

    /// @brief Adds a record.
    ///
    /// @param record The record.
    pub fn record(&mut self, record: &Record) {
        match record {
            Record::Start(start) => self.start(start),
            Record::Map(map) => self.map(map),
            Record::Unmap { start, end } => {
                self.0.update(&[3]);
                self.number(*start);
                self.number(*end);
            }
            Record::Protect {
                start,
                end,
                permissions,
            } => {
                self.0.update(&[4]);
                self.number(*start);
                self.number(*end);
                self.permissions(*permissions);
            }
            Record::Block(block) => self.block(block),
            Record::Instruction(instruction) => self.instruction(instruction),
            Record::SystemCall(call) => self.system_call(call),
            Record::Exception {
                address,
                name,
                message,
            } => {
                self.0.update(&[8]);
                self.number(*address);
                self.text(name);
                self.text(message);
            }
            Record::End(end) => {
                self.0.update(&[9]);
                self.text(&end.outcome);
                self.maybe(end.code, |to, code| to.number(code.into()));
                self.maybe(end.limit.as_deref(), Self::text);
                self.maybe(end.instructions, Self::number);
            }
            Record::Cut { limit } => {
                self.0.update(&[10]);
                self.number(*limit);
            }
        }
    }

    /// @brief Adds the first record, without the limits.
    ///
    /// @param start The record.
    fn start(&mut self, start: &Start) {
        self.0.update(&[1]);
        self.text(start.detail.name());
        self.text(&start.format);
        self.text(&start.os);
        self.text(&start.arch);
        self.0.update(&start.sha256.0);
        self.number(start.size);
        self.text(&start.program);
        self.number(start.entry);
        self.maybe(start.seed, Self::number);
    }

    /// @brief Adds a mapping.
    ///
    /// @param map The mapping.
    fn map(&mut self, map: &Map) {
        self.0.update(&[2]);
        self.number(map.start);
        self.number(map.end);
        self.permissions(map.permissions);
        self.text(&map.source);
        self.maybe(map.offset, Self::number);
    }

    /// @brief Adds a basic block.
    ///
    /// @param block The block.
    fn block(&mut self, block: &Block) {
        self.0.update(&[5]);
        self.number(block.address);
        self.number(block.size);
        self.text(block.exit.name());
        self.maybe(block.to, Self::number);
    }

    /// @brief Adds an instruction.
    ///
    /// @param instruction The instruction.
    fn instruction(&mut self, instruction: &Instruction) {
        self.0.update(&[6]);
        self.number(instruction.address);
        self.bytes(instruction.code.as_bytes());
        self.number(instruction.times);
        let registers = &instruction.registers;
        let count = registers.iter().count();
        self.number(wide(count.saturating_add(registers.vectors().count())));
        for (name, value) in registers.iter() {
            self.text(name);
            self.number(value);
        }
        for (name, value) in registers.vectors() {
            self.text(name);
            self.0.update(&value.to_le_bytes());
        }
        self.maybe(instruction.write, |to, Span { address, length }| {
            to.number(address);
            to.number(length);
        });
    }

    /// @brief Adds a system call.
    ///
    /// @param call The call.
    fn system_call(&mut self, call: &SystemCall) {
        self.0.update(&[7]);
        self.number(call.address);
        self.number(call.number.into());
        self.maybe(call.name.as_deref(), Self::text);
        self.number(wide(call.arguments.len()));
        for argument in &call.arguments {
            self.text(&argument.name);
            self.number(argument.value);
            self.maybe(argument.text.as_deref(), Self::text);
        }
        self.maybe(call.result, Self::number);
        self.maybe(call.error.as_deref(), Self::text);
    }
}
