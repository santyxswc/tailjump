/*
 * @file lib.rs
 * @brief Crate root: lints, the decoder and the disassembly.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Decodes x86-64 with iced-x86 and translates the result into the
//! representation of `tailjump-core`.
//!
//! No type of iced-x86 appears in the interface. [`IcedDecoder`] offers two
//! things:
//!
//! * [`Decoder::decode`] gives the instruction that the engine executes.
//! * [`IcedDecoder::disassemble`] gives that and the text in Intel syntax. The
//!   text exists for every instruction that iced-x86 knows, whether or not the
//!   engine executes it.
//!
//! An instruction that cannot be translated exactly is reported as unsupported,
//! or as absent if the processor of `tailjump_core::cpu::cpuid` does not have
//! it. It is never replaced by a similar one. `tzcnt` and `lzcnt` are not an
//! exception: a processor without them ignores their prefix, and executes `bsf`
//! and `bsr`. The text says the name that a disassembler gives.
//!
//! Bytes are read as an Intel processor in 64-bit mode reads them, with the
//! extensions that iced-x86 enables by default. The vendors differ in one case
//! that matters here: the prefix 66 on a near branch, call or return. An Intel
//! processor ignores it, and an AMD one works with 16 bits.
//!
//! ```
//! use tailjump_core::inst::{DecodeError, Decoder, Mnemonic};
//! use tailjump_decode_iced::IcedDecoder;
//!
//! // lea rsi, [rip+0x10]
//! let bytes = [0x48, 0x8d, 0x35, 0x10, 0, 0, 0];
//! let line = IcedDecoder.disassemble(&bytes, 0x40_1000)?;
//! assert_eq!(line.text, "lea rsi,[rip+0x10]");
//! assert_eq!(line.inst.map(|inst| inst.mnemonic()), Some(Mnemonic::Lea));
//!
//! // emms has a text, and the engine does not execute it.
//! let line = IcedDecoder.disassemble(&[0x0f, 0x77], 0)?;
//! assert_eq!((line.text.as_str(), line.inst), ("emms", None));
//! // The emulated processor does not have popcnt.
//! let popcnt = IcedDecoder.decode(&[0xf3, 0x0f, 0xb8, 0xc0], 0);
//! assert!(matches!(popcnt, Err(DecodeError::Absent { .. })));
//! assert_eq!(IcedDecoder.decode(&[0x0f], 0), Err(DecodeError::NeedMoreBytes));
//! # Ok::<(), DecodeError>(())
//! ```

#![no_std]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::unreachable,
    clippy::todo,
    clippy::unimplemented,
    clippy::as_conversions
)]

extern crate alloc;

mod announced;
mod text;
mod translate;

use alloc::string::String;

use iced_x86::{DecoderError, DecoderOptions, Instruction};
use tailjump_core::inst::{DecodeError, Decoder, Inst};

/// @brief The decoder. It has no state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IcedDecoder;

/// @brief One line of a disassembly.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Disassembly<'a> {
    /// @brief The encoding. The next instruction starts after these bytes.
    pub bytes: &'a [u8],
    /// @brief The instruction in Intel syntax, in lower case and with numbers in
    /// hexadecimal.
    pub text: String,
    /// @brief What the engine executes, or `None` if it does not support the
    /// instruction or the emulated processor does not have it.
    pub inst: Option<Inst>,
}

impl IcedDecoder {
    /// @brief Decodes the instruction at the start of some bytes and writes it
    /// as text.
    ///
    /// @param bytes The code. It can go on after the instruction.
    ///
    /// @param ip Address of the first byte.
    ///
    /// @return The text, the bytes and the translation. An instruction that the
    /// engine does not support is not an error here.
    ///
    /// @retval `Err(DecodeError::NeedMoreBytes)` The bytes end too early.
    ///
    /// @retval `Err(DecodeError::Invalid)` No instruction starts with them.
    pub fn disassemble<'a>(
        &self,
        bytes: &'a [u8],
        ip: u64,
    ) -> Result<Disassembly<'a>, DecodeError> {
        let instruction = read(bytes, ip)?;
        Ok(Disassembly {
            bytes: bytes.get(..instruction.len()).unwrap_or(bytes),
            text: text::whole(&instruction),
            inst: translate::inst(&instruction),
        })
    }
}

impl Decoder for IcedDecoder {
    /// @brief Decodes one instruction into the representation of the engine.
    ///
    /// @param bytes The code.
    ///
    /// @param ip Address of the first byte.
    ///
    /// @return The instruction.
    ///
    /// @retval `Err(_)` As the trait describes.
    fn decode(&self, bytes: &[u8], ip: u64) -> Result<Inst, DecodeError> {
        let instruction = read(bytes, ip)?;
        translate::inst(&instruction).ok_or_else(|| {
            let length = translate::length(&instruction);
            let mnemonic = text::mnemonic(&instruction);
            if announced::is_absent(&instruction) {
                DecodeError::Absent { length, mnemonic }
            } else {
                DecodeError::Unsupported { length, mnemonic }
            }
        })
    }
}

/// @brief Decodes with iced-x86.
///
/// @param bytes The code.
///
/// @param ip Address of the first byte.
///
/// @return A valid instruction.
///
/// @retval `Err(DecodeError::NeedMoreBytes)` The bytes end too early.
///
/// @retval `Err(DecodeError::Invalid)` No instruction starts with them.
fn read(bytes: &[u8], ip: u64) -> Result<Instruction, DecodeError> {
    match run(bytes, ip) {
        (instruction, DecoderError::None) => Ok(instruction),
        (_, DecoderError::NoMoreBytes) if !is_hopeless(bytes) => Err(DecodeError::NeedMoreBytes),
        // The enum of iced-x86 is not exhaustive.
        _ => Err(DecodeError::Invalid),
    }
}

/// @brief Calls iced-x86.
///
/// @param bytes The code.
///
/// @param ip Address of the first byte.
///
/// @return What it returns for the first instruction, and its error.
fn run(bytes: &[u8], ip: u64) -> (Instruction, DecoderError) {
    // The constructor only panics for a bitness that is not 16, 32 or 64.
    let mut decoder = iced_x86::Decoder::with_ip(64, bytes, ip, DecoderOptions::NONE);
    let instruction = decoder.decode();
    (instruction, decoder.last_error())
}

/// @brief Tells whether an incomplete encoding is invalid whatever follows.
///
/// iced-x86 reads the byte after some invalid opcodes, such as 06, before it
/// rejects them. A processor does not: at the end of the mapped memory they
/// raise #UD and not a page fault.
///
/// It looks one byte ahead only. A few encodings, such as `c4 11`, stay
/// incomplete for longer. Following them would multiply the work by 256 for
/// each byte, and the bytes come from the sample.
///
/// @param bytes Bytes for which iced-x86 asks for more.
///
/// @return Whether each of the 256 bytes that could follow makes them invalid.
fn is_hopeless(bytes: &[u8]) -> bool {
    let mut longer = bytes.to_vec();
    longer.push(0);
    (0..=u8::MAX).all(|next| {
        if let Some(last) = longer.last_mut() {
            *last = next;
        }
        run(&longer, 0).1 == DecoderError::InvalidInstruction
    })
}

/// @brief Makes the example of the README a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
