/*
 * @file disassembly.rs
 * @brief Tests of the text and of its agreement with the translation.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Tests of the text and of its agreement with the translation.

use tailjump_core::inst::{DecodeError, Decoder};
use tailjump_decode_iced::IcedDecoder;

use crate::cases::{self, IP};
use crate::random::Random;

/// @brief Asserts that both functions of the decoder agree about some bytes.
///
/// @param bytes The bytes.
///
/// @param ip Address of the first one.
fn agree(bytes: &[u8], ip: u64) {
    match (
        IcedDecoder.disassemble(bytes, ip),
        IcedDecoder.decode(bytes, ip),
    ) {
        (Ok(line), decoded) => {
            assert_eq!(line.bytes, &bytes[..line.bytes.len()]);
            assert!(line.text.chars().all(|c| c == ' ' || c.is_ascii_graphic()));
            assert_eq!(line.inst, decoded.clone().ok());
            match decoded {
                Ok(inst) => assert_eq!(line.bytes.len(), usize::from(inst.length())),
                Err(
                    DecodeError::Unsupported { length, mnemonic }
                    | DecodeError::Absent { length, mnemonic },
                ) => {
                    assert_eq!(line.bytes.len(), usize::from(length));
                    assert!(line.text.contains(&mnemonic), "{} is {mnemonic}", line.text);
                }
                Err(error) => panic!("{} and {error}", line.text),
            }
        }
        (Err(error), decoded) => assert_eq!(decoded, Err(error)),
    }
}

#[test]
fn the_text_and_the_translation_come_from_the_same_bytes() {
    for (bytes, _) in cases::supported() {
        agree(&bytes, IP);
    }
    for (bytes, _) in cases::unsupported().into_iter().chain(cases::absent()) {
        agree(&bytes, IP);
    }
    let mut random = Random::new(0x7465_7874_0000_0001);
    for _ in 0..40_000 {
        let bytes: [u8; 16] = random.bytes();
        agree(&bytes[..random.below(17)], random.next());
    }
}

#[test]
fn the_text_is_in_intel_syntax() {
    let lines: [(&[u8], &str); 12] = [
        (&[0xb8, 0xff, 0, 0, 0], "mov eax,0xff"),
        (
            &[0x8b, 0x44, 0x8b, 0xf0],
            "mov eax,dword ptr [rbx+rcx*4-0x10]",
        ),
        (&[0x8b, 0x05, 0x10, 0, 0, 0], "mov eax,dword ptr [rip+0x10]"),
        (&[0x64, 0x8b, 0x03], "mov eax,dword ptr fs:[rbx]"),
        (&[0xe8, 0, 0, 0, 0], "call 0x401005"),
        (&[0x75, 0xfe], "jne 0x401000"),
        (&[0x3e, 0xff, 0xe0], "notrack jmp rax"),
        (&[0xf3, 0xc3], "rep ret"),
        (&[0xf0, 0x01, 0x13], "lock add dword ptr [rbx],edx"),
        (&[0x0f, 0xa2], "cpuid"),
        (&[0xc5, 0xf8, 0x77], "vzeroupper"),
        (&[0xd9, 0xe8], "fld1"),
    ];
    for (bytes, text) in lines {
        let line = IcedDecoder.disassemble(bytes, IP).expect("valid");
        assert_eq!(line.text, text);
        assert_eq!(line.bytes, bytes);
    }
}

#[test]
fn what_is_not_an_instruction_has_no_text() {
    assert_eq!(
        IcedDecoder.disassemble(&[0x06], IP),
        Err(DecodeError::Invalid)
    );
    assert_eq!(
        IcedDecoder.disassemble(&[0x0f], IP),
        Err(DecodeError::NeedMoreBytes)
    );
}
