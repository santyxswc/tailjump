/*
 * @file operand.rs
 * @brief Addresses and values of the operands.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Addresses and values of the operands.

use super::error::Exception;
use crate::cpu::Cpu;
use crate::inst::{Gpr, Mem, Operand, Reg, Width};
use crate::mem::AddressSpace;

/// @brief The offset of a memory operand inside its segment, which is what
/// `lea` computes.
///
/// @param cpu The registers.
///
/// @param mem The operand.
///
/// @return The offset, cut to the size of the addresses.
pub fn offset(cpu: &Cpu, mem: &Mem) -> u64 {
    let register =
        |gpr: Option<Gpr>| gpr.map_or(0, |gpr| cpu.read(Reg::new(gpr, mem.address_width)));
    register(mem.base)
        .wrapping_add(register(mem.index).wrapping_mul(mem.scale.factor().into()))
        .wrapping_add_signed(mem.displacement)
        & mem.address_width.mask()
}

/// @brief The address of a memory operand.
///
/// @param cpu The registers.
///
/// @param mem The operand.
///
/// @return The address.
pub fn address(cpu: &Cpu, mem: &Mem) -> u64 {
    let base = mem.segment.map_or(0, |segment| cpu.segment_base(segment));
    base.wrapping_add(offset(cpu, mem))
}

/// @brief Tells whether a memory operand goes through the stack segment.
///
/// It only decides which exception an address that is not canonical raises.
///
/// @param mem The operand.
///
/// @return Whether its base is RSP or RBP and nothing replaces the segment.
pub const fn in_stack(mem: &Mem) -> bool {
    mem.segment.is_none() && matches!(mem.base, Some(Gpr::Rsp | Gpr::Rbp))
}

/// @brief Cuts a vector register in two.
///
/// @param value The register.
///
/// @return The lower half and the upper one.
pub fn halves(value: u128) -> (u64, u64) {
    let [low, high] = [value, value >> 64].map(|half| half & u128::from(u64::MAX));
    // Both always fit after the mask.
    let half = |value| u64::try_from(value).unwrap_or_default();
    (half(low), half(high))
}

/// @brief Reads from memory.
///
/// @param space The memory.
///
/// @param address The address.
///
/// @param width The size, 64 bits at most. Of a larger one nothing is read.
///
/// @param stack Whether the access goes through the stack segment.
///
/// @return The value, with zeros above it.
///
/// @retval `Err(Exception)` It cannot be read.
pub fn load(
    space: &AddressSpace,
    address: u64,
    width: Width,
    stack: bool,
) -> Result<u64, Exception> {
    let mut bytes = [0; 8];
    let part = bytes.get_mut(..width.bytes().into()).unwrap_or_default();
    space
        .read(address, part)
        .map_err(|fault| Exception::access(fault, stack))?;
    Ok(u64::from_le_bytes(bytes))
}

/// @brief Reads an operand.
///
/// @param cpu The registers.
///
/// @param space The memory.
///
/// @param operand The operand.
///
/// @return A register or memory with zeros above it, an immediate as it is
/// extended, the address of a branch, or the lower half of a vector register.
///
/// @retval `Err(Exception)` It is in memory that cannot be read.
#[inline]
pub fn read(cpu: &Cpu, space: &AddressSpace, operand: &Operand) -> Result<u64, Exception> {
    match operand {
        Operand::Reg(reg) => Ok(cpu.read(*reg)),
        Operand::Xmm(xmm) => Ok(halves(cpu.xmm(*xmm)).0),
        Operand::Mem(mem) => load(space, address(cpu, mem), mem.width, in_stack(mem)),
        Operand::Imm(value) => Ok(value.cast_unsigned()),
        Operand::Target(address) => Ok(*address),
    }
}
