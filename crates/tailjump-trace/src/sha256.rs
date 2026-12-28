/*
 * @file sha256.rs
 * @brief SHA-256.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief SHA-256, as FIPS 180-4 defines it.
//!
//! It is here because the crates that touch a sample depend on nobody else. It
//! only names files and traces: nothing secret goes through it.

use core::fmt;

/// @brief The first 32 bits of the fractional parts of the cube roots of the
/// first 64 primes (FIPS 180-4, 4.2.2).
const CONSTANTS: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

/// @brief The state before the first block (FIPS 180-4, 5.3.3).
const START: [u32; 8] = [
    0x6a09_e667,
    0xbb67_ae85,
    0x3c6e_f372,
    0xa54f_f53a,
    0x510e_527f,
    0x9b05_688c,
    0x1f83_d9ab,
    0x5be0_cd19,
];

/// @brief Size of a block in bytes.
const BLOCK: usize = 64;

/// @brief A SHA-256 hash. It displays as 64 hexadecimal digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Digest(pub [u8; 32]);

impl fmt::Display for Digest {
    /// @brief Writes the digits in lowercase.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

/// @brief Computes a hash little by little.
///
/// ```
/// use tailjump_trace::Sha256;
///
/// let mut hasher = Sha256::new();
/// hasher.update(b"a");
/// hasher.update(b"bc");
/// assert!(hasher.finish().to_string().starts_with("ba7816bf8f01cfea"));
/// ```
#[derive(Debug, Clone)]
pub struct Sha256 {
    /// @brief The state after the complete blocks.
    state: [u32; 8],
    /// @brief The bytes of the block that is not complete.
    block: [u8; BLOCK],
    /// @brief How many there are, always fewer than [`BLOCK`].
    filled: usize,
    /// @brief Bytes received.
    length: u64,
}

impl Default for Sha256 {
    /// @brief The same as [`Sha256::new`].
    ///
    /// @return The hasher.
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    /// @brief Starts with no bytes.
    ///
    /// @return The hasher.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: START,
            block: [0; BLOCK],
            filled: 0,
            length: 0,
        }
    }

    /// @brief Hashes some bytes at once.
    ///
    /// @param bytes The bytes.
    ///
    /// @return The hash.
    #[must_use]
    pub fn of(bytes: &[u8]) -> Digest {
        let mut hasher = Self::new();
        hasher.update(bytes);
        hasher.finish()
    }

    /// @brief Adds bytes at the end.
    ///
    /// @param bytes The bytes.
    pub fn update(&mut self, bytes: &[u8]) {
        let length = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        self.length = self.length.wrapping_add(length);
        let mut rest = bytes;
        while !rest.is_empty() {
            let room = self.block.get_mut(self.filled..).unwrap_or_default();
            let size = room.len().min(rest.len());
            let (now, later) = rest.split_at_checked(size).unwrap_or((rest, &[]));
            for (to, from) in room.iter_mut().zip(now) {
                *to = *from;
            }
            self.filled = self.filled.saturating_add(size);
            rest = later;
            if self.filled >= BLOCK {
                compress(&mut self.state, &self.block);
                self.filled = 0;
            }
        }
    }

    /// @brief Ends the message.
    ///
    /// @return The hash.
    #[must_use]
    pub fn finish(mut self) -> Digest {
        let bits = self.length.wrapping_mul(8);
        self.update(&[0x80]);
        while self.filled != BLOCK - 8 {
            self.update(&[0]);
        }
        self.update(&bits.to_be_bytes());
        let mut digest = [0; 32];
        for (to, word) in digest.as_chunks_mut::<4>().0.iter_mut().zip(self.state) {
            *to = word.to_be_bytes();
        }
        Digest(digest)
    }
}

/// @brief Mixes a block into the state (FIPS 180-4, 6.2.2).
///
/// @param\[in,out\] state The state.
///
/// @param block The block.
#[expect(
    clippy::many_single_char_names,
    reason = "they are the names of the standard"
)]
fn compress(state: &mut [u32; 8], block: &[u8; BLOCK]) {
    // The last 16 words of the schedule. The oldest one is replaced by the next.
    let mut words = [0_u32; 16];
    for (word, bytes) in words.iter_mut().zip(block.as_chunks::<4>().0) {
        *word = u32::from_be_bytes(*bytes);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    let (rounds, _) = CONSTANTS.as_chunks::<16>();
    for (index, constants) in rounds.iter().enumerate() {
        if index > 0 {
            schedule(&mut words);
        }
        for (constant, word) in constants.iter().zip(words) {
            let sum = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choice = (e & f) ^ (!e & g);
            let first = h
                .wrapping_add(sum)
                .wrapping_add(choice)
                .wrapping_add(*constant)
                .wrapping_add(word);
            let sum = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let second = sum.wrapping_add(majority);
            (h, g, f, e) = (g, f, e, d.wrapping_add(first));
            (d, c, b, a) = (c, b, a, first.wrapping_add(second));
        }
    }
    for (old, new) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
        *old = old.wrapping_add(new);
    }
}

/// @brief Replaces 16 words of the schedule with the 16 that follow.
///
/// @param\[in,out\] words The words.
fn schedule(words: &mut [u32; 16]) {
    for _ in 0..16 {
        let [oldest, second, .., last_but_one, _] = *words;
        let [_, _, _, _, _, _, _, _, _, tenth, ..] = *words;
        let low = second.rotate_right(7) ^ second.rotate_right(18) ^ (second >> 3);
        let high = last_but_one.rotate_right(17) ^ last_but_one.rotate_right(19);
        let high = high ^ (last_but_one >> 10);
        words.rotate_left(1);
        if let Some(newest) = words.last_mut() {
            *newest = oldest
                .wrapping_add(low)
                .wrapping_add(tenth)
                .wrapping_add(high);
        }
    }
}
