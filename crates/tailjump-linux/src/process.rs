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

use tailjump_core::cpu::Cpu;
use tailjump_core::inst::Gpr;

use crate::binfmt::Layout;
use crate::clock::Clock;
use crate::descriptors::Descriptors;
use crate::files::Files;
use crate::limits::ResourceLimits;
use crate::network::NetworkRequests;
use crate::random::Random;
use crate::signal::Signals;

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

impl Call {
    /// @brief Reads the call that a program is making.
    ///
    /// @param cpu The registers, after `syscall`.
    ///
    /// @return The call.
    #[must_use]
    pub fn of(cpu: &Cpu) -> Self {
        // The bytes in memory order, so the first four are EAX.
        let [a, b, c, d, ..] = cpu.gpr(Gpr::Rax).to_le_bytes();
        Self {
            number: u32::from_le_bytes([a, b, c, d]),
            arguments: [
                cpu.gpr(Gpr::Rdi),
                cpu.gpr(Gpr::Rsi),
                cpu.gpr(Gpr::Rdx),
                cpu.gpr(Gpr::R10),
                cpu.gpr(Gpr::R8),
                cpu.gpr(Gpr::R9),
            ],
            next: cpu.rip(),
        }
    }

    /// @brief Gives the address of the `syscall` instruction.
    ///
    /// @return The address. The instruction has two bytes.
    #[must_use]
    pub const fn instruction(&self) -> u64 {
        self.next.wrapping_sub(2)
    }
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

/// @brief What the kernel knows about the addresses of a process, besides the
/// mappings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Addresses {
    /// @brief Where the kernel puts things.
    pub layout: Layout,
    /// @brief `mm->start_brk`: the lowest program break.
    pub first_break: u64,
    /// @brief `mm->brk`: the program break. It is any address, and the heap has
    /// the whole page.
    pub program_break: u64,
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
    /// @brief Its open files.
    pub(crate) descriptors: Descriptors,
    /// @brief The files that it can open.
    pub(crate) files: Files,
    /// @brief The auxiliary vector that it started with.
    pub(crate) vector: Vec<u8>,
    /// @brief The limits of its addresses.
    pub(crate) addresses: Addresses,
    /// @brief When it started.
    pub(crate) clock: Clock,
    /// @brief Where its random bytes come from.
    pub(crate) random: Random,
    /// @brief What it wants to do with each signal.
    pub(crate) signals: Signals,
    /// @brief Its resource limits, which are only numbers.
    pub(crate) limits: ResourceLimits,
    /// @brief What it asked of the network.
    pub(crate) network: NetworkRequests,
    /// @brief Whether it asked to be traced by its parent.
    pub(crate) traced: bool,
}

impl Process {
    /// @brief A process that has done nothing.
    ///
    /// @param output_limit The most bytes that it can write to its outputs. One
    /// more ends the run.
    ///
    /// @return The process. An unknown system call returns `ENOSYS`, there are
    /// no files, and the layout is the default one, whose heap is that of a
    /// position-independent program.
    #[must_use]
    pub fn new(output_limit: usize) -> Self {
        Self {
            output: Output::new(output_limit),
            unknown: UnknownCalls {
                first: Vec::new(),
                total: 0,
            },
            strict: false,
            descriptors: Descriptors::new(),
            files: Files::default(),
            vector: Vec::new(),
            addresses: Addresses {
                layout: Layout::FOUR_LEVEL,
                first_break: Layout::FOUR_LEVEL.default_break(),
                program_break: Layout::FOUR_LEVEL.default_break(),
            },
            clock: Clock::default(),
            random: Random::new(0),
            signals: Signals::default(),
            limits: ResourceLimits::default(),
            network: NetworkRequests::default(),
            traced: false,
        }
    }

    /// @brief Gives files to the process.
    ///
    /// @param files The files. Their objects have to be held for as long as the
    /// process exists.
    ///
    /// @return The process.
    #[must_use]
    pub fn with_files(self, files: Files) -> Self {
        Self { files, ..self }
    }

    /// @brief Says what `/proc/self/auxv` has.
    ///
    /// @param vector The bytes of the auxiliary vector.
    ///
    /// @return The process.
    pub(crate) fn with_vector(self, vector: Vec<u8>) -> Self {
        Self { vector, ..self }
    }

    /// @brief Says where the addresses of the process are.
    ///
    /// @param layout The layout that was used to load it.
    ///
    /// @param program_break Where its heap starts,
    /// [`Image::program_break`](crate::binfmt::Image::program_break).
    ///
    /// @return The process.
    #[must_use]
    pub fn with_addresses(self, layout: Layout, program_break: u64) -> Self {
        let addresses = Addresses {
            layout,
            first_break: program_break,
            program_break,
        };
        Self { addresses, ..self }
    }

    /// @brief Says when the process started.
    ///
    /// @param counter The time-stamp counter of its processor at that moment.
    ///
    /// @return The process.
    #[must_use]
    pub fn with_start(self, counter: u64) -> Self {
        let clock = Clock {
            started: counter,
            slept: 0,
        };
        Self { clock, ..self }
    }

    /// @brief Decides the random bytes that the process receives when it asks
    /// for them. Those that it starts with are in
    /// [`Launch::random`](crate::binfmt::Launch::random).
    ///
    /// @param random Where they come from.
    ///
    /// @return The process.
    #[must_use]
    pub fn with_random(self, random: Random) -> Self {
        Self { random, ..self }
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

    /// @brief Gives the files of the process.
    ///
    /// @return The files, and which ones it asked for in vain.
    #[must_use]
    pub const fn files(&self) -> &Files {
        &self.files
    }

    /// @brief Gives what the process asked of the network.
    ///
    /// @return The requests.
    #[must_use]
    pub const fn network(&self) -> &NetworkRequests {
        &self.network
    }

    /// @brief Gives the calls to what the simulated kernel does not have.
    ///
    /// @return The calls.
    #[must_use]
    pub const fn unknown_calls(&self) -> &UnknownCalls {
        &self.unknown
    }
}
