/*
 * @file subject.rs
 * @brief The decoded instruction of a case, as the comparison needs it.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The decoded instruction of a case, as the comparison needs it.

use iced_x86::{Code, Decoder, DecoderOptions, Instruction, OpKind, Register};

use crate::operation::operation_of;
use crate::{CpuState, MachineState};

/// @brief An instruction and the state before it.
///
/// It is decoded with iced-x86 and not with the decoder of the project: what is
/// expected must not depend on what is tested.
#[derive(Debug, Clone, Copy)]
pub struct Subject<'a> {
    /// @brief The instruction.
    pub(crate) instruction: Instruction,
    /// @brief Name of the operation, one of [`crate::operations`].
    pub operation: &'static str,
    /// @brief The state before it.
    pub before: &'a MachineState,
    /// @brief Whether the encoding is longer than [`LONGEST`]. The instruction is
    /// then the one without the first prefixes.
    pub(crate) too_long: bool,
}

/// @brief Largest size of an instruction.
pub const LONGEST: usize = 15;

/// @brief Decodes the bytes of a case.
///
/// @param code The bytes. There can be more than one instruction.
///
/// @param rip Address of the first one.
///
/// @return The first instruction with its operation, or `None` if it is not
/// valid or not under test.
pub fn decode(code: &[u8], rip: u64) -> Option<(Instruction, &'static str)> {
    let code = &code[..code.len().min(LONGEST)];
    let instruction = Decoder::with_ip(64, code, rip, DecoderOptions::NONE).decode();
    Some((instruction, operation_of(instruction.code())?))
}

/// @brief Reads a register the way an address needs it.
///
/// @param cpu The registers.
///
/// @param register A general register of any size, or a segment register, which
/// stands for its base.
///
/// @return The value, or `None` for any other register.
pub fn register_value(cpu: &CpuState, register: Register) -> Option<u64> {
    match register {
        Register::FS => Some(cpu.fs_base),
        Register::GS => Some(cpu.gs_base),
        Register::ES | Register::CS | Register::SS | Register::DS => Some(0),
        _ if register.is_gpr() => {
            let value = cpu.gpr[register.full_register().number()];
            let high = (Register::AH..=Register::BH).contains(&register);
            let value = if high { value >> 8 } else { value };
            Some(value & (u64::MAX >> (64 - 8 * register.size())))
        }
        _ => None,
    }
}

impl<'a> Subject<'a> {
    /// @brief Decodes the instruction of a state.
    ///
    /// @param code The bytes of the instruction, and nothing after them.
    ///
    /// @param before The state before it.
    ///
    /// @return The subject, or `None` if the instruction is not under test.
    #[must_use]
    pub fn new(code: &[u8], before: &'a MachineState) -> Option<Self> {
        let excess = code.len().saturating_sub(LONGEST);
        let (instruction, operation) = decode(&code[excess..], before.cpu.rip)?;
        Some(Self {
            instruction,
            operation,
            before,
            too_long: excess > 0,
        })
    }

    /// @brief The encoding in the opcode table.
    ///
    /// @return It, or `None` if the instruction is too long for a processor.
    pub(crate) fn code(&self) -> Option<Code> {
        (!self.too_long).then(|| self.instruction.code())
    }

    /// @brief The encoding, as the manuals write it.
    ///
    /// @return For example `MOV r64, imm64`.
    #[must_use]
    pub fn form(&self) -> String {
        let mut form = String::new();
        if self.instruction.has_lock_prefix() {
            form += "LOCK ";
        }
        form + self.instruction.op_code().instruction_string()
    }

    /// @brief The operand size.
    ///
    /// @return The size of the first operand in bits, or 0 without operands.
    #[must_use]
    pub fn width(&self) -> u32 {
        let bytes = match self.instruction.op_count() {
            0 => 0,
            _ if self.instruction.op0_kind() == OpKind::Register => {
                self.instruction.op0_register().size()
            }
            _ => self.instruction.memory_size().size(),
        };
        u32::try_from(8 * bytes).unwrap_or_default()
    }

    /// @brief The count of a shift, as the processor masks it.
    ///
    /// @return The low 5 bits of the last operand, or 6 for 64 bits.
    #[must_use]
    pub fn count(&self) -> u32 {
        let last = self.instruction.op_count().saturating_sub(1);
        let count = if self.instruction.op_kind(last) == OpKind::Register {
            self.before.cpu.gpr[1]
        } else {
            u64::from(self.instruction.immediate8())
        };
        let mask = if self.width() == 64 { 63 } else { 31 };
        u32::try_from(count & mask).unwrap_or_default()
    }

    /// @brief Address of a memory operand, without the displacement that the bit
    /// offset of `bt` adds.
    ///
    /// @param operand Index of the operand.
    ///
    /// @return The address, or `None` if the operand is not in memory.
    #[must_use]
    pub fn address(&self, operand: u32) -> Option<u64> {
        address(&self.instruction, operand, &self.before.cpu)
    }

    /// @brief Reads an operand as an unsigned number.
    ///
    /// @param operand Index of the operand, a register or a place in memory.
    ///
    /// @return The value, or `None` if it is something else or is not mapped.
    #[must_use]
    pub fn value(&self, operand: u32) -> Option<u64> {
        if self.instruction.op_kind(operand) == OpKind::Register {
            return register_value(&self.before.cpu, self.instruction.op_register(operand));
        }
        let size = self.instruction.memory_size().size();
        let bytes = self.before.memory.read(self.address(operand)?, size)?;
        let mut value = [0; 8];
        value.get_mut(..size)?.copy_from_slice(&bytes);
        Some(u64::from_le_bytes(value))
    }

    /// @brief Tells whether the instruction has a prefix that repeats it.
    ///
    /// @return Whether it has F2 or F3 and is a string instruction.
    #[must_use]
    pub fn repeats(&self) -> bool {
        self.instruction.is_string_instruction()
            && (self.instruction.has_rep_prefix() || self.instruction.has_repne_prefix())
    }
}

/// @brief Address of a memory operand.
///
/// @param instruction The instruction.
///
/// @param operand Index of the operand.
///
/// @param cpu The registers.
///
/// @return The address, or `None` if the operand is not in memory.
pub fn address(instruction: &Instruction, operand: u32, cpu: &CpuState) -> Option<u64> {
    if !is_memory(instruction.op_kind(operand)) {
        return None;
    }
    instruction.virtual_address(operand, 0, |register, _, _| register_value(cpu, register))
}

/// @brief Tells whether a kind of operand is a place in memory.
///
/// @param kind The kind.
///
/// @return Whether it is.
pub fn is_memory(kind: OpKind) -> bool {
    matches!(
        kind,
        OpKind::Memory
            | OpKind::MemorySegRSI
            | OpKind::MemorySegESI
            | OpKind::MemoryESRDI
            | OpKind::MemoryESEDI
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Case;

    /// @brief Runs a check on the instruction of a case.
    fn with<T>(text: &str, check: impl FnOnce(Subject<'_>) -> T) -> T {
        let case: Case = text.parse().unwrap();
        let state = case.machine();
        check(Subject::new(&case.code, &state).unwrap())
    }

    #[test]
    fn counts_are_masked_by_the_width() {
        // shl eax, cl; shl rax, cl; shl ax, 0x21; shr cl, cl.
        for (text, count, width) in [
            ("code d3 e0\nrcx 0x1ff", 31, 32),
            ("code 48 d3 e0\nrcx 0x1ff", 63, 64),
            ("code 66 c1 e0 21", 1, 16),
            ("code d2 e9\nrcx 0x105", 5, 8),
        ] {
            assert_eq!(with(text, |s| (s.count(), s.width())), (count, width));
        }
    }

    #[test]
    fn addresses_have_all_their_parts() {
        // mov eax, fs:[rbx+rcx*4+0x10]
        let text = "code 64 8b 44 8b 10\nrbx 0x100\nrcx 0x3\nfs_base 0x20000000\n\
                    memory 0x2000011c 78 56 34 12";
        with(text, |subject| {
            assert_eq!(subject.address(1), Some(0x2000_011c));
            assert_eq!(subject.address(0), None);
            assert_eq!(subject.value(1), Some(0x1234_5678));
        });
        // The same with the prefix 67: the registers are cut to 32 bits.
        let text = "code 67 8b 03\nrbx 0xffffffff20000000";
        with(text, |s| assert_eq!(s.address(1), Some(0x2000_0000)));
    }

    #[test]
    fn high_bytes_are_registers() {
        with("code 88 e0\nrax 0x1234", |subject| {
            assert_eq!(subject.value(0), Some(0x34));
            assert_eq!(subject.value(1), Some(0x12));
        });
    }
}
