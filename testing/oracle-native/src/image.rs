/*
 * @file image.rs
 * @brief The program that the child process executes at the beginning.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The program that the child process executes at the beginning.
//!
//! It is one page with a `syscall` instruction and never runs by itself: the
//! tracer uses the instruction to make the child call the kernel. A program of
//! its own, instead of a copy of this process, has nothing to hide and nothing
//! to clean: no memory of this process, no C library and no threads.

/// @brief Address of the page.
const PAGE: u64 = 0x7000_0000;
/// @brief Where the instruction is in the file and in the page.
const CODE: u64 = 64 + 2 * 56;
/// @brief Address of the instruction, which is the entry point.
pub const SYSCALL: u64 = PAGE + CODE;

/// @brief Builds the ELF file.
///
/// @return Its bytes.
pub fn build() -> Vec<u8> {
    let size = CODE + 2;
    let mut file = Vec::new();
    // ELF header: 64 bits, little endian, ET_EXEC, EM_X86_64.
    file.extend(b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0\x02\0\x3e\0\x01\0\0\0");
    for value in [SYSCALL, 64, 0] {
        file.extend(value.to_le_bytes());
    }
    // Flags, and the sizes and numbers of the two tables.
    file.extend(0_u32.to_le_bytes());
    for value in [64_u16, 56, 2, 64, 0, 0] {
        file.extend(value.to_le_bytes());
    }
    // PT_LOAD, readable and executable, and PT_GNU_STACK, not executable.
    for (kind, flags, address, size, align) in [
        (1_u32, 5_u32, PAGE, size, 0x1000),
        (0x6474_e551, 6, 0, 0, 16),
    ] {
        file.extend(kind.to_le_bytes());
        file.extend(flags.to_le_bytes());
        for value in [0, address, address, size, size, align] {
            file.extend(u64::to_le_bytes(value));
        }
    }
    file.extend([0x0f, 0x05]);
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_instruction_is_at_the_entry_point() {
        let file = build();
        let start = usize::try_from(CODE).unwrap();
        assert_eq!(file[start..], [0x0f, 0x05]);
        assert_eq!(file[24..32], SYSCALL.to_le_bytes());
    }
}
