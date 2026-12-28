/*
 * @file exec.rs
 * @brief The effect of each instruction on the processor and the memory.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The effect of each instruction on the processor and the memory.
//!
//! [`step`] fetches, decodes and executes the instruction at RIP. [`fetch`] and
//! [`execute`] are its two halves, for whoever wants to look at the instruction
//! or already has it. There is no loop here, and nothing that observes.
//!
//! ```
//! use tailjump_core::cpu::Cpu;
//! use tailjump_core::exec::{Step, StepError, execute};
//! use tailjump_core::inst::{Gpr, Inst, Mnemonic, Operand, Reg, Width};
//! use tailjump_core::mem::AddressSpace;
//!
//! fn push_rax(cpu: &mut Cpu, space: &mut AddressSpace) -> Result<(), StepError> {
//!     let rax = Operand::Reg(Reg::new(Gpr::Rax, Width::W64));
//!     let push = Inst::new(Mnemonic::Push, Width::W64, 1, &[rax]).expect("one operand");
//!     let (rsp, rip) = (cpu.gpr(Gpr::Rsp), cpu.rip());
//!
//!     // If the stack cannot be written this returns, and RSP is the same.
//!     assert_eq!(execute(cpu, space, &push)?, Step::Finished);
//!     assert_eq!((cpu.gpr(Gpr::Rsp), cpu.rip()), (rsp - 8, rip + 1));
//!     Ok(())
//! }
//! ```
//!
//! # An instruction happens or does not
//!
//! After an error the registers, the flags and the memory are what they were.
//! There are two exceptions, as in a processor. `int3` is a trap: RIP is after
//! it. And a floating-point exception adds its flags to MXCSR, which is where a
//! program finds out what it was.
//! No instruction of the list writes to two places of memory, so the order is
//! always the same: everything that can fail is read or checked, then the one
//! write to memory is done, which is complete or nothing, and the registers
//! change at the end.
//!
//! # Repeated string instructions
//!
//! With a repeat prefix, a call does one iteration, as a processor does when it
//! is traced. RIP stays on the instruction until the last one. A fault in the
//! middle therefore leaves the registers at the iteration that failed, and
//! calling again continues from there.
//!
//! # What the architecture leaves undefined
//!
//! [`undefined`] says which flags and results are undefined, and has the table
//! of what is produced for them.

mod alu;
mod error;
mod float;
mod operand;
mod packed;
mod sse;
mod undefined;

use alloc::string::ToString;

pub use error::{Exception, Protection, StepError};
pub use undefined::{Undefined, undefined};

use crate::cpu::cpuid::cpuid;
use crate::cpu::{Cpu, Flags};
use crate::inst::{DecodeError, Decoder, Gpr, Inst, Mem, Mnemonic, Operand, Reg, Repeat, Width};
use crate::machine::Write;
use crate::mem::{Access, AddressSpace};
use alu::{Outcome, Product};

/// @brief What an executed instruction leaves to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[must_use]
pub enum Step {
    /// @brief Nothing. RIP is at the next instruction to execute.
    Finished,
    /// @brief One iteration of a repeated string instruction is done, and there
    /// are more. RIP is still at the instruction.
    Repeating,
    /// @brief The program calls the kernel, and the caller has to answer. RIP
    /// and RCX have the address of the next instruction, and R11 has RFLAGS.
    Syscall,
}

/// @brief Where execution goes after an instruction.
enum Flow {
    /// @brief To the next one.
    Next,
    /// @brief To the same one again.
    Again,
    /// @brief To an address that has been checked.
    Jump(u64),
    /// @brief To the kernel.
    Kernel,
}

/// @brief Executes the instruction at RIP, or one iteration of it.
///
/// @param cpu The processor.
///
/// @param space The memory.
///
/// @param decoder What reads the bytes.
///
/// @return What is left to do.
///
/// @retval `Err(StepError)` The instruction was not executed. Nothing changed,
/// except what [`StepError`] says.
pub fn step<D: Decoder>(
    cpu: &mut Cpu,
    space: &mut AddressSpace,
    decoder: &D,
) -> Result<Step, StepError> {
    let inst = fetch(cpu, space, decoder)?;
    execute(cpu, space, &inst)
}

/// @brief Reads and decodes the instruction at RIP.
///
/// Only the bytes that the instruction has are needed: one that ends just
/// before a page that cannot be executed is read without a fault.
///
/// @param cpu The processor.
///
/// @param space The memory.
///
/// @param decoder What reads the bytes.
///
/// @return The instruction.
///
/// @retval `Err(StepError::Exception)` The bytes cannot be executed, or are not
/// an instruction that the announced processor has.
///
/// @retval `Err(StepError::Unsupported)` The decoder has no representation for
/// the instruction.
pub fn fetch<D: Decoder>(cpu: &Cpu, space: &AddressSpace, decoder: &D) -> Result<Inst, StepError> {
    let rip = cpu.rip();
    let refuse = |fault| Exception::access(fault, false);
    // As long as the longest instruction.
    let mut buffer = [0; 15];
    let available = space.accessible_prefix(rip, Inst::MAX_LENGTH.into(), Access::Execute);
    let length = usize::try_from(available).unwrap_or_default();
    let bytes = buffer.get_mut(..length).unwrap_or_default();
    space.fetch(rip, bytes).map_err(refuse)?;
    match decoder.decode(bytes, rip) {
        Ok(inst) => Ok(inst),
        Err(DecodeError::NeedMoreBytes) => {
            // The next byte is the one that the processor cannot fetch.
            let next = rip.wrapping_add(available);
            if available < Inst::MAX_LENGTH.into() {
                space.check(next, 1, Access::Execute).map_err(refuse)?;
            }
            // With all the bytes a decoder never asks for more.
            Err(Exception::InvalidOpcode.into())
        }
        Err(DecodeError::Invalid | DecodeError::Absent { .. }) => {
            Err(Exception::InvalidOpcode.into())
        }
        Err(DecodeError::Unsupported { length, mnemonic }) => {
            Err(StepError::Unsupported { length, mnemonic })
        }
    }
}

/// @brief Executes a decoded instruction, or one iteration of it.
///
/// @param cpu The processor, with RIP at the instruction.
///
/// @param space The memory.
///
/// @param inst The instruction, decoded for that address.
///
/// @return What is left to do.
///
/// @retval `Err(StepError::Exception)` The processor raises an exception.
///
/// @retval `Err(StepError::Unsupported)` The operands are not those that
/// [`Mnemonic`] documents. A decoder does not produce such an instruction.
///
/// @retval `Err(StepError::Limit)` Memory needs more pages than were granted.
///
/// @post After an error, the processor and the memory have not changed, except
/// RIP after [`Exception::Breakpoint`] and the flags of MXCSR after
/// [`Exception::FloatingPoint`].
pub fn execute(cpu: &mut Cpu, space: &mut AddressSpace, inst: &Inst) -> Result<Step, StepError> {
    perform(cpu, space, inst, None).map(|effect| effect.step)
}

/// @brief What an executed instruction did, for whoever observes it.
pub(crate) struct Effect {
    /// @brief What is left to do.
    pub step: Step,
    /// @brief Whether it was a branch that was taken, even to the instruction
    /// that follows it.
    pub jumped: bool,
}

/// @brief Does what [`execute`] says, and tells more about it.
///
/// @param cpu The processor, with RIP at the instruction.
///
/// @param space The memory.
///
/// @param inst The instruction, decoded for that address.
///
/// @param write Receives the write to memory, if somebody wants it and there is
/// one. No instruction does two.
///
/// @return What the instruction did.
///
/// @retval `Err(StepError)` It was not executed. Nothing changed, except what
/// [`StepError`] says.
pub(crate) fn perform(
    cpu: &mut Cpu,
    space: &mut AddressSpace,
    inst: &Inst,
    write: Option<&mut Option<Write>>,
) -> Result<Effect, StepError> {
    let next = cpu.rip().wrapping_add(inst.length().into());
    let mut executor = Executor {
        cpu,
        space,
        inst,
        next,
        write,
    };
    let flow = executor.run()?;
    let jumped = matches!(flow, Flow::Jump(_));
    let (rip, step) = match flow {
        Flow::Next => (next, Step::Finished),
        Flow::Again => (cpu.rip(), Step::Repeating),
        Flow::Jump(target) => (target, Step::Finished),
        Flow::Kernel => (next, Step::Syscall),
    };
    cpu.set_rip(rip);
    cpu.set_time_stamp(cpu.time_stamp().wrapping_add(1));
    Ok(Effect { step, jumped })
}

/// @brief An instruction and what it works on.
struct Executor<'a> {
    /// @brief The processor. Only `int3` changes RIP here.
    cpu: &'a mut Cpu,
    /// @brief The memory.
    space: &'a mut AddressSpace,
    /// @brief The instruction.
    inst: &'a Inst,
    /// @brief Address of the instruction after it.
    next: u64,
    /// @brief Receives the write to memory, if somebody wants it.
    write: Option<&'a mut Option<Write>>,
}

impl Executor<'_> {
    /// @brief Executes the instruction, without moving RIP.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    // One arm for each operation, and none of them has more than a few lines.
    #[allow(clippy::too_many_lines)]
    fn run(&mut self) -> Result<Flow, StepError> {
        match self.inst.mnemonic() {
            Mnemonic::Adc => self.combine(alu::adc),
            Mnemonic::Add => self.combine(alu::add),
            Mnemonic::And => self.combine(alu::and),
            Mnemonic::Bsf => self.scan(u64::trailing_zeros),
            Mnemonic::Bsr => self.scan(|value| 63_u32.wrapping_sub(value.leading_zeros())),
            Mnemonic::Bswap => self.bswap(),
            Mnemonic::Bt => self.bt(None),
            Mnemonic::Btr => self.bt(Some(|value, bit| value & !bit)),
            Mnemonic::Bts => self.bt(Some(|value, bit| value | bit)),
            Mnemonic::Call => self.call(),
            Mnemonic::Cdqe => self.cdqe(),
            Mnemonic::Cld => {
                self.cpu.set_flags(self.cpu.flags().without(Flags::DF));
                Ok(Flow::Next)
            }
            Mnemonic::Cmp => self.compare(alu::sub),
            Mnemonic::Cmps => self.repeated(Self::cmps),
            Mnemonic::Cmpxchg => self.cmpxchg(),
            Mnemonic::Cpuid => {
                self.cpuid();
                Ok(Flow::Next)
            }
            Mnemonic::Cqo => self.cqo(),
            Mnemonic::Cvtsi2ss => self.convert_integer(),
            Mnemonic::Dec => self.modify(alu::dec),
            Mnemonic::Div => self.divide(alu::div),
            Mnemonic::Divss => self.divide_scalars(),
            // Every access ends before the next one starts, so there is nothing
            // to wait for.
            Mnemonic::Endbr64
            | Mnemonic::Lfence
            | Mnemonic::Mfence
            | Mnemonic::Nop
            | Mnemonic::Sfence => Ok(Flow::Next),
            Mnemonic::Hlt => Err(Exception::GeneralProtection(Protection::Privileged).into()),
            Mnemonic::Idiv => self.divide(alu::idiv),
            Mnemonic::Imul => self.imul(),
            Mnemonic::Inc => self.modify(alu::inc),
            Mnemonic::Int3 => {
                self.cpu.set_rip(self.next);
                Err(Exception::Breakpoint.into())
            }
            Mnemonic::Jmp => match self.inst.operands() {
                [to] => self.target(to).map(Flow::Jump),
                _ => Err(self.unsupported()),
            },
            Mnemonic::Lea => match self.inst.operands() {
                [Operand::Reg(to), Operand::Mem(from)] => {
                    self.cpu.write(*to, operand::offset(self.cpu, from));
                    Ok(Flow::Next)
                }
                _ => Err(self.unsupported()),
            },
            Mnemonic::Leave => self.leave(),
            Mnemonic::Lods => self.repeated(Self::lods),
            Mnemonic::Loop => self.count_down(),
            Mnemonic::Mov | Mnemonic::Movzx => self.copy(|value, _| value),
            Mnemonic::Movd => self.movd(),
            Mnemonic::Movdqa => self.copy_vector(true),
            Mnemonic::Movdqu => self.copy_vector(false),
            Mnemonic::Movhps => self.copy_half(true),
            Mnemonic::Movlps => self.copy_half(false),
            Mnemonic::Movs => self.repeated(Self::movs),
            Mnemonic::Movss => self.copy_scalar(),
            Mnemonic::Movsx => {
                self.copy(|value, width| alu::sign_extend(value, width).cast_unsigned())
            }
            Mnemonic::Mul => self.mul(),
            Mnemonic::Neg => self.modify(alu::neg),
            Mnemonic::Not => self.modify(alu::not),
            Mnemonic::Or => self.combine(alu::or),
            Mnemonic::Paddd => self.packed(packed::paddd),
            Mnemonic::Pand => self.packed(packed::pand),
            Mnemonic::Pcmpeqb => self.packed(packed::pcmpeqb),
            Mnemonic::Pcmpeqd => self.packed(packed::pcmpeqd),
            Mnemonic::Pmovmskb => self.pmovmskb(),
            Mnemonic::Pop => self.pop(),
            Mnemonic::Por => self.packed(packed::por),
            Mnemonic::Pshufd => self.packed_by(packed::pshufd),
            Mnemonic::Pslld => self.shift_elements(packed::pslld),
            Mnemonic::Pslldq => self.shift_vector(packed::pslldq),
            Mnemonic::Psrld => self.shift_elements(packed::psrld),
            Mnemonic::Psrldq => self.shift_vector(packed::psrldq),
            Mnemonic::Psubb => self.packed(packed::psubb),
            Mnemonic::Punpckhbw => self.packed(packed::punpckhbw),
            Mnemonic::Punpckhdq => self.packed(packed::punpckhdq),
            Mnemonic::Punpckhwd => self.packed(packed::punpckhwd),
            Mnemonic::Punpcklbw => self.packed(packed::punpcklbw),
            Mnemonic::Punpckldq => self.packed(packed::punpckldq),
            Mnemonic::Punpcklqdq => self.packed(packed::punpcklqdq),
            Mnemonic::Punpcklwd => self.packed(packed::punpcklwd),
            Mnemonic::Push => self.push(),
            Mnemonic::Pxor => self.packed(packed::pxor),
            Mnemonic::Rdtsc => {
                self.rdtsc();
                Ok(Flow::Next)
            }
            Mnemonic::Ret => self.ret(),
            Mnemonic::Rol => self.shift(alu::rol),
            Mnemonic::Ror => self.shift(alu::ror),
            Mnemonic::Sar => self.shift(alu::sar),
            Mnemonic::Sbb => self.combine(alu::sbb),
            Mnemonic::Scas => self.repeated(Self::scas),
            Mnemonic::Shl => self.shift(alu::shl),
            Mnemonic::Shld => self.double_shift(alu::shld),
            Mnemonic::Shr => self.shift(alu::shr),
            Mnemonic::Shrd => self.double_shift(alu::shrd),
            Mnemonic::Shufps => self.packed_by(packed::shufps),
            Mnemonic::Std => {
                self.cpu.set_flags(self.cpu.flags() | Flags::DF);
                Ok(Flow::Next)
            }
            Mnemonic::Stos => self.repeated(Self::stos),
            Mnemonic::Sub => self.combine(alu::sub),
            Mnemonic::Syscall => {
                self.cpu.set_gpr(Gpr::Rcx, self.next);
                self.cpu.set_gpr(Gpr::R11, self.cpu.rflags());
                Ok(Flow::Kernel)
            }
            Mnemonic::Test => self.compare(alu::and),
            Mnemonic::Ucomiss => self.compare_scalars(),
            Mnemonic::Ud2 => Err(Exception::InvalidOpcode.into()),
            Mnemonic::Xadd => self.xadd(),
            Mnemonic::Xchg => self.xchg(),
            Mnemonic::Xor => self.combine(alu::xor),
            Mnemonic::Cmovcc(condition) => self.cmov(self.cpu.flags().holds(condition)),
            Mnemonic::Jcc(condition) => {
                let [to @ Operand::Target(_)] = self.inst.operands() else {
                    return Err(self.unsupported());
                };
                if self.cpu.flags().holds(condition) {
                    self.target(to).map(Flow::Jump)
                } else {
                    Ok(Flow::Next)
                }
            }
            Mnemonic::Setcc(condition) => {
                let [to] = self.inst.operands() else {
                    return Err(self.unsupported());
                };
                self.write(to, self.cpu.flags().holds(condition).into())?;
                Ok(Flow::Next)
            }
        }
    }

    /// @brief The error for operands that the mnemonic does not take.
    ///
    /// @return The error.
    fn unsupported(&self) -> StepError {
        StepError::Unsupported {
            length: self.inst.length(),
            mnemonic: self.inst.mnemonic().to_string(),
        }
    }

    /// @brief Reads an operand.
    ///
    /// @param from The operand.
    ///
    /// @return Its value.
    ///
    /// @retval `Err(StepError::Exception)` It is in memory that cannot be read.
    #[inline]
    fn read(&mut self, from: &Operand) -> Result<u64, StepError> {
        match from {
            Operand::Mem(mem) => {
                let address = operand::address(self.cpu, mem);
                self.load(address, mem.width, operand::in_stack(mem))
            }
            _ => Ok(operand::read(self.cpu, self.space, from)?),
        }
    }

    /// @brief Reads from memory.
    ///
    /// @param address The address.
    ///
    /// @param width The size, 64 bits at most. Of a larger one nothing is
    /// read.
    ///
    /// @param stack Whether the access goes through the stack segment.
    ///
    /// @return The value, with zeros above it.
    ///
    /// @retval `Err(StepError::Exception)` It cannot be read.
    fn load(&mut self, address: u64, width: Width, stack: bool) -> Result<u64, StepError> {
        let space = &mut *self.space;
        let value = match width {
            Width::W8 => space
                .read_array(address)
                .map(u8::from_le_bytes)
                .map(u64::from),
            Width::W16 => space
                .read_array(address)
                .map(u16::from_le_bytes)
                .map(u64::from),
            Width::W32 => space
                .read_array(address)
                .map(u32::from_le_bytes)
                .map(u64::from),
            Width::W64 => space.read_array(address).map(u64::from_le_bytes),
            Width::W128 => Ok(0),
        };
        Ok(value.map_err(|fault| Exception::access(fault, stack))?)
    }

    /// @brief Reads an operand that will be written afterwards.
    ///
    /// The processor asks for the permission to write before it reads, so that
    /// is the one that a fault is about.
    ///
    /// @param from The operand.
    ///
    /// @return Its value.
    ///
    /// @retval `Err(StepError::Exception)` It is in memory that cannot be read
    /// and written.
    fn read_to_update(&mut self, from: &Operand) -> Result<u64, StepError> {
        if let Operand::Mem(mem) = from {
            let address = operand::address(self.cpu, mem);
            self.space
                .check(address, mem.width.bytes().into(), Access::Write)
                .map_err(|fault| Exception::access(fault, operand::in_stack(mem)))?;
        }
        self.read(from)
    }

    /// @brief Writes an operand. It has to be the first change of all.
    ///
    /// @param to The operand.
    ///
    /// @param value The value. The bits that do not fit are dropped.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(StepError)` It is in memory that cannot be written, or it is
    /// not a place. Nothing changed.
    fn write(&mut self, to: &Operand, value: u64) -> Result<(), StepError> {
        match to {
            Operand::Reg(reg) => {
                self.cpu.write(*reg, value);
                Ok(())
            }
            Operand::Mem(mem) if mem.width != Width::W128 => {
                let address = operand::address(self.cpu, mem);
                let bytes = value.to_le_bytes();
                let bytes = bytes.get(..mem.width.bytes().into()).unwrap_or_default();
                self.store(address, bytes, operand::in_stack(mem))
            }
            _ => Err(self.unsupported()),
        }
    }

    /// @brief Writes to memory.
    ///
    /// @param address The address.
    ///
    /// @param bytes What is written, 16 bytes at most.
    ///
    /// @param stack Whether the access goes through the stack segment.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(StepError)` It cannot be written. Nothing changed.
    fn store(&mut self, address: u64, bytes: &[u8], stack: bool) -> Result<(), StepError> {
        let refuse = |error| StepError::write(error, stack);
        let Some(record) = &mut self.write else {
            return self.space.write(address, bytes).map_err(refuse);
        };
        let mut spans = [None; 2];
        let mut free = spans.iter_mut();
        self.space
            .write_with(address, bytes, |span| {
                if let Some(slot) = free.next() {
                    *slot = Some(span);
                }
            })
            .map_err(refuse)?;
        **record = Some(Write {
            instruction: self.cpu.rip(),
            address,
            length: u8::try_from(bytes.len()).unwrap_or(u8::MAX),
            spans,
        });
        Ok(())
    }

    /// @brief An operation on two operands that replaces the first.
    ///
    /// @param operation The operation.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn combine(
        &mut self,
        operation: fn(u64, u64, Width, Flags) -> Outcome,
    ) -> Result<Flow, StepError> {
        let [to, from] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let width = self.inst.width();
        let b = self.read(from)? & width.mask();
        let a = self.read_to_update(to)? & width.mask();
        let (result, flags) = operation(a, b, width, self.cpu.flags());
        self.write(to, result)?;
        self.cpu.set_flags(flags);
        Ok(Flow::Next)
    }

    /// @brief An operation on two operands that only leaves the flags.
    ///
    /// @param operation The operation.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn compare(
        &mut self,
        operation: fn(u64, u64, Width, Flags) -> Outcome,
    ) -> Result<Flow, StepError> {
        let [left, right] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let width = self.inst.width();
        let a = self.read(left)? & width.mask();
        let b = self.read(right)? & width.mask();
        let (_, flags) = operation(a, b, width, self.cpu.flags());
        self.cpu.set_flags(flags);
        Ok(Flow::Next)
    }

    /// @brief An operation on one operand.
    ///
    /// @param operation The operation.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn modify(&mut self, operation: fn(u64, Width, Flags) -> Outcome) -> Result<Flow, StepError> {
        let [to] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let width = self.inst.width();
        let a = self.read_to_update(to)? & width.mask();
        let (result, flags) = operation(a, width, self.cpu.flags());
        self.write(to, result)?;
        self.cpu.set_flags(flags);
        Ok(Flow::Next)
    }

    /// @brief A shift by a count.
    ///
    /// A count of zero writes the same value again. So memory has to be
    /// writable, and the upper half of a 32-bit register is cleared.
    ///
    /// @param operation The operation. It receives the count as it is.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn shift(
        &mut self,
        operation: fn(u64, u64, Width, Flags) -> Outcome,
    ) -> Result<Flow, StepError> {
        let [to, count] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let width = self.inst.width();
        let count = self.read(count)?;
        let a = self.read_to_update(to)? & width.mask();
        let (result, flags) = operation(a, count, width, self.cpu.flags());
        self.write(to, result)?;
        self.cpu.set_flags(flags);
        Ok(Flow::Next)
    }

    /// @brief A shift that takes the new bits from a register.
    ///
    /// @param operation The operation. It receives the count as it is.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn double_shift(
        &mut self,
        operation: fn(u64, u64, u64, Width, Flags) -> Outcome,
    ) -> Result<Flow, StepError> {
        let [to, fill, count] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let width = self.inst.width();
        let (fill, count) = (self.read(fill)? & width.mask(), self.read(count)?);
        let a = self.read_to_update(to)? & width.mask();
        let (result, flags) = operation(a, fill, count, width, self.cpu.flags());
        self.write(to, result)?;
        self.cpu.set_flags(flags);
        Ok(Flow::Next)
    }

    /// @brief `mov`, `movzx` and `movsx`.
    ///
    /// @param extend Turns the value into one of 64 bits. It receives the size
    /// of the source.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn copy(&mut self, extend: fn(u64, Width) -> u64) -> Result<Flow, StepError> {
        let [to, from] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let width = match from {
            Operand::Reg(reg) => reg.width(),
            Operand::Mem(mem) => mem.width,
            _ => self.inst.width(),
        };
        let value = self.read(from)?;
        self.write(to, extend(value, width))?;
        Ok(Flow::Next)
    }

    /// @brief `cmovcc`. The source is read, and the destination written, also
    /// when the condition does not hold.
    ///
    /// @param holds Whether it does.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn cmov(&mut self, holds: bool) -> Result<Flow, StepError> {
        let [Operand::Reg(to), from] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let value = self.read(from)?;
        let kept = self.cpu.read(*to);
        self.cpu.write(*to, if holds { value } else { kept });
        Ok(Flow::Next)
    }

    /// @brief `xchg`.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn xchg(&mut self) -> Result<Flow, StepError> {
        let [to, Operand::Reg(from)] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let (a, b) = (self.read_to_update(to)?, self.cpu.read(*from));
        self.write(to, b)?;
        self.cpu.write(*from, a);
        Ok(Flow::Next)
    }

    /// @brief `bswap`. The undefined result for 16 bits is zero.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn bswap(&mut self) -> Result<Flow, StepError> {
        let [Operand::Reg(to)] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let swapped = self.cpu.read(*to).swap_bytes();
        let result = match to.width() {
            Width::W64 | Width::W128 => swapped,
            Width::W32 => swapped >> 32,
            Width::W16 | Width::W8 => 0,
        };
        self.cpu.write(*to, result);
        Ok(Flow::Next)
    }

    /// @brief `bsf` and `bsr`. With a source of zero, the whole destination is
    /// kept.
    ///
    /// @param find Gives the number of the bit of a value that is not zero.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn scan(&mut self, find: fn(u64) -> u32) -> Result<Flow, StepError> {
        let [Operand::Reg(to), from] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let value = self.read(from)?;
        let flags = self.cpu.flags().without(Flags::ZF);
        if value != 0 {
            self.cpu.write(*to, find(value).into());
        }
        self.cpu.set_flags(flags | Flags::ZF.when(value == 0));
        Ok(Flow::Next)
    }

    /// @brief `bt`, `btr` and `bts`. The flags other than CF are kept.
    ///
    /// @param change Gives the new value from the old one and the bit, if the
    /// instruction writes one.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn bt(&mut self, change: Option<fn(u64, u64) -> u64>) -> Result<Flow, StepError> {
        let [base, number] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let width = self.inst.width();
        let bit = self.read(number)?;
        let base = match (base, number) {
            (Operand::Mem(mem), Operand::Reg(reg)) => {
                // Whole elements before or after the operand.
                let bytes = alu::sign_extend(bit, reg.width()) >> 3;
                let distance = bytes & i64::from(width.bytes()).wrapping_neg();
                Operand::Mem(Mem {
                    displacement: mem.displacement.wrapping_add(distance),
                    ..*mem
                })
            }
            _ => *base,
        };
        let inside = bit & u64::from(width.bits().wrapping_sub(1));
        let selected = 1_u64.rotate_left(alu::shift_count(inside, Width::W64));
        let value = match change {
            Some(change) => {
                let value = self.read_to_update(&base)?;
                self.write(&base, change(value, selected))?;
                value
            }
            None => self.read(&base)?,
        };
        let flags = self.cpu.flags().without(Flags::CF);
        self.cpu
            .set_flags(flags | Flags::CF.when(value & selected != 0));
        Ok(Flow::Next)
    }

    /// @brief `cbw`, `cwde` and `cdqe`.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn cdqe(&mut self) -> Result<Flow, StepError> {
        let width = self.inst.width();
        let half = match width {
            Width::W8 | Width::W128 => return Err(self.unsupported()),
            Width::W16 => Width::W8,
            Width::W32 => Width::W16,
            Width::W64 => Width::W32,
        };
        let value = alu::sign_extend(self.cpu.gpr(Gpr::Rax), half);
        self.cpu
            .write(Reg::new(Gpr::Rax, width), value.cast_unsigned());
        Ok(Flow::Next)
    }

    /// @brief `cwd`, `cdq` and `cqo`.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn cqo(&mut self) -> Result<Flow, StepError> {
        let width = self.inst.width();
        if matches!(width, Width::W8 | Width::W128) {
            return Err(self.unsupported());
        }
        let sign = alu::sign_extend(self.cpu.gpr(Gpr::Rax), width) >> 63;
        self.cpu
            .write(Reg::new(Gpr::Rdx, width), sign.cast_unsigned());
        Ok(Flow::Next)
    }

    /// @brief `cmpxchg`. Memory is written also when the values are different,
    /// with what it already had.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn cmpxchg(&mut self) -> Result<Flow, StepError> {
        let [to, Operand::Reg(from)] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let width = self.inst.width();
        let accumulator = Reg::new(Gpr::Rax, width);
        let expected = self.cpu.read(accumulator);
        let found = self.read_to_update(to)?;
        let (_, flags) = alu::sub(expected, found, width, self.cpu.flags());
        if expected == found {
            self.write(to, self.cpu.read(*from))?;
        } else {
            // Memory was asked for permission to write, and a register is left
            // alone: with 32 bits its upper half stays, unlike in other
            // instructions.
            self.cpu.write(accumulator, found);
        }
        self.cpu.set_flags(flags);
        Ok(Flow::Next)
    }

    /// @brief `xadd`. If both operands are the same register, it gets the sum.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn xadd(&mut self) -> Result<Flow, StepError> {
        let [to, Operand::Reg(from)] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let width = self.inst.width();
        let (a, b) = (self.read_to_update(to)?, self.cpu.read(*from));
        let (sum, flags) = alu::add(a, b, width, self.cpu.flags());
        if let Operand::Reg(to) = to {
            self.cpu.write(*from, a);
            self.cpu.write(*to, sum);
        } else {
            self.write(to, sum)?;
            self.cpu.write(*from, a);
        }
        self.cpu.set_flags(flags);
        Ok(Flow::Next)
    }

    /// @brief `cpuid`.
    fn cpuid(&mut self) {
        // The lower halves are the first four bytes.
        let half = |gpr| {
            let [a, b, c, d, ..] = self.cpu.gpr(gpr).to_le_bytes();
            u32::from_le_bytes([a, b, c, d])
        };
        let leaf = cpuid(half(Gpr::Rax), half(Gpr::Rcx));
        self.cpu.set_gpr(Gpr::Rax, leaf.eax.into());
        self.cpu.set_gpr(Gpr::Rbx, leaf.ebx.into());
        self.cpu.set_gpr(Gpr::Rcx, leaf.ecx.into());
        self.cpu.set_gpr(Gpr::Rdx, leaf.edx.into());
    }

    /// @brief `rdtsc`.
    fn rdtsc(&mut self) {
        let now = self.cpu.time_stamp();
        self.cpu.set_gpr(Gpr::Rax, now & Width::W32.mask());
        self.cpu.set_gpr(Gpr::Rdx, now >> 32);
    }

    /// @brief Writes a pair of results: to RAX and RDX, or to AL and AH.
    ///
    /// @param low The one for RAX or AL.
    ///
    /// @param high The one for RDX or AH.
    fn write_pair(&mut self, low: u64, high: u64) {
        let width = self.inst.width();
        if width == Width::W8 {
            let both = (high << 8) | (low & width.mask());
            self.cpu.write(Reg::new(Gpr::Rax, Width::W16), both);
        } else {
            self.cpu.write(Reg::new(Gpr::Rax, width), low);
            self.cpu.write(Reg::new(Gpr::Rdx, width), high);
        }
    }

    /// @brief Multiplies the accumulator into a pair of registers.
    ///
    /// @param from The other factor.
    ///
    /// @param operation The operation.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn multiply_accumulator(
        &mut self,
        from: &Operand,
        operation: fn(u64, u64, Width) -> Product,
    ) -> Result<Flow, StepError> {
        let width = self.inst.width();
        let b = self.read(from)? & width.mask();
        let a = self.cpu.read(Reg::new(Gpr::Rax, width));
        let product = operation(a, b, width);
        self.write_pair(product.low, product.high);
        let flags = alu::after_product(product.overflow, self.cpu.flags());
        self.cpu.set_flags(flags);
        Ok(Flow::Next)
    }

    /// @brief `mul`.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn mul(&mut self) -> Result<Flow, StepError> {
        match self.inst.operands() {
            [from] => self.multiply_accumulator(from, alu::mul),
            _ => Err(self.unsupported()),
        }
    }

    /// @brief `imul`, in its three forms.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn imul(&mut self) -> Result<Flow, StepError> {
        let (to, a, b) = match self.inst.operands() {
            [from] => return self.multiply_accumulator(from, alu::imul),
            [to @ Operand::Reg(_), from] => (to, to, from),
            [to @ Operand::Reg(_), from, by] => (to, from, by),
            _ => return Err(self.unsupported()),
        };
        let width = self.inst.width();
        let (a, b) = (self.read(a)? & width.mask(), self.read(b)? & width.mask());
        let product = alu::imul(a, b, width);
        self.write(to, product.low)?;
        let flags = alu::after_product(product.overflow, self.cpu.flags());
        self.cpu.set_flags(flags);
        Ok(Flow::Next)
    }

    /// @brief `div` and `idiv`.
    ///
    /// @param operation Gives the quotient and the remainder. It receives the two
    /// halves of the dividend, the upper one first, and the divisor.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn divide(&mut self, operation: alu::Division) -> Result<Flow, StepError> {
        let [from] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let width = self.inst.width();
        let divisor = self.read(from)? & width.mask();
        let low = self.cpu.read(Reg::new(Gpr::Rax, width));
        let high = if width == Width::W8 {
            (self.cpu.gpr(Gpr::Rax) >> 8) & width.mask()
        } else {
            self.cpu.read(Reg::new(Gpr::Rdx, width))
        };
        let (quotient, remainder) =
            operation(high, low, divisor, width).ok_or(Exception::DivideError)?;
        self.write_pair(quotient, remainder);
        self.cpu.set_flags(alu::after_division(self.cpu.flags()));
        Ok(Flow::Next)
    }

    /// @brief The size of what an instruction pushes or pops.
    ///
    /// @return The size in bytes.
    ///
    /// @retval `Err(StepError::Unsupported)` The stack does not have elements of
    /// that size.
    fn stack_element(&self) -> Result<u64, StepError> {
        match self.inst.width() {
            Width::W16 => Ok(2),
            Width::W64 => Ok(8),
            Width::W8 | Width::W32 | Width::W128 => Err(self.unsupported()),
        }
    }

    /// @brief Reads an element of the stack.
    ///
    /// @param address Its address.
    ///
    /// @return The value.
    ///
    /// @retval `Err(StepError::Exception)` It cannot be read.
    fn load_stack(&mut self, address: u64) -> Result<u64, StepError> {
        self.load(address, self.inst.width(), true)
    }

    /// @brief Puts a value in the stack and moves RSP.
    ///
    /// @param value The value.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(StepError)` It cannot be written. RSP did not move.
    fn push_value(&mut self, value: u64) -> Result<(), StepError> {
        let size = self.stack_element()?;
        let top = self.cpu.gpr(Gpr::Rsp).wrapping_sub(size);
        let bytes = value.to_le_bytes();
        let bytes = bytes.get(..self.inst.width().bytes().into());
        self.store(top, bytes.unwrap_or_default(), true)?;
        self.cpu.set_gpr(Gpr::Rsp, top);
        Ok(())
    }

    /// @brief `push`. The operand is evaluated with RSP as it was.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn push(&mut self) -> Result<Flow, StepError> {
        let [from] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let value = self.read(from)?;
        self.push_value(value)?;
        Ok(Flow::Next)
    }

    /// @brief `pop`. The operand is evaluated with RSP already moved.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn pop(&mut self) -> Result<Flow, StepError> {
        let [to] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let size = self.stack_element()?;
        let top = self.cpu.gpr(Gpr::Rsp);
        let value = self.load_stack(top)?;
        self.cpu.set_gpr(Gpr::Rsp, top.wrapping_add(size));
        let written = self.write(to, value);
        if written.is_err() {
            self.cpu.set_gpr(Gpr::Rsp, top);
        }
        written.map(|()| Flow::Next)
    }

    /// @brief `leave`.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn leave(&mut self) -> Result<Flow, StepError> {
        let size = self.stack_element()?;
        let frame = self.cpu.gpr(Gpr::Rbp);
        let value = self.load_stack(frame)?;
        self.cpu.set_gpr(Gpr::Rsp, frame.wrapping_add(size));
        self.cpu.write(Reg::new(Gpr::Rbp, self.inst.width()), value);
        Ok(Flow::Next)
    }

    /// @brief Checks an address that execution would go to.
    ///
    /// Both vendors document that the branch is what faults if it is not
    /// canonical, before it changes anything.
    ///
    /// @param address The address.
    ///
    /// @return The same address.
    ///
    /// @retval `Err(StepError::Exception)` It is not canonical.
    fn check_target(&self, address: u64) -> Result<u64, StepError> {
        if self.space.bounds().is_canonical(address) {
            return Ok(address);
        }
        let cause = Protection::NonCanonical { address };
        Err(Exception::GeneralProtection(cause).into())
    }

    /// @brief Finds where a branch goes.
    ///
    /// @param to Its operand.
    ///
    /// @return The address.
    ///
    /// @retval `Err(StepError)` The operand cannot be read, the address is not
    /// canonical, or the branch is not one of 64 bits.
    fn target(&mut self, to: &Operand) -> Result<u64, StepError> {
        if self.inst.width() != Width::W64 {
            return Err(self.unsupported());
        }
        let address = self.read(to)?;
        self.check_target(address)
    }

    /// @brief `loop`. As in the other branches, the address is checked only if
    /// execution goes there.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn count_down(&mut self) -> Result<Flow, StepError> {
        let [to @ Operand::Target(_)] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let left = self.cpu.gpr(Gpr::Rcx).wrapping_sub(1);
        let flow = match left {
            0 => Flow::Next,
            _ => Flow::Jump(self.target(to)?),
        };
        self.cpu.set_gpr(Gpr::Rcx, left);
        Ok(flow)
    }

    /// @brief `call`. An exception of the stack comes before one of the
    /// destination.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn call(&mut self) -> Result<Flow, StepError> {
        let [to] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        if self.inst.width() != Width::W64 {
            return Err(self.unsupported());
        }
        let target = self.read(to)?;
        let top = self.cpu.gpr(Gpr::Rsp).wrapping_sub(8);
        self.space
            .check(top, 8, Access::Write)
            .map_err(|fault| Exception::access(fault, true))?;
        let target = self.check_target(target)?;
        self.push_value(self.next)?;
        Ok(Flow::Jump(target))
    }

    /// @brief `ret`.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    fn ret(&mut self) -> Result<Flow, StepError> {
        let released = match (self.inst.width(), self.inst.operands()) {
            (Width::W64, []) => 0,
            (Width::W64, [Operand::Imm(count)]) => count.cast_unsigned(),
            _ => return Err(self.unsupported()),
        };
        let top = self.cpu.gpr(Gpr::Rsp);
        let target = self.load_stack(top)?;
        let target = self.check_target(target)?;
        let top = top.wrapping_add(8).wrapping_add(released);
        self.cpu.set_gpr(Gpr::Rsp, top);
        Ok(Flow::Jump(target))
    }

    /// @brief Executes a string instruction, or one iteration of it.
    ///
    /// The prefix F2 on an instruction that does not compare is undefined, and
    /// does the same as F3.
    ///
    /// @param element What it does with one element.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` The iteration was not executed.
    fn repeated(
        &mut self,
        element: fn(&mut Self) -> Result<(), StepError>,
    ) -> Result<Flow, StepError> {
        let repeat = self.inst.repeat();
        if repeat == Repeat::Once {
            element(self)?;
            return Ok(Flow::Next);
        }
        // The prefix 67 also chooses the size of the counter.
        let mut operands = self.inst.operands().iter();
        let width = operands
            .find_map(|operand| match operand {
                Operand::Mem(mem) => Some(mem.address_width),
                _ => None,
            })
            .unwrap_or(Width::W64);
        let counter = Reg::new(Gpr::Rcx, width);
        let Some(left) = self.cpu.read(counter).checked_sub(1) else {
            return Ok(Flow::Next);
        };
        element(self)?;
        self.cpu.write(counter, left);
        let compares = matches!(self.inst.mnemonic(), Mnemonic::Cmps | Mnemonic::Scas);
        let equal = self.cpu.flags().contains(Flags::ZF);
        if left == 0 || (compares && equal != (repeat == Repeat::Rep)) {
            Ok(Flow::Next)
        } else {
            Ok(Flow::Again)
        }
    }

    /// @brief Moves the pointer of a string operand to the next element.
    ///
    /// @param mem The operand.
    fn advance(&mut self, mem: &Mem) {
        if let Some(base) = mem.base {
            let pointer = Reg::new(base, mem.address_width);
            let (address, size) = (self.cpu.read(pointer), u64::from(mem.width.bytes()));
            let moved = if self.cpu.flags().contains(Flags::DF) {
                address.wrapping_sub(size)
            } else {
                address.wrapping_add(size)
            };
            self.cpu.write(pointer, moved);
        }
    }

    /// @brief One element of `movs`.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(StepError)` It was not copied.
    fn movs(&mut self) -> Result<(), StepError> {
        let [to @ Operand::Mem(target), from @ Operand::Mem(source)] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let value = self.read(from)?;
        self.write(to, value)?;
        self.advance(target);
        self.advance(source);
        Ok(())
    }

    /// @brief One element of `cmps`.
    ///
    /// The second operand is read first. If neither can be read, that decides
    /// which address the exception is about.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(StepError)` It was not compared.
    fn cmps(&mut self) -> Result<(), StepError> {
        let [from @ Operand::Mem(source), to @ Operand::Mem(target)] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let b = self.read(to)?;
        let a = self.read(from)?;
        let (_, flags) = alu::sub(a, b, self.inst.width(), self.cpu.flags());
        self.cpu.set_flags(flags);
        self.advance(source);
        self.advance(target);
        Ok(())
    }

    /// @brief One element of `stos`.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(StepError)` It was not stored.
    fn stos(&mut self) -> Result<(), StepError> {
        let [to @ Operand::Mem(target), Operand::Reg(from)] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        self.write(to, self.cpu.read(*from))?;
        self.advance(target);
        Ok(())
    }

    /// @brief One element of `lods`.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(StepError)` It was not loaded.
    fn lods(&mut self) -> Result<(), StepError> {
        let [Operand::Reg(to), from @ Operand::Mem(source)] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let value = self.read(from)?;
        self.cpu.write(*to, value);
        self.advance(source);
        Ok(())
    }

    /// @brief One element of `scas`.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(StepError)` It was not compared.
    fn scas(&mut self) -> Result<(), StepError> {
        let [Operand::Reg(_), Operand::Mem(source)] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        self.compare(alu::sub)?;
        self.advance(source);
        Ok(())
    }
}
