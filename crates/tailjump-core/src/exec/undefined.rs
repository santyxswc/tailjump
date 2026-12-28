/*
 * @file undefined.rs
 * @brief What the architecture leaves undefined after each instruction.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief What the architecture leaves undefined after each instruction.

use super::{alu, operand};
use crate::cpu::{Cpu, Flags};
use crate::inst::{Inst, Mnemonic, Width};
use crate::mem::AddressSpace;

/// @brief The part of a result that the architecture does not define.
///
/// Whoever compares the emulator with a processor leaves it out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Undefined {
    /// @brief The flags that can have any value.
    pub flags: Flags,
    /// @brief Whether the destination can have any value. It is always the first
    /// operand. If it is a register of 32 bits, that goes for all the 64.
    pub destination: bool,
}

impl Undefined {
    /// @brief Everything is defined.
    pub const NOTHING: Self = Self {
        flags: Flags::NONE,
        destination: false,
    };

    /// @brief Some flags are undefined, and nothing else.
    ///
    /// @param flags The flags.
    ///
    /// @return The description.
    const fn flags(flags: Flags) -> Self {
        Self {
            flags,
            destination: false,
        }
    }
}

/// @brief Says what an instruction leaves undefined when it is executed in a
/// given state.
///
/// The list is that of the Intel manual, volume 2. A program can see what is
/// produced in its place, so [`super::execute`] gives the values that an AMD
/// Zen 3 processor (Ryzen 7 5700G) was measured to give, except where the table
/// says otherwise. An Intel processor was not measured, and a different value
/// there is not an error.
///
/// | Instruction | Undefined | Produced |
/// | --- | --- | --- |
/// | `and`, `or`, `xor`, `test` | AF | 0 |
/// | `shl`, `shr`, `sar`, `shld`, `shrd` by 1 or more | AF | 1 |
/// | `shl` by more than 1 | OF | CF xor the sign of the result, as for 1 |
/// | `shr`, `sar` by more than 1 | OF | 0 |
/// | `shl`, `shr` by the width or more | CF | The last bit shifted out, or 0 when only zeros are left |
/// | `shld` by more than 1 | OF | CF xor the sign of the result, as for 1. For 16 bits by exactly 16 the processor did something else, which was not identified |
/// | `shrd` by more than 1 | OF | The two highest bits of the result are different, as for 1 |
/// | `shld`, `shrd` of 16 bits by more than 16 | The destination, and every status flag | The second operand shifted by the count minus 16, filled with itself. CF is 0, and so is OF for `shld`. The others are as above |
/// | `mul`, `imul` | SF, ZF, AF, PF | Unchanged |
/// | `div`, `idiv` | Every status flag | CF and OF unchanged, AF 1, the others 0 |
/// | `rol` by more than 1 | OF | CF xor the sign of the result, as for 1 |
/// | `ror` by more than 1 | OF | The two highest bits of the result are different, as for 1 |
/// | `bt`, `btr`, `bts` | OF, SF, AF, PF | Unchanged |
/// | `bsf`, `bsr` | CF, OF, SF, AF, PF | Unchanged |
/// | `bsf`, `bsr` of zero | The destination | Unchanged, all the 64 bits |
/// | `bswap` of 16 bits | The destination | 0 |
///
/// The prefix F2 on `movs`, `stos` and `lods` is undefined too, and does the
/// same as F3. It is not reported here, because it is about the whole
/// instruction and not about a result.
///
/// @param inst The instruction.
///
/// @param cpu The processor before executing it.
///
/// @param space The memory before executing it.
///
/// @return What is undefined. It means nothing if the instruction faults.
#[must_use]
// Half of it is the list of the operations that leave nothing undefined.
#[allow(clippy::too_many_lines)]
pub fn undefined(inst: &Inst, cpu: &Cpu, space: &AddressSpace) -> Undefined {
    let width = inst.width();
    // The last operand is the count of a shift and the source of `bsf` and `bsr`.
    let last = || {
        let value = inst.operands().last();
        value.and_then(|value| operand::read(cpu, space, value).ok())
    };
    let count = || alu::shift_count(last().unwrap_or_default(), width);
    let not_one = |count| Flags::AF | Flags::OF.when(count != 1);
    match inst.mnemonic() {
        Mnemonic::And | Mnemonic::Or | Mnemonic::Test | Mnemonic::Xor => {
            Undefined::flags(Flags::AF)
        }
        Mnemonic::Bsf | Mnemonic::Bsr => Undefined {
            flags: Flags::STATUS.without(Flags::ZF),
            destination: last() == Some(0),
        },
        Mnemonic::Bswap => Undefined {
            flags: Flags::NONE,
            destination: width == Width::W16,
        },
        Mnemonic::Bt | Mnemonic::Btr | Mnemonic::Bts => {
            Undefined::flags(Flags::STATUS.without(Flags::CF | Flags::ZF))
        }
        Mnemonic::Div | Mnemonic::Idiv => Undefined::flags(Flags::STATUS),
        Mnemonic::Imul | Mnemonic::Mul => {
            Undefined::flags(Flags::STATUS.without(Flags::CF | Flags::OF))
        }
        // A count that is a multiple of the width still changes the flags.
        Mnemonic::Rol | Mnemonic::Ror => Undefined::flags(Flags::OF.when(count() > 1)),
        Mnemonic::Sar => match count() {
            0 => Undefined::NOTHING,
            count => Undefined::flags(not_one(count)),
        },
        Mnemonic::Shl | Mnemonic::Shr => match count() {
            0 => Undefined::NOTHING,
            count => Undefined::flags(not_one(count) | Flags::CF.when(count >= width.bits())),
        },
        Mnemonic::Shld | Mnemonic::Shrd => match count() {
            0 => Undefined::NOTHING,
            count if count > width.bits() => Undefined {
                flags: Flags::STATUS,
                destination: true,
            },
            count => Undefined::flags(not_one(count)),
        },
        Mnemonic::Adc
        | Mnemonic::Add
        | Mnemonic::Call
        | Mnemonic::Cdqe
        | Mnemonic::Cld
        | Mnemonic::Cmp
        | Mnemonic::Cmps
        | Mnemonic::Cmpxchg
        | Mnemonic::Cpuid
        | Mnemonic::Cqo
        | Mnemonic::Cvtsi2ss
        | Mnemonic::Dec
        | Mnemonic::Divss
        | Mnemonic::Endbr64
        | Mnemonic::Hlt
        | Mnemonic::Inc
        | Mnemonic::Int3
        | Mnemonic::Jmp
        | Mnemonic::Lea
        | Mnemonic::Leave
        | Mnemonic::Lfence
        | Mnemonic::Lods
        | Mnemonic::Loop
        | Mnemonic::Mfence
        | Mnemonic::Mov
        | Mnemonic::Movd
        | Mnemonic::Movdqa
        | Mnemonic::Movdqu
        | Mnemonic::Movhps
        | Mnemonic::Movlps
        | Mnemonic::Movs
        | Mnemonic::Movss
        | Mnemonic::Movsx
        | Mnemonic::Movzx
        | Mnemonic::Neg
        | Mnemonic::Nop
        | Mnemonic::Not
        | Mnemonic::Paddd
        | Mnemonic::Pand
        | Mnemonic::Pcmpeqb
        | Mnemonic::Pcmpeqd
        | Mnemonic::Pmovmskb
        | Mnemonic::Pop
        | Mnemonic::Por
        | Mnemonic::Pshufd
        | Mnemonic::Pslld
        | Mnemonic::Pslldq
        | Mnemonic::Psrld
        | Mnemonic::Psrldq
        | Mnemonic::Psubb
        | Mnemonic::Punpckhbw
        | Mnemonic::Punpckhdq
        | Mnemonic::Punpckhwd
        | Mnemonic::Punpcklbw
        | Mnemonic::Punpckldq
        | Mnemonic::Punpcklqdq
        | Mnemonic::Punpcklwd
        | Mnemonic::Push
        | Mnemonic::Pxor
        | Mnemonic::Rdtsc
        | Mnemonic::Ret
        | Mnemonic::Sbb
        | Mnemonic::Scas
        | Mnemonic::Sfence
        | Mnemonic::Shufps
        | Mnemonic::Std
        | Mnemonic::Stos
        | Mnemonic::Sub
        | Mnemonic::Syscall
        | Mnemonic::Ucomiss
        | Mnemonic::Ud2
        | Mnemonic::Xadd
        | Mnemonic::Xchg
        | Mnemonic::Cmovcc(_)
        | Mnemonic::Jcc(_)
        | Mnemonic::Setcc(_) => Undefined::NOTHING,
    }
}
