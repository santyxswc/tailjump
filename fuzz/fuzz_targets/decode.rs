/*
 * @file decode.rs
 * @brief Fuzzes the decoder with arbitrary bytes at arbitrary addresses.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Fuzzes the decoder with arbitrary bytes at arbitrary addresses.
//!
//! The first eight bytes of the input are the address, and the rest are the
//! code. The properties are the ones that the tests of the decoder check:
//! the length is exact, a shorter input is incomplete, a longer one changes
//! nothing, the address only moves what depends on it, and the operands are
//! those that the mnemonic promises.

#![no_main]

use libfuzzer_sys::fuzz_target;
use tailjump_core::inst::{DecodeError, Decoder};
use tailjump_decode_iced::IcedDecoder;
use tailjump_fuzz::check_text;

#[path = "../../crates/tailjump-decode-iced/tests/suite/properties.rs"]
mod properties;

fuzz_target!(|data: &[u8]| {
    let Some((ip, bytes)) = data.split_first_chunk() else {
        return;
    };
    let ip = u64::from_le_bytes(*ip);
    properties::check(&IcedDecoder, bytes, ip);

    let decoded = IcedDecoder.decode(bytes, ip);
    match IcedDecoder.disassemble(bytes, ip) {
        Ok(line) => {
            check_text(&line.text);
            assert_eq!(line.bytes, &bytes[..line.bytes.len()]);
            let length = match &decoded {
                Ok(inst) => inst.length(),
                Err(
                    DecodeError::Unsupported { length, .. } | DecodeError::Absent { length, .. },
                ) => *length,
                Err(error) => panic!("{} and {error}", line.text),
            };
            assert_eq!(line.bytes.len(), usize::from(length));
            assert_eq!(line.inst, decoded.ok());
        }
        Err(error) => {
            check_text(&error);
            assert_eq!(decoded, Err(error));
        }
    }
});
