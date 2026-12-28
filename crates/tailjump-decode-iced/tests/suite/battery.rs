/*
 * @file battery.rs
 * @brief The tests that every decoder has to pass.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief The tests that every decoder has to pass.

use tailjump_core::inst::{DecodeError, Decoder, Inst, Mnemonic};

use crate::cases::{self, IP};
use crate::properties;
use crate::random::Random;

/// @brief Checks a decoder against the tables and with random bytes.
///
/// @param decoder The decoder.
pub fn battery<D: Decoder>(decoder: &D) {
    supported(decoder);
    unsupported(decoder);
    absent(decoder);
    invalid(decoder);
    incomplete(decoder);
    random_bytes(decoder);
}

/// @brief Every case of the table decodes to exactly what it says, and the
/// table has every mnemonic.
///
/// @param decoder The decoder.
fn supported<D: Decoder>(decoder: &D) {
    let cases = cases::supported();
    for (bytes, expected) in &cases {
        assert_eq!(
            decoder.decode(bytes, IP).as_ref(),
            Ok(expected),
            "{bytes:02x?}"
        );
        properties::check(decoder, bytes, IP);
        properties::check(decoder, bytes, u64::MAX - 3);
    }
    for mnemonic in Mnemonic::ALL {
        assert!(
            cases.iter().any(|(_, inst)| inst.mnemonic() == *mnemonic),
            "no case for {mnemonic}"
        );
    }
}

/// @brief Valid instructions outside the representation are named and measured.
///
/// @param decoder The decoder.
fn unsupported<D: Decoder>(decoder: &D) {
    for (bytes, name) in cases::unsupported() {
        let expected = DecodeError::Unsupported {
            length: u8::try_from(bytes.len()).expect("at most 15"),
            mnemonic: name.to_owned(),
        };
        assert_eq!(decoder.decode(&bytes, IP), Err(expected), "{bytes:02x?}");
        properties::check(decoder, &bytes, IP);
    }
}

/// @brief Instructions of later processors are named and measured too.
///
/// @param decoder The decoder.
fn absent<D: Decoder>(decoder: &D) {
    for (bytes, name) in cases::absent() {
        let expected = DecodeError::Absent {
            length: u8::try_from(bytes.len()).expect("at most 15"),
            mnemonic: name.to_owned(),
        };
        assert_eq!(decoder.decode(&bytes, IP), Err(expected), "{bytes:02x?}");
        properties::check(decoder, &bytes, IP);
    }
}

/// @brief What is not an instruction is said to be invalid.
///
/// @param decoder The decoder.
fn invalid<D: Decoder>(decoder: &D) {
    for bytes in cases::invalid() {
        assert_eq!(
            decoder.decode(&bytes, IP),
            Err(DecodeError::Invalid),
            "{bytes:02x?}"
        );
        properties::check(decoder, &bytes, IP);
    }
}

/// @brief The beginning of an instruction is not an error of the sample.
///
/// @param decoder The decoder.
fn incomplete<D: Decoder>(decoder: &D) {
    for bytes in cases::incomplete() {
        assert_eq!(
            decoder.decode(&bytes, IP),
            Err(DecodeError::NeedMoreBytes),
            "{bytes:02x?}"
        );
        properties::check(decoder, &bytes, IP);
    }
}

/// @brief Random bytes keep the properties. Half of the inputs start with
/// prefixes, because random ones seldom have more than one.
///
/// @param decoder The decoder.
fn random_bytes<D: Decoder>(decoder: &D) {
    const PREFIXES: [u8; 16] = [
        0x66, 0x67, 0xf0, 0xf2, 0xf3, 0x2e, 0x36, 0x3e, 0x26, 0x64, 0x65, 0x40, 0x41, 0x48, 0x4f,
        0x0f,
    ];
    let mut random = Random::new(0x6465_636f_6465_0001);
    let mut valid = 0;
    for round in 0..40_000 {
        let mut bytes: [u8; 18] = random.bytes();
        if round % 2 == 0 {
            let count = random.below(6);
            for byte in &mut bytes[..count] {
                *byte = random.pick(&PREFIXES);
            }
        }
        let length = random.below(bytes.len() + 1);
        let ip = random.next();
        properties::check(decoder, &bytes[..length], ip);
        valid += usize::from(decoder.decode(&bytes, ip).is_ok());
    }
    assert!(valid > 10_000, "only {valid} inputs were instructions");
    assert!(usize::from(Inst::MAX_LENGTH) < 18, "some inputs are longer");
}
