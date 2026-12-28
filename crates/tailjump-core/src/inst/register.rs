/*
 * @file register.rs
 * @brief General-purpose registers and operand widths.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief The registers that an instruction names, and the widths of the operands.

/// @brief Size of a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Width {
    /// @brief 8 bits.
    W8,
    /// @brief 16 bits.
    W16,
    /// @brief 32 bits.
    W32,
    /// @brief 64 bits.
    W64,
    /// @brief 128 bits: a whole XMM register. No general-purpose register is that
    /// wide.
    W128,
}

impl Width {
    /// @brief The widths of a general-purpose register, the smallest first.
    pub const ALL: [Self; 4] = [Self::W8, Self::W16, Self::W32, Self::W64];

    /// @brief The size in bytes.
    ///
    /// @return 1, 2, 4, 8 or 16.
    #[must_use]
    pub const fn bytes(self) -> u8 {
        match self {
            Self::W8 => 1,
            Self::W16 => 2,
            Self::W32 => 4,
            Self::W64 => 8,
            Self::W128 => 16,
        }
    }

    /// @brief The size in bits.
    ///
    /// @return 8, 16, 32, 64 or 128.
    #[must_use]
    pub const fn bits(self) -> u32 {
        match self {
            Self::W8 => 8,
            Self::W16 => 16,
            Self::W32 => 32,
            Self::W64 => 64,
            Self::W128 => 128,
        }
    }

    /// @brief The bits that a value of this size uses in a register of 64.
    ///
    /// @return The largest value of the size. For [`Width::W128`] it is all the 64
    /// bits.
    #[must_use]
    pub const fn mask(self) -> u64 {
        match self {
            Self::W8 => 0xff,
            Self::W16 => 0xffff,
            Self::W32 => 0xffff_ffff,
            Self::W64 | Self::W128 => u64::MAX,
        }
    }
}

/// @brief One of the 16 general-purpose registers, in the order of the encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Gpr {
    /// @brief RAX, the accumulator.
    Rax,
    /// @brief RCX, the counter.
    Rcx,
    /// @brief RDX.
    Rdx,
    /// @brief RBX.
    Rbx,
    /// @brief RSP, the stack pointer.
    Rsp,
    /// @brief RBP.
    Rbp,
    /// @brief RSI, the source of the string instructions.
    Rsi,
    /// @brief RDI, the destination of the string instructions.
    Rdi,
    /// @brief R8.
    R8,
    /// @brief R9.
    R9,
    /// @brief R10.
    R10,
    /// @brief R11.
    R11,
    /// @brief R12.
    R12,
    /// @brief R13.
    R13,
    /// @brief R14.
    R14,
    /// @brief R15.
    R15,
}

impl Gpr {
    /// @brief Every register, in the order of the encoding.
    pub const ALL: [Self; 16] = [
        Self::Rax,
        Self::Rcx,
        Self::Rdx,
        Self::Rbx,
        Self::Rsp,
        Self::Rbp,
        Self::Rsi,
        Self::Rdi,
        Self::R8,
        Self::R9,
        Self::R10,
        Self::R11,
        Self::R12,
        Self::R13,
        Self::R14,
        Self::R15,
    ];

    /// @brief The number that the encoding gives to the register.
    ///
    /// @return A number in 0..=15, the position in [`Gpr::ALL`].
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            Self::Rax => 0,
            Self::Rcx => 1,
            Self::Rdx => 2,
            Self::Rbx => 3,
            Self::Rsp => 4,
            Self::Rbp => 5,
            Self::Rsi => 6,
            Self::Rdi => 7,
            Self::R8 => 8,
            Self::R9 => 9,
            Self::R10 => 10,
            Self::R11 => 11,
            Self::R12 => 12,
            Self::R13 => 13,
            Self::R14 => 14,
            Self::R15 => 15,
        }
    }
}

/// @brief The part of a register that an instruction names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RegPart {
    /// @brief The low bits, as many as the width says.
    Low(Width),
    /// @brief Bits 8 to 15: AH, CH, DH and BH.
    HighByte,
}

/// @brief A register operand: a register and the part of it that is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Reg {
    /// @brief The register.
    gpr: Gpr,
    /// @brief The part of it.
    part: RegPart,
}

impl Reg {
    /// @brief The low part of a register.
    ///
    /// @param gpr The register.
    ///
    /// @param width Size of the part.
    ///
    /// @return For example `r8d` for [`Gpr::R8`] and [`Width::W32`].
    #[must_use]
    pub const fn new(gpr: Gpr, width: Width) -> Self {
        Self {
            gpr,
            part: RegPart::Low(width),
        }
    }

    /// @brief Bits 8 to 15 of a register.
    ///
    /// @param gpr The register.
    ///
    /// @return `None` unless it is RAX, RCX, RDX or RBX, the ones where these
    /// bits have a name.
    #[must_use]
    pub const fn high_byte(gpr: Gpr) -> Option<Self> {
        match gpr {
            Gpr::Rax | Gpr::Rcx | Gpr::Rdx | Gpr::Rbx => Some(Self {
                gpr,
                part: RegPart::HighByte,
            }),
            _ => None,
        }
    }

    /// @brief The whole register that contains the operand.
    ///
    /// @return The register.
    #[must_use]
    pub const fn gpr(self) -> Gpr {
        self.gpr
    }

    /// @brief The part of the register that is used.
    ///
    /// @return The part.
    #[must_use]
    pub const fn part(self) -> RegPart {
        self.part
    }

    /// @brief Size of the operand.
    ///
    /// @return The size.
    #[must_use]
    pub const fn width(self) -> Width {
        match self.part {
            RegPart::Low(width) => width,
            RegPart::HighByte => Width::W8,
        }
    }
}

/// @brief One of the 16 vector registers of SSE, XMM0 to XMM15.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Xmm(u8);

impl Xmm {
    /// @brief Names a register.
    ///
    /// @param number Its number in the encoding.
    ///
    /// @return `None` if the number is not in 0..=15. The registers that AVX-512
    /// adds are not here.
    #[must_use]
    pub const fn new(number: u8) -> Option<Self> {
        if number < 16 {
            Some(Self(number))
        } else {
            None
        }
    }

    /// @brief The number that the encoding gives to the register.
    ///
    /// @return A number in 0..=15.
    #[must_use]
    pub const fn number(self) -> u8 {
        self.0
    }
}
