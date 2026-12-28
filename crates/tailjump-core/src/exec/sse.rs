/*
 * @file sse.rs
 * @brief The instructions with vector registers.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The instructions with vector registers.
//!
//! An operand of 128 bits in memory has to be at a multiple of 16, except in
//! `movdqu`. That is checked before anything else about the address.
//!
//! A scalar is the lowest element of a register, with 32 or 64 bits, and in
//! memory it can be anywhere. What is computed with it is in `float`.

use core::cmp::Ordering;

use super::error::{Exception, Protection, StepError};
use super::float::{self, Format};
use super::{Executor, Flow, alu, operand};
use crate::cpu::Flags;
use crate::inst::{Mem, Operand, Width, Xmm};

/// @brief Turns 64 bits into a vector register.
///
/// @param low The lower half.
///
/// @param high The upper half.
///
/// @return The register.
fn join(low: u64, high: u64) -> u128 {
    u128::from(high) << 64 | u128::from(low)
}

impl Executor<'_> {
    /// @brief Finds the address of an operand of 128 bits.
    ///
    /// @param mem The operand.
    ///
    /// @param aligned Whether it has to be a multiple of 16.
    ///
    /// @return The address.
    ///
    /// @retval `Err(StepError::Exception)` It has to be one and is not.
    fn vector_address(&self, mem: &Mem, aligned: bool) -> Result<u64, StepError> {
        let address = operand::address(self.cpu, mem);
        if aligned && address & 0xf != 0 {
            let cause = Protection::Misaligned { address };
            return Err(Exception::GeneralProtection(cause).into());
        }
        Ok(address)
    }

    /// @brief Reads an operand of 128 bits.
    ///
    /// @param from The operand.
    ///
    /// @param aligned Whether its address has to be a multiple of 16.
    ///
    /// @return Its value.
    ///
    /// @retval `Err(StepError)` It is in memory that cannot be read, or it is
    /// not of that size.
    fn read_vector(&self, from: &Operand, aligned: bool) -> Result<u128, StepError> {
        match from {
            Operand::Xmm(xmm) => Ok(self.cpu.xmm(*xmm)),
            Operand::Mem(mem) if mem.width == Width::W128 => {
                let address = self.vector_address(mem, aligned)?;
                let mut bytes = [0; 16];
                self.space
                    .read(address, &mut bytes)
                    .map_err(|fault| Exception::access(fault, operand::in_stack(mem)))?;
                Ok(u128::from_le_bytes(bytes))
            }
            _ => Err(self.unsupported()),
        }
    }

    /// @brief `movdqa` and `movdqu`.
    ///
    /// @param aligned Whether an address has to be a multiple of 16.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    pub(super) fn copy_vector(&mut self, aligned: bool) -> Result<Flow, StepError> {
        match self.inst.operands() {
            [Operand::Xmm(to), from] => {
                let value = self.read_vector(from, aligned)?;
                self.cpu.set_xmm(*to, value);
            }
            [Operand::Mem(to), Operand::Xmm(from)] if to.width == Width::W128 => {
                let address = self.vector_address(to, aligned)?;
                let bytes = self.cpu.xmm(*from).to_le_bytes();
                self.store(address, &bytes, operand::in_stack(to))?;
            }
            _ => return Err(self.unsupported()),
        }
        Ok(Flow::Next)
    }

    /// @brief `movd`, of 32 or 64 bits.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    pub(super) fn movd(&mut self) -> Result<Flow, StepError> {
        let [to, from] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let value = match from {
            Operand::Xmm(from) => operand::halves(self.cpu.xmm(*from)).0,
            from => self.read(from)?,
        };
        let value = value & self.inst.width().mask();
        match to {
            Operand::Xmm(to) => self.cpu.set_xmm(*to, value.into()),
            to => self.write(to, value)?,
        }
        Ok(Flow::Next)
    }

    /// @brief `movhps` and `movlps`.
    ///
    /// @param upper Whether it is about the upper half.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    pub(super) fn copy_half(&mut self, upper: bool) -> Result<Flow, StepError> {
        match self.inst.operands() {
            [Operand::Xmm(to), from @ Operand::Mem(_)] => {
                let half = self.read(from)?;
                let (low, high) = operand::halves(self.cpu.xmm(*to));
                let value = if upper {
                    join(low, half)
                } else {
                    join(half, high)
                };
                self.cpu.set_xmm(*to, value);
            }
            [to @ Operand::Mem(_), Operand::Xmm(from)] => {
                let (low, high) = operand::halves(self.cpu.xmm(*from));
                self.write(to, if upper { high } else { low })?;
            }
            _ => return Err(self.unsupported()),
        }
        Ok(Flow::Next)
    }

    /// @brief `pmovmskb`.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    pub(super) fn pmovmskb(&mut self) -> Result<Flow, StepError> {
        let [Operand::Reg(to), Operand::Xmm(from)] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let mask = super::packed::pmovmskb(self.cpu.xmm(*from));
        self.cpu.write(*to, mask);
        Ok(Flow::Next)
    }

    /// @brief An operation on two vectors that replaces the first.
    ///
    /// @param operation The operation.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    pub(super) fn packed(&mut self, operation: fn(u128, u128) -> u128) -> Result<Flow, StepError> {
        let [Operand::Xmm(to), from] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let b = self.read_vector(from, true)?;
        let result = operation(self.cpu.xmm(*to), b);
        self.cpu.set_xmm(*to, result);
        Ok(Flow::Next)
    }

    /// @brief An operation on two vectors and a constant that replaces the first.
    ///
    /// @param operation The operation.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    pub(super) fn packed_by(
        &mut self,
        operation: fn(u128, u128, u64) -> u128,
    ) -> Result<Flow, StepError> {
        let [Operand::Xmm(to), from, Operand::Imm(by)] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let b = self.read_vector(from, true)?;
        let result = operation(self.cpu.xmm(*to), b, by.cast_unsigned());
        self.cpu.set_xmm(*to, result);
        Ok(Flow::Next)
    }

    /// @brief A shift of each element, by a constant or by the lower half of a
    /// vector.
    ///
    /// @param operation The operation.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    pub(super) fn shift_elements(
        &mut self,
        operation: fn(u128, u64) -> u128,
    ) -> Result<Flow, StepError> {
        let [Operand::Xmm(to), from] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let by = match from {
            Operand::Imm(by) => by.cast_unsigned(),
            _ => super::packed::low(self.read_vector(from, true)?),
        };
        let result = operation(self.cpu.xmm(*to), by);
        self.cpu.set_xmm(*to, result);
        Ok(Flow::Next)
    }

    /// @brief A shift of a vector by a constant.
    ///
    /// @param operation The operation.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    pub(super) fn shift_vector(
        &mut self,
        operation: fn(u128, u64) -> u128,
    ) -> Result<Flow, StepError> {
        let [Operand::Xmm(to), Operand::Imm(by)] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let result = operation(self.cpu.xmm(*to), by.cast_unsigned());
        self.cpu.set_xmm(*to, result);
        Ok(Flow::Next)
    }

    /// @brief The format of the scalars of the instruction.
    ///
    /// @return The format.
    ///
    /// @retval `Err(StepError::Unsupported)` It is not of 32 or 64 bits.
    fn format(&self) -> Result<Format, StepError> {
        Format::of(self.inst.width()).ok_or_else(|| self.unsupported())
    }

    /// @brief Reads a scalar.
    ///
    /// @param from The operand. Of a register only the lowest element counts.
    ///
    /// @return Its bits.
    ///
    /// @retval `Err(StepError::Exception)` It is in memory that cannot be read.
    fn read_scalar(&self, from: &Operand) -> Result<u64, StepError> {
        Ok(self.read(from)? & self.inst.width().mask())
    }

    /// @brief Replaces the lowest element of a register and keeps the others.
    ///
    /// @param to The register.
    ///
    /// @param value The element.
    fn set_scalar(&mut self, to: Xmm, value: u64) {
        let kept = self.cpu.xmm(to) & !u128::from(self.inst.width().mask());
        self.cpu.set_xmm(to, kept | u128::from(value));
    }

    /// @brief Adds to MXCSR what a floating-point operation found.
    ///
    /// @param found The exceptions, as bits of MXCSR.
    ///
    /// @return Nothing, and the instruction can end.
    ///
    /// @retval `Err(StepError::Exception)` One of them is not masked. An exception
    /// that was already in MXCSR does not count.
    fn raise(&mut self, found: u32) -> Result<(), StepError> {
        let mxcsr = self.cpu.mxcsr();
        self.cpu.set_mxcsr(mxcsr | found);
        if float::unmasked(found, mxcsr) == 0 {
            Ok(())
        } else {
            Err(Exception::FloatingPoint.into())
        }
    }

    /// @brief `movss` and `movsd`. What comes from memory clears the rest of the
    /// register, and what comes from another register does not.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    pub(super) fn copy_scalar(&mut self) -> Result<Flow, StepError> {
        let [to, from] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let value = self.read_scalar(from)?;
        match (to, from) {
            (Operand::Xmm(to), Operand::Xmm(_)) => self.set_scalar(*to, value),
            (Operand::Xmm(to), Operand::Mem(_)) => self.cpu.set_xmm(*to, value.into()),
            (Operand::Mem(_), Operand::Xmm(_)) => self.write(to, value)?,
            _ => return Err(self.unsupported()),
        }
        Ok(Flow::Next)
    }

    /// @brief `divss` and `divsd`.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    pub(super) fn divide_scalars(&mut self) -> Result<Flow, StepError> {
        let [Operand::Xmm(to), from] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let format = self.format()?;
        let b = self.read_scalar(from)?;
        let a = self.read_scalar(&Operand::Xmm(*to))?;
        let (quotient, found) = float::divide(a, b, format, self.cpu.mxcsr());
        self.raise(found)?;
        self.set_scalar(*to, quotient);
        Ok(Flow::Next)
    }

    /// @brief `ucomiss` and `ucomisd`. ZF, PF and CF have the answer, and the
    /// other flags of an operation are cleared.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    pub(super) fn compare_scalars(&mut self) -> Result<Flow, StepError> {
        let [a @ Operand::Xmm(_), b] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let format = self.format()?;
        let (a, b) = (self.read_scalar(a)?, self.read_scalar(b)?);
        let (order, found) = float::compare(a, b, format, self.cpu.mxcsr());
        self.raise(found)?;
        let answer = match order {
            Some(Ordering::Greater) => Flags::NONE,
            Some(Ordering::Less) => Flags::CF,
            Some(Ordering::Equal) => Flags::ZF,
            None => Flags::ZF | Flags::PF | Flags::CF,
        };
        let kept = self.cpu.flags().without(Flags::STATUS);
        self.cpu.set_flags(kept | answer);
        Ok(Flow::Next)
    }

    /// @brief `cvtsi2ss` and `cvtsi2sd`. The integer has the size of its operand.
    ///
    /// @return Where execution goes.
    ///
    /// @retval `Err(StepError)` It was not executed.
    pub(super) fn convert_integer(&mut self) -> Result<Flow, StepError> {
        let [Operand::Xmm(to), from] = self.inst.operands() else {
            return Err(self.unsupported());
        };
        let width = match from {
            Operand::Reg(reg) => reg.width(),
            Operand::Mem(mem) => mem.width,
            _ => return Err(self.unsupported()),
        };
        let format = self.format()?;
        let value = alu::sign_extend(self.read(from)?, width);
        let (number, found) = float::from_integer(value, format, self.cpu.mxcsr());
        self.raise(found)?;
        self.set_scalar(*to, number);
        Ok(Flow::Next)
    }
}
