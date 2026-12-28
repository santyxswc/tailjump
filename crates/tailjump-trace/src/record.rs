/*
 * @file record.rs
 * @brief The records of a trace.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The records of a trace.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use tailjump_core::cpu::Cpu;
use tailjump_core::inst::{Gpr, Xmm};
use tailjump_core::machine::TransferKind;
use tailjump_core::mem::Permissions;

use crate::sha256::Digest;

/// @brief How much a trace has. Each level has what the one before has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum Detail {
    /// @brief System calls, changes in the mappings, and the end.
    Calls,
    /// @brief Also each basic block, the first time that it is executed. Its
    /// size depends on that of the program and not on how long it runs.
    #[default]
    Blocks,
    /// @brief Also every instruction, each time, with what it changed.
    Instructions,
}

impl Detail {
    /// @brief All of them, from less to more.
    pub const ALL: [Self; 3] = [Self::Calls, Self::Blocks, Self::Instructions];

    /// @brief Gives the name.
    ///
    /// @return `calls`, `blocks` or `instructions`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Calls => "calls",
            Self::Blocks => "blocks",
            Self::Instructions => "instructions",
        }
    }
}

impl fmt::Display for Detail {
    /// @brief Writes the name.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.name())
    }
}

/// @brief A record of a trace, which is a line of the file.
///
/// The texts are escaped by whoever makes the record, in the way of the report.
/// The writer does not trust that: what is not printable ASCII is escaped again
/// as JSON does.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
#[expect(
    clippy::large_enum_variant,
    reason = "a record is made and written at once, and none is kept"
)]
pub enum Record {
    /// @brief What was executed, and how. It is the first record.
    Start(Start),
    /// @brief Memory was mapped, or was there from the start.
    Map(Map),
    /// @brief Memory was unmapped.
    Unmap {
        /// @brief First address.
        start: u64,
        /// @brief Address after the last one.
        end: u64,
    },
    /// @brief Memory got other permissions.
    Protect {
        /// @brief First address.
        start: u64,
        /// @brief Address after the last one.
        end: u64,
        /// @brief The new permissions.
        permissions: Permissions,
    },
    /// @brief A basic block was executed for the first time.
    Block(Block),
    /// @brief An instruction was executed.
    Instruction(Instruction),
    /// @brief The program made a system call.
    SystemCall(SystemCall),
    /// @brief The processor raised an exception.
    Exception {
        /// @brief Value of RIP.
        address: u64,
        /// @brief Its name, such as `page_fault`.
        name: String,
        /// @brief The exception as a sentence.
        message: String,
    },
    /// @brief The run is over. It is the last record of a whole trace.
    End(End),
    /// @brief The trace reached its limit, and the run went on. It is the last
    /// record then.
    Cut {
        /// @brief The limit in bytes.
        limit: u64,
    },
}

/// @brief What was executed, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    /// @brief How much the trace has.
    pub detail: Detail,
    /// @brief Format of the sample, such as `elf64` or `raw`.
    pub format: String,
    /// @brief Operating system of the sample.
    pub os: String,
    /// @brief Processor of the sample.
    pub arch: String,
    /// @brief The hash of the sample.
    pub sha256: Digest,
    /// @brief Its size in bytes.
    pub size: u64,
    /// @brief The path that the program sees as its own.
    pub program: String,
    /// @brief Address of the first instruction.
    pub entry: u64,
    /// @brief The seed of what is random for the program, if there was one.
    pub seed: Option<u64>,
    /// @brief The limits. They are not a part of the hash: what they cut is seen
    /// at the end of the trace.
    pub limits: Limits,
}

/// @brief The limits of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Limits {
    /// @brief Instructions.
    pub instructions: u64,
    /// @brief Bytes of memory.
    pub memory: u64,
    /// @brief Bytes that the program can write to its outputs.
    pub output: u64,
    /// @brief Bytes of the trace.
    pub trace: u64,
}

/// @brief Memory that was mapped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Map {
    /// @brief First address.
    pub start: u64,
    /// @brief Address after the last one.
    pub end: u64,
    /// @brief The permissions.
    pub permissions: Permissions,
    /// @brief `program` for its own file, `file` for another one, or
    /// `anonymous`.
    pub source: String,
    /// @brief Position in the file.
    pub offset: Option<u64>,
}

/// @brief What ended a basic block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Leave {
    /// @brief A branch that was taken.
    Transfer(TransferKind),
    /// @brief A system call.
    SystemCall,
    /// @brief The run ended there.
    End,
}

impl Leave {
    /// @brief All of them.
    pub const ALL: [Self; 6] = [
        Self::Transfer(TransferKind::Jump),
        Self::Transfer(TransferKind::Conditional),
        Self::Transfer(TransferKind::Call),
        Self::Transfer(TransferKind::Return),
        Self::SystemCall,
        Self::End,
    ];

    /// @brief Gives the name.
    ///
    /// @return `jump`, `conditional`, `call`, `return`, `system_call` or `end`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Transfer(TransferKind::Jump) => "jump",
            Self::Transfer(TransferKind::Conditional) => "conditional",
            Self::Transfer(TransferKind::Call) => "call",
            Self::Transfer(TransferKind::Return) => "return",
            Self::SystemCall => "system_call",
            Self::End => "end",
        }
    }
}

/// @brief Instructions that were executed in a row.
///
/// A conditional branch that is not taken does not end one, because the
/// processor went on in a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Block {
    /// @brief Address of the first instruction.
    pub address: u64,
    /// @brief Size in bytes.
    pub size: u64,
    /// @brief What ended it.
    pub exit: Leave,
    /// @brief Where the branch went this time.
    pub to: Option<u64>,
}

/// @brief The bytes of an instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Code {
    /// @brief The bytes, and zeros after them.
    bytes: [u8; 15],
    /// @brief How many there are.
    length: u8,
}

impl Code {
    /// @brief Copies the bytes.
    ///
    /// @param bytes The bytes.
    ///
    /// @return The code, or `None` if there are more than 15.
    #[must_use]
    pub fn new(bytes: &[u8]) -> Option<Self> {
        let mut code = Self::default();
        code.bytes.get_mut(..bytes.len())?.copy_from_slice(bytes);
        code.length = u8::try_from(bytes.len()).ok()?;
        Some(code)
    }

    /// @brief Gives the bytes.
    ///
    /// @return The bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.bytes
            .get(..usize::from(self.length))
            .unwrap_or_default()
    }
}

/// @brief The names of the registers in a trace, in the order of their numbers.
/// The flags are the last one.
pub const REGISTERS: [&str; 17] = [
    "rax", "rcx", "rdx", "rbx", "rsp", "rbp", "rsi", "rdi", "r8", "r9", "r10", "r11", "r12", "r13",
    "r14", "r15", "rflags",
];

/// @brief The general registers in the order of [`REGISTERS`].
const GENERAL: [Gpr; 16] = [
    Gpr::Rax,
    Gpr::Rcx,
    Gpr::Rdx,
    Gpr::Rbx,
    Gpr::Rsp,
    Gpr::Rbp,
    Gpr::Rsi,
    Gpr::Rdi,
    Gpr::R8,
    Gpr::R9,
    Gpr::R10,
    Gpr::R11,
    Gpr::R12,
    Gpr::R13,
    Gpr::R14,
    Gpr::R15,
];

/// @brief The names of the vector registers in a trace, in the order of their
/// numbers.
pub const VECTORS: [&str; 16] = [
    "xmm0", "xmm1", "xmm2", "xmm3", "xmm4", "xmm5", "xmm6", "xmm7", "xmm8", "xmm9", "xmm10",
    "xmm11", "xmm12", "xmm13", "xmm14", "xmm15",
];

/// @brief The value of some registers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Registers {
    /// @brief Those of [`REGISTERS`].
    general: [Option<u64>; REGISTERS.len()],
    /// @brief Those of [`VECTORS`].
    vectors: [Option<u128>; VECTORS.len()],
}

/// @brief Leaves only the values that are different from what they were.
///
/// @param\[in,out\] values The values.
///
/// @param before What they were.
fn keep_changed<T: PartialEq>(values: &mut [Option<T>], before: &[Option<T>]) {
    for (new, old) in values.iter_mut().zip(before) {
        if new == old {
            *new = None;
        }
    }
}

impl Registers {
    /// @brief Reads all the registers of a processor.
    ///
    /// @param cpu The processor.
    ///
    /// @return Their values.
    #[must_use]
    pub fn of(cpu: &Cpu) -> Self {
        let mut all = Self::default();
        let values = GENERAL.iter().map(|gpr| cpu.gpr(*gpr));
        for (slot, value) in all.general.iter_mut().zip(values.chain([cpu.rflags()])) {
            *slot = Some(value);
        }
        for (slot, number) in all.vectors.iter_mut().zip(0..) {
            *slot = Xmm::new(number).map(|xmm| cpu.xmm(xmm));
        }
        all
    }

    /// @brief Leaves only those that are different from what they were.
    ///
    /// @param before What they were.
    ///
    /// @return The new values.
    #[must_use]
    pub fn changed_since(&self, before: &Self) -> Self {
        let mut changed = *self;
        keep_changed(&mut changed.general, &before.general);
        keep_changed(&mut changed.vectors, &before.vectors);
        changed
    }

    /// @brief Sets one.
    ///
    /// @param name Its name in [`REGISTERS`].
    ///
    /// @param value The value.
    ///
    /// @return `None` if there is no register with that name, or it was set.
    pub fn set(&mut self, name: &str, value: u64) -> Option<()> {
        let index = REGISTERS.iter().position(|known| *known == name)?;
        let slot = self.general.get_mut(index);
        *slot.filter(|slot| slot.is_none())? = Some(value);
        Some(())
    }

    /// @brief Sets a vector register.
    ///
    /// @param name Its name in [`VECTORS`].
    ///
    /// @param value The value. The first byte in memory is the lowest one.
    ///
    /// @return `None` if there is no register with that name, or it was set.
    pub fn set_vector(&mut self, name: &str, value: u128) -> Option<()> {
        let index = VECTORS.iter().position(|known| *known == name)?;
        let slot = self.vectors.get_mut(index);
        *slot.filter(|slot| slot.is_none())? = Some(value);
        Some(())
    }

    /// @brief Gives the general registers and the flags, if they have a value.
    ///
    /// @return Name and value of each one, in the order of [`REGISTERS`].
    pub fn iter(&self) -> impl Iterator<Item = (&'static str, u64)> + '_ {
        let pairs = REGISTERS.iter().zip(self.general);
        pairs.filter_map(|(name, value)| Some((*name, value?)))
    }

    /// @brief Gives the vector registers that have a value.
    ///
    /// @return Name and value of each one, in the order of [`VECTORS`].
    pub fn vectors(&self) -> impl Iterator<Item = (&'static str, u128)> + '_ {
        let pairs = VECTORS.iter().zip(self.vectors);
        pairs.filter_map(|(name, value)| Some((*name, value?)))
    }
}

/// @brief Bytes of memory that are together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Span {
    /// @brief Address of the first one.
    pub address: u64,
    /// @brief How many.
    pub length: u64,
}

/// @brief An instruction that was executed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Instruction {
    /// @brief Its address.
    pub address: u64,
    /// @brief Its bytes.
    pub code: Code,
    /// @brief How many iterations it made in a row. It is 1 for those that do
    /// not repeat.
    pub times: u64,
    /// @brief The general registers, the flags and the vector registers that it
    /// changed, with their new value.
    pub registers: Registers,
    /// @brief The memory that it wrote, in all its iterations.
    pub write: Option<Span>,
}

/// @brief A system call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemCall {
    /// @brief Address of the instruction.
    pub address: u64,
    /// @brief Its number.
    pub number: u32,
    /// @brief Its name, if the system has it.
    pub name: Option<String>,
    /// @brief Its arguments.
    pub arguments: Vec<Argument>,
    /// @brief What it left in the register of the result. `None` if the program
    /// did not continue.
    pub result: Option<u64>,
    /// @brief The name of the error, if the result is one.
    pub error: Option<String>,
}

/// @brief An argument of a system call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Argument {
    /// @brief Its name.
    pub name: String,
    /// @brief The value of the register.
    pub value: u64,
    /// @brief What it means, as text.
    pub text: Option<String>,
}

/// @brief How the run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct End {
    /// @brief The kind of the outcome in the report, such as `exited`.
    pub outcome: String,
    /// @brief The exit code of the program, if it ended by itself.
    pub code: Option<u8>,
    /// @brief The limit that was reached, if it was one.
    pub limit: Option<String>,
    /// @brief Instructions executed. `None` if the time ended the run.
    pub instructions: Option<u64>,
}
