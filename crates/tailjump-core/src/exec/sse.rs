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

use super::error::{Exception, Protection, StepError};
use super::{Executor, Flow, operand};
use crate::inst::{Mem, Operand, Width};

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
}
