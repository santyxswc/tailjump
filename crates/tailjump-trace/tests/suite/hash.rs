/*
 * @file hash.rs
 * @brief SHA-256 against the examples of NIST.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief SHA-256 against the examples of NIST.

use tailjump_trace::Sha256;

#[test]
fn the_examples_of_nist() {
    // https://csrc.nist.gov/projects/cryptographic-standards-and-guidelines/example-values
    // and the one of a million letters of FIPS 180-2, appendix B.3.
    let million = vec![b'a'; 1_000_000];
    for (message, hash) in [
        (
            &b""[..],
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        ),
        (
            b"abc",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ),
        (
            b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
        ),
        (
            &million,
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0",
        ),
    ] {
        assert_eq!(Sha256::of(message).to_string(), hash);
    }
}

#[test]
fn the_pieces_of_a_message_do_not_matter() {
    let message: Vec<u8> = (0..=255).cycle().take(1000).collect();
    for size in [1, 3, 55, 56, 63, 64, 65, 999] {
        let mut hasher = Sha256::new();
        for piece in message.chunks(size) {
            hasher.update(piece);
        }
        assert_eq!(hasher.finish(), Sha256::of(&message), "{size}");
    }
}
