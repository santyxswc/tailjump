/*
 * @file inst.rs
 * @brief The instruction representation that the engine executes.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief The instruction representation that the engine executes.
//!
//! An [`Inst`] says everything that is needed to execute one instruction, so
//! that nothing has to look at the bytes again. A [`Decoder`] produces it. The
//! rules below hold for every decoder:
//!
//! * One [`Mnemonic`] stands for one operation. Its width is not part of the
//!   name: `movsb` and `movsq` are both [`Mnemonic::Movs`].
//! * Addresses are resolved. A branch target and a memory operand relative to
//!   the instruction pointer hold the final address, so an `Inst` is only valid
//!   at the address it was decoded for.
//! * Immediates are already extended, see [`Operand::Imm`].
//! * What the processor ignores is not there: segment overrides other than FS
//!   and GS, `rep` on an instruction that is not a string instruction,
//!   `notrack`, and an operand-size prefix that changes nothing.
//! * Implicit operands are listed only where a prefix can change them, which is
//!   the case of the string instructions. The others are in the documentation
//!   of each [`Mnemonic`].
//!
//! ```
//! use tailjump_core::inst::{Gpr, Inst, Mem, Mnemonic, Operand, Reg, Width};
//!
//! // add eax, dword ptr [rbx+8], which is 03 43 08.
//! let source = Mem { base: Some(Gpr::Rbx), displacement: 8, ..Mem::absolute(0, Width::W32) };
//! let operands = [Operand::Reg(Reg::new(Gpr::Rax, Width::W32)), Operand::Mem(source)];
//! let add = Inst::new(Mnemonic::Add, Width::W32, 3, &operands).expect("two operands, three bytes");
//!
//! assert_eq!(add.operands(), operands);
//! assert_eq!(add.mnemonic().name(), "add");
//! ```

mod condition;
mod decoder;
mod mnemonic;
mod operand;
mod register;

pub use condition::Condition;
pub use decoder::{DecodeError, Decoder};
pub use mnemonic::Mnemonic;
pub use operand::{Mem, Operand, Scale, Segment};
pub use register::{Gpr, Reg, RegPart, Width, Xmm};

/// @brief How a string instruction repeats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Repeat {
    /// @brief It runs once.
    #[default]
    Once,
    /// @brief Prefix F3, `rep` or `repe`: until the count register is zero and,
    /// for an instruction that compares, while the comparison gives equal.
    Rep,
    /// @brief Prefix F2, `repne`: until the count register is zero and, for an
    /// instruction that compares, while the comparison gives different.
    ///
    /// @note The architecture leaves it undefined on an instruction that does
    /// not compare. It is reported as it is and not turned into [`Repeat::Rep`].
    Repne,
}

/// @brief One decoded instruction.
///
/// It is small enough for a cache of decoded blocks to hold many: a test keeps
/// it within 64 bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Inst {
    /// @brief The operands, followed by zeros.
    operands: [Operand; Self::MAX_OPERANDS],
    /// @brief How many of the operands are in use.
    operand_count: u8,
    /// @brief The operation.
    mnemonic: Mnemonic,
    /// @brief The operand size.
    width: Width,
    /// @brief Size of the encoding in bytes.
    length: u8,
    /// @brief The repeat prefix.
    repeat: Repeat,
    /// @brief Whether it has a `lock` prefix.
    lock: bool,
}

impl Inst {
    /// @brief Largest number of operands.
    pub const MAX_OPERANDS: usize = 3;
    /// @brief Largest size of an encoding, in bytes.
    pub const MAX_LENGTH: u8 = 15;

    /// @brief Describes an instruction without `rep` and `lock` prefixes.
    ///
    /// @param mnemonic The operation.
    ///
    /// @param width The operand size, see [`Inst::width`].
    ///
    /// @param length Size of the encoding in bytes.
    ///
    /// @param operands The operands, the destination first.
    ///
    /// @return `None` if there are more than [`Inst::MAX_OPERANDS`] operands or
    /// the length is not in 1..=[`Inst::MAX_LENGTH`].
    ///
    /// @note It does not check that the operands suit the mnemonic. What each one
    /// takes is in the documentation of [`Mnemonic`].
    #[must_use]
    pub fn new(mnemonic: Mnemonic, width: Width, length: u8, operands: &[Operand]) -> Option<Self> {
        let operand_count = u8::try_from(operands.len()).ok()?;
        if operands.len() > Self::MAX_OPERANDS || !(1..=Self::MAX_LENGTH).contains(&length) {
            return None;
        }
        let mut stored = [Operand::Imm(0); Self::MAX_OPERANDS];
        for (slot, operand) in stored.iter_mut().zip(operands) {
            *slot = *operand;
        }
        Some(Self {
            operands: stored,
            operand_count,
            mnemonic,
            width,
            length,
            repeat: Repeat::Once,
            lock: false,
        })
    }

    /// @brief Sets the repeat prefix.
    ///
    /// @param repeat The prefix.
    ///
    /// @return The instruction with it.
    #[must_use]
    pub const fn with_repeat(mut self, repeat: Repeat) -> Self {
        self.repeat = repeat;
        self
    }

    /// @brief Sets whether there is a `lock` prefix.
    ///
    /// @param lock Whether there is one.
    ///
    /// @return The instruction with it.
    #[must_use]
    pub const fn with_lock(mut self, lock: bool) -> Self {
        self.lock = lock;
        self
    }

    /// @brief The operation.
    ///
    /// @return The mnemonic, with its condition if it has one.
    #[must_use]
    pub const fn mnemonic(&self) -> Mnemonic {
        self.mnemonic
    }

    /// @brief The operand size: how many bits the operation computes.
    ///
    /// The size of each operand is in the operand, and it is a different one
    /// for the source of `movzx` and `movsx`. For `push`, `pop`, `ret`, `leave`,
    /// `call` and `jmp` it is the size of what goes through the stack or into
    /// the instruction pointer. For an instruction with vector registers it is
    /// how much is copied, or [`Width::W128`] if it works on elements.
    ///
    /// @return The size, [`Width::W64`] for an instruction that has none.
    #[must_use]
    pub const fn width(&self) -> Width {
        self.width
    }

    /// @brief Size of the encoding in bytes. The next instruction starts after
    /// them.
    ///
    /// @return A number in 1..=[`Inst::MAX_LENGTH`].
    #[must_use]
    pub const fn length(&self) -> u8 {
        self.length
    }

    /// @brief The operands, the destination first.
    ///
    /// @return As many as the instruction has.
    #[must_use]
    pub fn operands(&self) -> &[Operand] {
        self.operands
            .get(..usize::from(self.operand_count))
            .unwrap_or_default()
    }

    /// @brief How a string instruction repeats.
    ///
    /// @return [`Repeat::Once`] for every other instruction.
    #[must_use]
    pub const fn repeat(&self) -> Repeat {
        self.repeat
    }

    /// @brief Tells whether there is a `lock` prefix.
    ///
    /// @return Whether there is. `xchg` with memory is atomic without it.
    #[must_use]
    pub const fn lock(&self) -> bool {
        self.lock
    }
}

#[cfg(test)]
mod tests;
