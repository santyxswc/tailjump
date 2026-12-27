/*
 * @file process.rs
 * @brief What the simulated kernel keeps for the process.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief What the simulated kernel keeps for the process.

use alloc::vec::Vec;

/// @brief One of the two outputs of a process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stream {
    /// @brief The standard output, descriptor 1.
    Stdout,
    /// @brief The standard error, descriptor 2.
    Stderr,
}

/// @brief What the process wrote to its outputs, in the order in which it did.
///
/// It takes about 17 bytes of the host for each byte in the worst case, a program
/// that changes stream after each one, and up to three times that while it grows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    /// @brief The bytes of both streams together.
    bytes: Vec<u8>,
    /// @brief The stream of each piece and where the piece ends. Two in a row
    /// are of different streams, and none is empty.
    pieces: Vec<(Stream, usize)>,
    /// @brief The most bytes that are kept.
    limit: usize,
}

impl Output {
    /// @brief An empty output.
    ///
    /// @param limit The most bytes that are kept.
    ///
    /// @return The output.
    const fn new(limit: usize) -> Self {
        Self {
            bytes: Vec::new(),
            pieces: Vec::new(),
            limit,
        }
    }

    /// @brief Counts the bytes.
    ///
    /// @return Those of both streams.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.bytes.len()
    }

    /// @brief Tells whether nothing was written.
    ///
    /// @return `true` if there is no byte.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// @brief Counts the bytes that still fit.
    ///
    /// @return The rest of the limit.
    #[must_use]
    pub const fn room(&self) -> usize {
        self.limit.saturating_sub(self.bytes.len())
    }

    /// @brief Lists what was written. What goes to one stream without the other
    /// in between is together, whatever the calls were.
    ///
    /// @return The stream and the bytes of each piece.
    pub fn pieces(&self) -> impl Iterator<Item = (Stream, &[u8])> {
        self.pieces.iter().scan(0, |start, (stream, end)| {
            let piece = self.bytes.get(*start..*end)?;
            *start = *end;
            Some((*stream, piece))
        })
    }

    /// @brief Adds bytes, those that fit.
    ///
    /// @param stream Where they were written.
    ///
    /// @param bytes The bytes.
    pub(crate) fn push(&mut self, stream: Stream, bytes: &[u8]) {
        let bytes = bytes.get(..self.room()).unwrap_or(bytes);
        if bytes.is_empty() {
            return;
        }
        self.bytes.extend_from_slice(bytes);
        let end = self.bytes.len();
        match self.pieces.last_mut() {
            Some((last, limit)) if *last == stream => *limit = end,
            _ => self.pieces.push((stream, end)),
        }
    }
}

/// @brief A system call as the program made it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Call {
    /// @brief The number, the lower half of RAX. The kernel ignores the other.
    pub number: u32,
    /// @brief The arguments: RDI, RSI, RDX, R10, R8 and R9. The kernel does not
    /// say how many a call has.
    pub arguments: [u64; 6],
    /// @brief Address of the instruction after `syscall`.
    pub next: u64,
}

/// @brief The calls to what the simulated kernel does not have.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UnknownCalls {
    /// @brief The first ones, at most [`UnknownCalls::KEPT`].
    first: Vec<Call>,
    /// @brief How many there were.
    total: u64,
}

impl UnknownCalls {
    /// @brief How many are kept.
    pub const KEPT: usize = 256;

    /// @brief Gives the first calls.
    ///
    /// @return At most [`UnknownCalls::KEPT`], in order.
    #[must_use]
    pub fn first(&self) -> &[Call] {
        &self.first
    }

    /// @brief Counts the calls.
    ///
    /// @return All of them, also those that were not kept.
    #[must_use]
    pub const fn total(&self) -> u64 {
        self.total
    }

    /// @brief Adds a call.
    ///
    /// @param call The call.
    pub(crate) fn push(&mut self, call: Call) {
        self.total = self.total.saturating_add(1);
        if self.first.len() < Self::KEPT {
            self.first.push(call);
        }
    }
}

/// @brief A process of the simulated kernel.
///
/// It is a part of the state of the emulation: a snapshot clones it together
/// with the machine. Everything in it that the program can make grow has a
/// limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    /// @brief What it wrote.
    pub(crate) output: Output,
    /// @brief What it asked for in vain.
    pub(crate) unknown: UnknownCalls,
    /// @brief Whether an unknown system call ends the run.
    pub(crate) strict: bool,
}

impl Process {
    /// @brief A process that has done nothing.
    ///
    /// @param output_limit The most bytes that it can write to its outputs. One
    /// more ends the run.
    ///
    /// @return The process. An unknown system call returns `ENOSYS`.
    #[must_use]
    pub const fn new(output_limit: usize) -> Self {
        Self {
            output: Output::new(output_limit),
            unknown: UnknownCalls {
                first: Vec::new(),
                total: 0,
            },
            strict: false,
        }
    }

    /// @brief Decides what an unknown system call does.
    ///
    /// @param strict Whether it ends the run instead of returning `ENOSYS`.
    ///
    /// @return The process.
    #[must_use]
    pub fn with_strict_calls(self, strict: bool) -> Self {
        Self { strict, ..self }
    }

    /// @brief Gives what the process wrote.
    ///
    /// @return The output.
    #[must_use]
    pub const fn output(&self) -> &Output {
        &self.output
    }

    /// @brief Gives the calls to what the simulated kernel does not have.
    ///
    /// @return The calls.
    #[must_use]
    pub const fn unknown_calls(&self) -> &UnknownCalls {
        &self.unknown
    }
}
