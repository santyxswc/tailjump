/*
 * @file mnemonic.rs
 * @brief The closed list of operations that the engine executes.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief The closed list of operations that the engine executes.

use core::fmt;

use super::Condition;

/// @brief Defines [`Mnemonic`] together with the functions that list it, so
/// that an operation cannot be added to one and forgotten in the other.
///
/// The first group has the operations without a condition, and the second one
/// the families with a condition and the letters that go before it.
macro_rules! mnemonics {
    (
        $( #[$enum_doc:meta] )*
        plain { $( $( #[$doc:meta] )+ $plain:ident = $name:literal, )+ }
        conditional { $( $( #[$family_doc:meta] )+ $family:ident = $family_name:literal, $stem:literal, )+ }
    ) => {
        $( #[$enum_doc] )*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Mnemonic {
            $( $( #[$doc] )+ $plain, )+
            $( $( #[$family_doc] )+ $family(Condition), )+
        }

        impl Mnemonic {
            /// @brief Every operation, and every condition of those that have one.
            ///
            /// It is generated with the enum. The entries with the same
            /// [`Mnemonic::name`] are together.
            pub const ALL: &'static [Self] = &[
                $( Self::$plain, )+
                $(
                    Self::$family(Condition::Overflow),
                    Self::$family(Condition::NotOverflow),
                    Self::$family(Condition::Below),
                    Self::$family(Condition::AboveOrEqual),
                    Self::$family(Condition::Equal),
                    Self::$family(Condition::NotEqual),
                    Self::$family(Condition::BelowOrEqual),
                    Self::$family(Condition::Above),
                    Self::$family(Condition::Sign),
                    Self::$family(Condition::NotSign),
                    Self::$family(Condition::Parity),
                    Self::$family(Condition::NotParity),
                    Self::$family(Condition::Less),
                    Self::$family(Condition::GreaterOrEqual),
                    Self::$family(Condition::LessOrEqual),
                    Self::$family(Condition::Greater),
                )+
            ];

            /// @brief Name of the operation.
            ///
            /// @return The Intel name in lower case, without the letter for the
            /// width. A family has one name, for example `jcc`; writing the
            /// value with `{}` gives the exact one, such as `jne`.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $( Self::$plain => $name, )+
                    $( Self::$family(_) => $family_name, )+
                }
            }
        }

        impl fmt::Display for Mnemonic {
            /// @brief Writes the name, with the condition if there is one.
            ///
            /// @param f Destination.
            ///
            /// @return The result of writing.
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                match self {
                    $( Self::$family(condition) => {
                        f.write_str($stem)?;
                        f.write_str(condition.suffix())
                    } )+
                    _ => f.write_str(self.name()),
                }
            }
        }
    };
}

mnemonics! {
    /// @brief An operation that the engine executes.
    ///
    /// The list is closed on purpose: a `match` without a catch-all arm has to
    /// deal with every operation, so the compiler finds what is missing when one
    /// is added. It holds what the decompression stubs of UPX 3.96 to 5.3.1 and
    /// the samples of the project execute, plus a few integer instructions of the
    /// same families.
    ///
    /// Each entry says which operands an instruction has. `r` is a register, `x`
    /// a vector register, `m` a memory operand and `i` an immediate, and the
    /// destination comes first.
    /// Operands that are not listed are implicit.
    plain {
        /// @brief Add with carry. `r/m, r/m/i`.
        Adc = "adc",
        /// @brief Add. `r/m, r/m/i`.
        Add = "add",
        /// @brief Bitwise and. `r/m, r/m/i`.
        And = "and",
        /// @brief Find the lowest bit that is set. `r, r/m`. ZF tells whether the
        /// source is zero, and then the destination is undefined.
        Bsf = "bsf",
        /// @brief Find the highest bit that is set. `r, r/m`. ZF tells whether the
        /// source is zero, and then the destination is undefined.
        Bsr = "bsr",
        /// @brief Reverse the bytes. `r`. The result for 16 bits is undefined.
        Bswap = "bswap",
        /// @brief Copy a bit to CF. `r/m, r/i`. The number of the bit is taken
        /// modulo the width, except for `m, r`: it is then signed, and selects a
        /// bit of any element before or after the operand.
        Bt = "bt",
        /// @brief Copy a bit to CF and clear it. The operands are those of `bt`.
        Btr = "btr",
        /// @brief Copy a bit to CF and set it. The operands are those of `bt`.
        Bts = "bts",
        /// @brief Near call. A target or `r/m`. Pushes the next address.
        Call = "call",
        /// @brief Sign-extend the lower half of the accumulator into the whole.
        /// No operands: `cbw`, `cwde` and `cdqe` are the widths 16, 32 and 64.
        Cdqe = "cdqe",
        /// @brief Clear the direction flag. No operands.
        Cld = "cld",
        /// @brief Compare. `r/m, r/m/i`, and only the flags change.
        Cmp = "cmp",
        /// @brief Compare two string elements. `m, m`, which are `[rsi]` and
        /// `[rdi]`. The second is subtracted from the first, and only the flags
        /// change. Both registers move by the width.
        Cmps = "cmps",
        /// @brief Compare the accumulator with the destination, and exchange. `r/m, r`.
        /// If they are equal the source goes to the destination, and if not the
        /// destination goes to the accumulator. The flags are those of `cmp`.
        Cmpxchg = "cmpxchg",
        /// @brief Identify the processor. No operands. EAX and ECX choose what goes to
        /// EAX, EBX, ECX and EDX, see [`crate::cpu::cpuid`].
        Cpuid = "cpuid",
        /// @brief Copy the sign of the accumulator to all of RDX. No operands: `cwd`,
        /// `cdq` and `cqo` are the widths 16, 32 and 64.
        Cqo = "cqo",
        /// @brief Convert an integer with sign of 32 or 64 bits to a floating-point
        /// number, the instructions `cvtsi2ss` and `cvtsi2sd`. `x, r/m`. The width is
        /// that of the number. The rest of the vector register is kept.
        Cvtsi2ss = "cvtsi2ss",
        /// @brief Subtract one, without changing CF. `r/m`.
        Dec = "dec",
        /// @brief Unsigned division. `r/m` divides RDX:RAX, or AX for 8 bits. The
        /// quotient goes to RAX and the remainder to RDX, or to AL and AH.
        Div = "div",
        /// @brief Divide floating-point numbers of 32 or 64 bits, the instructions
        /// `divss` and `divsd`. `x, x/m`. The rest of the vector register is kept.
        /// MXCSR says how to round, and gets the exceptions.
        Divss = "divss",
        /// @brief Mark a valid target of an indirect branch. No operands, and
        /// no effect without CET, which the engine does not emulate.
        Endbr64 = "endbr64",
        /// @brief Stop the processor. No operands. A program is not allowed to: it
        /// is a general protection fault.
        Hlt = "hlt",
        /// @brief Signed division, with the operands of `div`. The quotient is rounded
        /// towards zero, and the remainder has the sign of the dividend.
        Idiv = "idiv",
        /// @brief Signed multiplication, in three forms. `r/m` multiplies the
        /// accumulator and writes RDX:RAX, or AX for 8 bits. `r, r/m` multiplies
        /// the destination. `r, r/m, i` multiplies the last two.
        Imul = "imul",
        /// @brief Add one, without changing CF. `r/m`.
        Inc = "inc",
        /// @brief Stop for a debugger. No operands. It is a breakpoint exception,
        /// and RIP is already at the next instruction.
        Int3 = "int3",
        /// @brief Near jump. A target or `r/m`.
        Jmp = "jmp",
        /// @brief Compute an address. `r, m`. Memory is not accessed.
        Lea = "lea",
        /// @brief Copy RBP to RSP and pop RBP. No operands.
        Leave = "leave",
        /// @brief Wait until every load before it has ended. No operands. Here
        /// nothing is ever pending, so it does nothing.
        Lfence = "lfence",
        /// @brief Load a string element. `r, m`, the accumulator and `[rsi]`. RSI
        /// moves by the width, in the direction that DF gives.
        Lods = "lods",
        /// @brief Subtract one from RCX, without changing the flags, and jump if
        /// it is not zero. A target. The form that counts in ECX is not here.
        Loop = "loop",
        /// @brief As `lfence`, for loads and stores.
        Mfence = "mfence",
        /// @brief Copy. `r/m, r/m/i`.
        Mov = "mov",
        /// @brief Copy the lower 32 or 64 bits, the instructions `movd` and `movq`.
        /// `x, r/m`, `r/m, x` or `x, x/m`. The rest of a vector register is cleared.
        Movd = "movd",
        /// @brief Copy 128 bits. `x, x/m` or `m, x`. An address that is not a multiple
        /// of 16 is a general protection fault. Includes `movaps` and `movapd`,
        /// which do the same.
        Movdqa = "movdqa",
        /// @brief Copy 128 bits from or to any address. `x, x/m` or `m, x`. Includes
        /// `movups` and `movupd`, which do the same.
        Movdqu = "movdqu",
        /// @brief Copy 64 bits to or from the upper half, and keep the lower one.
        /// `x, m` or `m, x`. Includes `movhpd`, which does the same.
        Movhps = "movhps",
        /// @brief Copy 64 bits to or from the lower half, and keep the upper one.
        /// `x, m` or `m, x`. Includes `movlpd`, which does the same.
        Movlps = "movlps",
        /// @brief Copy a string element. `m, m`, which are `[rdi]` and `[rsi]`.
        /// Both registers move by the width.
        Movs = "movs",
        /// @brief Copy a floating-point number of 32 or 64 bits, the instructions
        /// `movss` and `movsd` with a vector register. `x, x/m` or `m, x`. The rest of
        /// a vector register is cleared if the number comes from memory, and kept
        /// if not.
        Movss = "movss",
        /// @brief Copy with sign extension. `r, r/m`. Includes `movsxd`. Some
        /// encodings have a source as wide as the destination.
        Movsx = "movsx",
        /// @brief Copy with zero extension. `r, r/m`, and the source can be as
        /// wide as the destination.
        Movzx = "movzx",
        /// @brief Unsigned multiplication. `r/m` multiplies the accumulator and
        /// writes RDX:RAX, or AX for 8 bits.
        Mul = "mul",
        /// @brief Negate. `r/m`.
        Neg = "neg",
        /// @brief Do nothing. No operands: what the long forms encode is dropped,
        /// because they do not access it.
        Nop = "nop",
        /// @brief Bitwise not. `r/m`.
        Not = "not",
        /// @brief Bitwise or. `r/m, r/m/i`.
        Or = "or",
        /// @brief Add each of the 4 elements of 32 bits. `x, x/m`.
        Paddd = "paddd",
        /// @brief Bitwise and. `x, x/m`. Includes `andps` and `andpd`, which do the
        /// same.
        Pand = "pand",
        /// @brief Compare each of the 16 bytes: all ones if they are equal, and zero if
        /// not. `x, x/m`.
        Pcmpeqb = "pcmpeqb",
        /// @brief Compare each of the 4 elements of 32 bits, as `pcmpeqb` does. `x, x/m`.
        Pcmpeqd = "pcmpeqd",
        /// @brief Join the highest bit of each byte. `r, x`. The rest of the register is
        /// cleared.
        Pmovmskb = "pmovmskb",
        /// @brief Pop. `r/m`.
        Pop = "pop",
        /// @brief Bitwise or. `x, x/m`. Includes `orps` and `orpd`, which do the same.
        Por = "por",
        /// @brief Choose 4 elements of 32 bits. `x, x/m, i`. Each pair of bits of the
        /// last operand is the number of an element, the lowest pair for the lowest
        /// element.
        Pshufd = "pshufd",
        /// @brief Shift each of the 4 elements of 32 bits to the left. `x, i` or
        /// `x, x/m`, where the number is the lower half. With 32 or more nothing is
        /// left.
        Pslld = "pslld",
        /// @brief Shift left by a number of bytes. `x, i`. With 16 or more nothing is
        /// left.
        Pslldq = "pslldq",
        /// @brief As `pslld`, to the right and with zeros. `x, i` or `x, x/m`.
        Psrld = "psrld",
        /// @brief Shift right by a number of bytes. `x, i`. With 16 or more nothing is
        /// left.
        Psrldq = "psrldq",
        /// @brief Subtract each of the 16 bytes. `x, x/m`.
        Psubb = "psubb",
        /// @brief Interleave the bytes of the two upper halves. `x, x/m`. The lowest one
        /// is from the first operand.
        Punpckhbw = "punpckhbw",
        /// @brief As `punpckhbw`, with elements of 32 bits. `x, x/m`.
        Punpckhdq = "punpckhdq",
        /// @brief As `punpckhbw`, with elements of 16 bits. `x, x/m`.
        Punpckhwd = "punpckhwd",
        /// @brief Interleave the bytes of the two lower halves. `x, x/m`. The lowest one
        /// is from the first operand.
        Punpcklbw = "punpcklbw",
        /// @brief As `punpcklbw`, with elements of 32 bits. `x, x/m`.
        Punpckldq = "punpckldq",
        /// @brief As `punpcklbw`, with elements of 64 bits: it joins the two lower
        /// halves. `x, x/m`.
        Punpcklqdq = "punpcklqdq",
        /// @brief As `punpcklbw`, with elements of 16 bits. `x, x/m`.
        Punpcklwd = "punpcklwd",
        /// @brief Push. `r/m/i`.
        Push = "push",
        /// @brief Bitwise exclusive or. `x, x/m`. Includes `xorps` and `xorpd`, which do
        /// the same.
        Pxor = "pxor",
        /// @brief Read the time-stamp counter. No operands. The upper half goes to EDX
        /// and the lower one to EAX.
        Rdtsc = "rdtsc",
        /// @brief Near return. No operands, or `i`: the bytes that are removed
        /// from the stack after the return address.
        Ret = "ret",
        /// @brief Rotate left. `r/m, i` or `r/m, cl`.
        Rol = "rol",
        /// @brief Rotate right. `r/m, i` or `r/m, cl`.
        Ror = "ror",
        /// @brief Shift right, copying the sign. `r/m, i` or `r/m, cl`.
        Sar = "sar",
        /// @brief Subtract with borrow. `r/m, r/m/i`.
        Sbb = "sbb",
        /// @brief Compare the accumulator with a string element. `r, m`, the
        /// accumulator and `[rdi]`. RDI moves by the width.
        Scas = "scas",
        /// @brief As `lfence`, for stores.
        Sfence = "sfence",
        /// @brief Shift left. `r/m, i` or `r/m, cl`. Includes the alias `sal`.
        Shl = "shl",
        /// @brief Shift left, filling with the high bits of a register. `r/m, r, i`
        /// or `r/m, r, cl`.
        Shld = "shld",
        /// @brief Shift right, filling with zeros. `r/m, i` or `r/m, cl`.
        Shr = "shr",
        /// @brief Shift right, filling with the low bits of a register. `r/m, r, i`
        /// or `r/m, r, cl`.
        Shrd = "shrd",
        /// @brief Choose two elements of 32 bits of the first operand for the lower half,
        /// and two of the second for the upper one. `x, x/m, i`. The last operand
        /// chooses as in `pshufd`.
        Shufps = "shufps",
        /// @brief Set the direction flag. No operands.
        Std = "std",
        /// @brief Store the accumulator in a string element. `m, r`, which are
        /// `[rdi]` and the accumulator. RDI moves by the width.
        Stos = "stos",
        /// @brief Subtract. `r/m, r/m/i`.
        Sub = "sub",
        /// @brief Call the kernel. No operands. Writes RCX and R11.
        Syscall = "syscall",
        /// @brief Bitwise and of which only the flags are kept. `r/m, r/i`.
        Test = "test",
        /// @brief Compare floating-point numbers of 32 or 64 bits, the instructions
        /// `ucomiss` and `ucomisd`. `x, x/m`. The flags are those of `cmp` with
        /// integers without sign, and ZF, PF and CF together if one is not a number.
        Ucomiss = "ucomiss",
        /// @brief Raise an invalid opcode exception. No operands. The
        /// architecture reserves this encoding for that.
        Ud2 = "ud2",
        /// @brief Exchange and add. `r/m, r`. The sum goes to the destination, and what
        /// was there to the source.
        Xadd = "xadd",
        /// @brief Exchange. `r/m, r`. Atomic when there is a memory operand.
        Xchg = "xchg",
        /// @brief Bitwise exclusive or. `r/m, r/m/i`.
        Xor = "xor",
    }
    conditional {
        /// @brief Copy if the condition holds. `r, r/m`. The source is read, and
        /// a 32-bit destination is zero-extended, also when it does not.
        Cmovcc = "cmovcc", "cmov",
        /// @brief Jump if the condition holds. A target.
        Jcc = "jcc", "j",
        /// @brief Write 1 if the condition holds and 0 if not. `r/m` of 8 bits.
        Setcc = "setcc", "set",
    }
}
