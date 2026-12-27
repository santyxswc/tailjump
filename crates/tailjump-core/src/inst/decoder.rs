/*
 * @file decoder.rs
 * @brief What the engine asks of a decoder.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief What the engine asks of a decoder.

use alloc::string::String;
use core::error::Error;
use core::fmt;

use super::Inst;

/// @brief Turns bytes into instructions of 64-bit mode.
///
/// The trait is defined here, next to the code that uses it, and implemented in
/// an adapter crate for each decoding library.
pub trait Decoder {
    /// @brief Decodes the instruction at the start of some bytes.
    ///
    /// The answer depends on the arguments only. An implementation must not
    /// approximate: an instruction that [`Inst`] cannot express exactly is
    /// [`DecodeError::Unsupported`].
    ///
    /// @param bytes The code. Bytes after the instruction are not looked at, so
    /// passing [`Inst::MAX_LENGTH`] of them is always enough.
    ///
    /// @param ip Address of the first byte.
    ///
    /// @return The instruction.
    ///
    /// @retval `Err(DecodeError::NeedMoreBytes)` The bytes end too early.
    ///
    /// @retval `Err(DecodeError::Invalid)` No instruction starts with them.
    ///
    /// @retval `Err(DecodeError::Absent)` The announced processor does not have the
    /// instruction.
    ///
    /// @retval `Err(DecodeError::Unsupported)` The engine has no representation
    /// for the instruction.
    fn decode(&self, bytes: &[u8], ip: u64) -> Result<Inst, DecodeError>;
}

/// @brief A borrowed decoder is a decoder, so that whoever needs one can own it
/// or share it.
impl<D: Decoder + ?Sized> Decoder for &D {
    /// @brief Asks the decoder behind the reference.
    ///
    /// @param bytes The code.
    ///
    /// @param ip Address of the first byte.
    ///
    /// @return The instruction.
    ///
    /// @retval `Err(DecodeError)` What the decoder answers.
    fn decode(&self, bytes: &[u8], ip: u64) -> Result<Inst, DecodeError> {
        (**self).decode(bytes, ip)
    }
}

/// @brief Why there is no [`Inst`] for some bytes.
///
/// The address and the bytes are not repeated here, because the caller has just
/// passed them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    /// @brief The bytes are the beginning of an instruction, and the rest is
    /// missing. Never returned for [`Inst::MAX_LENGTH`] bytes or more.
    ///
    /// In a running program the next byte would be fetched from the following
    /// page. A decoder may also answer this for a few bytes that no continuation
    /// makes valid, such as a VEX prefix that selects a table that does not
    /// exist, and say that they are invalid once it has the rest. It must not do
    /// so for an opcode that 64-bit mode does not have.
    NeedMoreBytes,
    /// @brief The bytes are not an instruction. More bytes would not change it.
    ///
    /// @note It also covers an encoding of more than [`Inst::MAX_LENGTH`] bytes.
    /// A processor answers that one with #GP and the rest with #UD.
    Invalid,
    /// @brief An instruction of an extension that the processor of
    /// [`crate::cpu::cpuid`] does not announce, such as `vpxor`.
    ///
    /// That processor raises #UD for it, so this is something that the sample did
    /// and not a limit of the engine. A program that asks `cpuid` first does not
    /// get here.
    ///
    /// Some extensions use encodings that do nothing on a processor without them,
    /// such as `rdsspq`. Those are never in this case.
    Absent {
        /// @brief Size of the encoding in bytes, in 1..=[`Inst::MAX_LENGTH`].
        length: u8,
        /// @brief Name of the instruction in Intel syntax, without prefixes and
        /// operands.
        mnemonic: String,
    },
    /// @brief An instruction that the announced processor has and the engine does
    /// not execute.
    ///
    /// It says something about the engine and not about the sample, so it must
    /// not be turned into a fault of the emulated processor.
    Unsupported {
        /// @brief Size of the encoding in bytes, in 1..=[`Inst::MAX_LENGTH`].
        length: u8,
        /// @brief Name of the instruction in Intel syntax, without prefixes and
        /// operands. It can be one that [`super::Mnemonic`] has, when the
        /// operands are what is not supported, as in `mov cr0, rax`.
        mnemonic: String,
    },
}

impl fmt::Display for DecodeError {
    /// @brief Writes a sentence that explains the error.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NeedMoreBytes => f.write_str("the bytes end in the middle of an instruction"),
            Self::Invalid => f.write_str("the bytes are not a valid instruction"),
            Self::Absent { length, mnemonic } => write!(
                f,
                "the emulated processor does not have `{mnemonic}` ({length} bytes)"
            ),
            Self::Unsupported { length, mnemonic } => write!(
                f,
                "this form of `{mnemonic}` ({length} bytes) is not supported"
            ),
        }
    }
}

impl Error for DecodeError {}
