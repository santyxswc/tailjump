/*
 * @file operand.rs
 * @brief Operands of an instruction.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Operands of an instruction.

use super::{Gpr, Reg, Width, Xmm};

/// @brief A segment whose base is not zero in 64-bit mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Segment {
    /// @brief FS, where Linux programs keep the thread pointer.
    Fs,
    /// @brief GS.
    Gs,
}

/// @brief What the index register is multiplied by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Scale {
    /// @brief By 1.
    #[default]
    One,
    /// @brief By 2.
    Two,
    /// @brief By 4.
    Four,
    /// @brief By 8.
    Eight,
}

impl Scale {
    /// @brief The factor.
    ///
    /// @return 1, 2, 4 or 8.
    #[must_use]
    pub const fn factor(self) -> u8 {
        match self {
            Self::One => 1,
            Self::Two => 2,
            Self::Four => 4,
            Self::Eight => 8,
        }
    }
}

/// @brief A memory operand, as an expression over the state of the processor.
///
/// The address is
/// `segment base + (base + index * scale + displacement) mod 2^address_width`.
/// The registers are read with `address_width` bits, and the final sum wraps at
/// 64 bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Mem {
    /// @brief Segment whose base is added, if it is not zero by definition.
    pub segment: Option<Segment>,
    /// @brief Base register. There is none for an operand relative to the
    /// instruction pointer, whose address is already in the displacement.
    pub base: Option<Gpr>,
    /// @brief Index register, never RSP.
    pub index: Option<Gpr>,
    /// @brief Factor of the index register, [`Scale::One`] without one.
    pub scale: Scale,
    /// @brief Size of the address: [`Width::W64`], or [`Width::W32`] with the
    /// prefix 67.
    pub address_width: Width,
    /// @brief Size of the access. For `lea`, which does not access memory, it is
    /// the operand size.
    pub width: Width,
    /// @brief Constant part, sign-extended from `address_width`.
    pub displacement: i64,
}

impl Mem {
    /// @brief An operand at a constant address, with 64-bit addressing.
    ///
    /// It is also the shortest way to write any other operand: the remaining
    /// fields come from it with `..`.
    ///
    /// @param address The address.
    ///
    /// @param width Size of the access.
    ///
    /// @return The operand.
    #[must_use]
    pub const fn absolute(address: u64, width: Width) -> Self {
        Self {
            segment: None,
            base: None,
            index: None,
            scale: Scale::One,
            address_width: Width::W64,
            width,
            displacement: address.cast_signed(),
        }
    }
}

/// @brief An operand of an instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Operand {
    /// @brief A general-purpose register or a part of one.
    Reg(Reg),
    /// @brief A vector register. How many of its bits are used is up to the
    /// operation and its width.
    Xmm(Xmm),
    /// @brief A place in memory.
    Mem(Mem),
    /// @brief A constant.
    ///
    /// It is sign-extended to 64 bits from the operand size, whatever the
    /// encoding stores: `mov eax, 0xffffffff` and `and eax, -1` both hold -1.
    /// The count of a shift or of a rotation, the number of a bit, the operand of
    /// `ret` and the byte that says how `pshufd` and `shufps` choose are not
    /// signed and are zero-extended. None of them is masked.
    Imm(i64),
    /// @brief Address that a relative branch goes to.
    Target(u64),
}
