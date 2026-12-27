/*
 * @file machine.rs
 * @brief A processor with some memory, for the tests of the instructions.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief A processor with some memory, for the tests of the instructions.

use tailjump_core::cpu::{Cpu, Flags};
use tailjump_core::exec::{Exception, Protection, Step, StepError, execute};
use tailjump_core::inst::{Gpr, Inst, Mem, Mnemonic, Operand, Reg, Width};
use tailjump_core::mem::{AddressSpace, Fault, Permissions};

use crate::support::{PAGE, R, RW, map_anonymous, space};

/// @brief Address of the instructions. Nothing is mapped there, because they are
/// already decoded.
pub const CODE: u64 = 0x40_1000;

/// @brief Two pages that can be read and written, with nothing before them.
pub const DATA: u64 = 0x50_0000;

/// @brief A page after [`DATA`] that can only be read. Nothing follows it.
pub const ROM: u64 = DATA + 2 * PAGE;

/// @brief Size that the helpers give to every instruction.
pub const LENGTH: u8 = 3;

/// @brief A processor and its memory.
#[derive(Clone)]
pub struct Machine {
    /// @brief The processor.
    pub cpu: Cpu,
    /// @brief The memory.
    pub space: AddressSpace,
}

impl Machine {
    /// @brief A machine with registers that are all different, RSP in the middle
    /// of the data and RIP at [`CODE`].
    ///
    /// @return The machine.
    pub fn new() -> Self {
        let mut space = space();
        map_anonymous(&mut space, DATA, 2, RW);
        map_anonymous(&mut space, ROM, 1, R);
        let mut cpu = Cpu::new();
        for gpr in Gpr::ALL {
            cpu.set_gpr(gpr, 0x1111_1111_1111_1111 * u64::from(gpr.number()));
        }
        cpu.set_gpr(Gpr::Rsp, DATA + PAGE);
        cpu.set_rip(CODE);
        Self { cpu, space }
    }

    /// @brief The same machine with other registers.
    ///
    /// @param values The registers to change.
    ///
    /// @return The machine.
    pub fn with(mut self, values: &[(Gpr, u64)]) -> Self {
        for (gpr, value) in values {
            self.cpu.set_gpr(*gpr, *value);
        }
        self
    }

    /// @brief The same machine with other flags.
    ///
    /// @param flags The flags.
    ///
    /// @return The machine.
    pub fn with_flags(mut self, flags: Flags) -> Self {
        self.cpu.set_flags(flags);
        self
    }

    /// @brief The same machine with 64 bits in memory.
    ///
    /// @param address The address.
    ///
    /// @param value The value.
    ///
    /// @return The machine.
    pub fn with_memory(mut self, address: u64, value: u64) -> Self {
        self.space
            .write(address, &value.to_le_bytes())
            .expect("it is writable");
        self
    }

    /// @brief Adds a page.
    ///
    /// @param address Its address.
    ///
    /// @param permissions Its permissions.
    ///
    /// @return The machine.
    pub fn with_page(mut self, address: u64, permissions: Permissions) -> Self {
        map_anonymous(&mut self.space, address, 1, permissions);
        self
    }

    /// @brief Executes an instruction.
    ///
    /// @param inst The instruction.
    ///
    /// @return What the function under test returns.
    ///
    /// @retval `Err(StepError)` What it returns too.
    pub fn execute(&mut self, inst: &Inst) -> Result<Step, StepError> {
        execute(&mut self.cpu, &mut self.space, inst)
    }

    /// @brief Executes an instruction that has to finish and go to the next.
    ///
    /// @param inst The instruction.
    pub fn run(&mut self, inst: &Inst) {
        let next = self.cpu.rip() + u64::from(inst.length());
        assert_eq!(self.execute(inst), Ok(Step::Finished), "{inst:?}");
        assert_eq!(self.cpu.rip(), next, "{inst:?}");
    }

    /// @brief Executes an instruction that has to fail, and asserts that nothing
    /// changed.
    ///
    /// @param inst The instruction.
    ///
    /// @return The error.
    pub fn refuse(&mut self, inst: &Inst) -> StepError {
        let before = self.clone();
        let error = self.execute(inst).expect_err("it has to fail");
        assert_eq!(self.cpu, before.cpu, "{inst:?}");
        assert_eq!(self.memory(), before.memory(), "{inst:?}");
        for page in [DATA, DATA + PAGE, ROM] {
            assert_eq!(self.space.page_at(page), before.space.page_at(page));
        }
        error
    }

    /// @brief Reads a register.
    ///
    /// @param gpr The register.
    ///
    /// @return Its 64 bits.
    pub fn gpr(&self, gpr: Gpr) -> u64 {
        self.cpu.gpr(gpr)
    }

    /// @brief Reads 64 bits of memory.
    ///
    /// @param address The address.
    ///
    /// @return The value.
    pub fn peek(&self, address: u64) -> u64 {
        let mut bytes = [0; 8];
        self.space.peek(address, &mut bytes).expect("it is mapped");
        u64::from_le_bytes(bytes)
    }

    /// @brief Everything from [`DATA`] to the end of [`ROM`].
    ///
    /// @return The bytes.
    fn memory(&self) -> Vec<u8> {
        let mut bytes = vec![0; 3 * 4096];
        self.space.peek(DATA, &mut bytes).expect("it is mapped");
        bytes
    }
}

/// @brief An instruction of [`LENGTH`] bytes.
///
/// @param mnemonic The operation.
///
/// @param width The operand size.
///
/// @param operands The operands.
///
/// @return The instruction.
pub fn inst(mnemonic: Mnemonic, width: Width, operands: &[Operand]) -> Inst {
    Inst::new(mnemonic, width, LENGTH, operands).expect("a valid description")
}

/// @brief A register operand.
///
/// @param gpr The register.
///
/// @param width Its size.
///
/// @return The operand.
pub fn reg(gpr: Gpr, width: Width) -> Operand {
    Operand::Reg(Reg::new(gpr, width))
}

/// @brief A high-byte register operand.
///
/// @param gpr The register.
///
/// @return The operand.
pub fn high(gpr: Gpr) -> Operand {
    Operand::Reg(Reg::high_byte(gpr).expect("one of the first four"))
}

/// @brief Memory at a constant address.
///
/// @param address The address.
///
/// @param width Size of the access.
///
/// @return The operand.
pub fn fixed(address: u64, width: Width) -> Operand {
    Operand::Mem(Mem::absolute(address, width))
}

/// @brief Memory at a register.
///
/// @param base The register.
///
/// @param width Size of the access.
///
/// @return The operand, to be completed with `..`.
pub fn at(base: Gpr, width: Width) -> Mem {
    Mem {
        base: Some(base),
        ..Mem::absolute(0, width)
    }
}

/// @brief A page fault.
///
/// @param fault What memory answers.
///
/// @return The error.
pub fn page_fault(fault: Fault) -> StepError {
    StepError::Exception(Exception::PageFault(fault))
}

/// @brief A general protection fault for an address.
///
/// @param address The address that is not canonical.
///
/// @return The error.
pub fn protection(address: u64) -> StepError {
    let cause = Protection::NonCanonical { address };
    StepError::Exception(Exception::GeneralProtection(cause))
}

/// @brief A stack fault.
///
/// @param address The address that is not canonical.
///
/// @return The error.
pub fn stack_fault(address: u64) -> StepError {
    StepError::Exception(Exception::StackFault { address })
}
