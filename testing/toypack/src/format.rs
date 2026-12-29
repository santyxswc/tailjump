/*
 * @file format.rs
 * @brief The parameters of the stubs, as they are in a packed file.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

//! @brief The parameters of the stubs, as they are in a packed file.
//!
//! `stub/common.inc` has the same numbers for the assembler. A test compares
//! them.

/// @brief What a layer does before it jumps to the next one.
pub mod layer {
    /// @brief The header of the packed file, in memory, says that the program
    /// starts at the next layer.
    pub const CLAIM_HEADER: u32 = 1;
    /// @brief `AT_ENTRY` says so.
    pub const CLAIM_AUXV: u32 = 2;
    /// @brief RSP does not point to what a program expects when it starts.
    pub const HIDE_STACK: u32 = 4;
    /// @brief It first calls a function that it generates, which does nothing.
    pub const CALL_DECOY: u32 = 8;
}

/// @brief What the loader does.
pub mod loader {
    /// @brief `AT_ENTRY` stays as the kernel wrote it.
    pub const KEEP_AUXV: u32 = 1;
    /// @brief The file header of the program is erased from memory.
    pub const WIPE_HEADER: u32 = 2;
    /// @brief A half of the program is written by the loader, and the other one
    /// by code that the loader generates.
    pub const SPLIT: u32 = 4;
    /// @brief `AT_PAGESZ` is erased from the auxiliary vector.
    pub const NO_PAGE_SIZE: u32 = 8;
    /// @brief Generated code runs between the loader and the program.
    pub const FAREWELL: u32 = 16;
    /// @brief [`layer::CLAIM_HEADER`](super::layer::CLAIM_HEADER), about that
    /// code.
    pub const LATE_HEADER: u32 = 32;
    /// @brief [`layer::CLAIM_AUXV`](super::layer::CLAIM_AUXV), about that code.
    pub const LATE_AUXV: u32 = 64;
    /// @brief [`layer::HIDE_STACK`](super::layer::HIDE_STACK), before that code.
    pub const LATE_HIDE: u32 = 128;
    /// @brief That code starts as a program in C does.
    pub const LATE_CODE: u32 = 256;
    /// @brief The program gets a copy of its stack, at a lower address.
    pub const MOVE_STACK: u32 = 512;
}

/// @brief The factor of the generator of the cipher.
const MULTIPLIER: u64 = 6_364_136_223_846_793_005;
/// @brief What the generator adds.
const INCREMENT: u64 = 1_442_695_040_888_963_407;
/// @brief Size of the blocks of a program that is split.
const BLOCK: usize = 256;
/// @brief What every other block is combined with.
const SPLIT_KEY: u8 = 0x5c;

/// @brief Encrypts or decrypts, which is the same.
///
/// It hides the bytes from whoever reads the file, and nothing else: the key is
/// next to them.
///
/// @param\[in,out\] bytes The bytes.
///
/// @param key The key.
pub fn cipher(bytes: &mut [u8], key: u64) {
    let mut state = key;
    for byte in bytes {
        state = state.wrapping_mul(MULTIPLIER).wrapping_add(INCREMENT);
        *byte ^= state.to_le_bytes()[7];
    }
}

/// @brief Changes the blocks of a segment that the loader does not write as they
/// are.
///
/// @param\[in,out\] bytes The segment.
pub fn split(bytes: &mut [u8]) {
    for block in bytes.chunks_mut(BLOCK).skip(1).step_by(2) {
        for byte in block {
            *byte ^= SPLIT_KEY;
        }
    }
}

/// @brief The parameters of a layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layer {
    /// @brief The constants of [`layer`].
    pub flags: u32,
    /// @brief Distance from the file header to the layer. Only the first one
    /// uses it.
    pub header: u32,
    /// @brief The key of the next layer.
    pub key: u64,
    /// @brief The size of the next layer.
    pub size: u64,
    /// @brief Address of the file header, as the packed file has it.
    pub base: u64,
    /// @brief Distance from the end of the layer to the next one.
    pub skip: u32,
}

impl Layer {
    /// @brief Writes them as the stub reads them.
    ///
    /// @return The bytes.
    pub fn to_bytes(self) -> Vec<u8> {
        [
            &self.flags.to_le_bytes()[..],
            &self.header.to_le_bytes(),
            &self.key.to_le_bytes(),
            &self.size.to_le_bytes(),
            &self.base.to_le_bytes(),
            &self.skip.to_le_bytes(),
            &[0; 4],
        ]
        .concat()
    }
}

/// @brief The parameters of the loader. The addresses are those of the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Loader {
    /// @brief The constants of [`loader`].
    pub flags: u32,
    /// @brief How many segments there are.
    pub segments: u32,
    /// @brief The first address, or zero if it can be anywhere.
    pub span: u64,
    /// @brief How many bytes the program takes.
    pub span_size: u64,
    /// @brief Where it starts.
    pub entry: u64,
    /// @brief Distance from the file header of the packed file to its first
    /// instruction.
    pub own_entry: u64,
    /// @brief Where its file header is.
    pub headers: u64,
    /// @brief Where its program headers are.
    pub table: u64,
    /// @brief Address of the file header of the packed file, as it has it.
    pub base: u64,
    /// @brief How many program headers it has.
    pub table_count: u32,
}

impl Loader {
    /// @brief Writes them as the stub reads them.
    ///
    /// @return The bytes.
    pub fn to_bytes(self) -> Vec<u8> {
        [
            &self.flags.to_le_bytes()[..],
            &self.segments.to_le_bytes(),
            &self.span.to_le_bytes(),
            &self.span_size.to_le_bytes(),
            &self.entry.to_le_bytes(),
            &self.own_entry.to_le_bytes(),
            &self.headers.to_le_bytes(),
            &self.table.to_le_bytes(),
            &self.base.to_le_bytes(),
            &self.table_count.to_le_bytes(),
            &[0; 4],
        ]
        .concat()
    }
}

/// @brief A segment, after the parameters of the loader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Record {
    /// @brief Its address.
    pub address: u64,
    /// @brief Bytes that it has in the file.
    pub size: u64,
    /// @brief Bytes that it has in memory.
    pub memory: u64,
    /// @brief Distance from the end of the loader to its contents.
    pub offset: u64,
    /// @brief The permissions, as `mprotect` takes them.
    pub protection: u32,
}

impl Record {
    /// @brief Size of a record.
    pub const SIZE: usize = 40;

    /// @brief Writes it as the stub reads it.
    ///
    /// @return The bytes.
    pub fn to_bytes(self) -> Vec<u8> {
        [
            &self.address.to_le_bytes()[..],
            &self.size.to_le_bytes(),
            &self.memory.to_le_bytes(),
            &self.offset.to_le_bytes(),
            &self.protection.to_le_bytes(),
            &[0; 4],
        ]
        .concat()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_assembler_has_the_same_numbers() {
        let source = include_str!("../stub/common.inc");
        let value = |name: &str| {
            let line = source.lines().find_map(|line| line.strip_prefix(name))?;
            let number = line.trim().strip_prefix("equ")?.split_whitespace().next()?;
            match number.strip_prefix("0x") {
                Some(digits) => u64::from_str_radix(digits, 16).ok(),
                None => number.parse().ok(),
            }
        };
        for (name, expected) in [
            ("CLAIM_HEADER", layer::CLAIM_HEADER.into()),
            ("CLAIM_AUXV", layer::CLAIM_AUXV.into()),
            ("HIDE_STACK", layer::HIDE_STACK.into()),
            ("CALL_DECOY", layer::CALL_DECOY.into()),
            ("KEEP_AUXV", loader::KEEP_AUXV.into()),
            ("WIPE_HEADER", loader::WIPE_HEADER.into()),
            ("SPLIT ", loader::SPLIT.into()),
            ("NO_PAGE_SIZE", loader::NO_PAGE_SIZE.into()),
            ("FAREWELL", loader::FAREWELL.into()),
            ("LATE_HEADER", loader::LATE_HEADER.into()),
            ("LATE_AUXV", loader::LATE_AUXV.into()),
            ("LATE_HIDE", loader::LATE_HIDE.into()),
            ("LATE_CODE", loader::LATE_CODE.into()),
            ("MOVE_STACK", loader::MOVE_STACK.into()),
            ("MULTIPLIER", MULTIPLIER),
            ("INCREMENT", INCREMENT),
            ("BLOCK", 256),
            ("SPLIT_KEY", SPLIT_KEY.into()),
        ] {
            assert_eq!(value(name), Some(expected), "{name}");
        }
    }

    #[test]
    fn doing_it_twice_changes_nothing() {
        let text: Vec<u8> = (0..=255).cycle().take(1000).collect();
        let mut changed = text.clone();
        cipher(&mut changed, 7);
        assert_ne!(changed, text);
        cipher(&mut changed, 7);
        assert_eq!(changed, text);
        split(&mut changed);
        assert_eq!(changed[..256], text[..256]);
        assert_ne!(changed[256..512], text[256..512]);
        assert_eq!(changed[512..768], text[512..768]);
    }
}
