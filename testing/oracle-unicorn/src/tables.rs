/*
 * @file tables.rs
 * @brief The physical memory that the emulated processor starts with.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The physical memory that the emulated processor starts with.
//!
//! Without page tables Unicorn uses each address as it is, knows nothing about
//! canonical addresses and runs everything with the privileges of the kernel.
//! With them the emulated processor does what a real one does under an
//! operating system: page faults and general protection exceptions come from
//! the code that emulates its memory unit, and `hlt` is refused in user mode.

use difftest::{Memory, REGIONS, layout};

/// @brief Physical address of the regions of the cases, one after another.
pub const CONTENTS: u64 = 0x10_0000;
/// @brief Physical address of the page tables, after the regions.
const TABLES: u64 = CONTENTS + Memory::SIZE as u64;
/// @brief How many tables there are room for: one of the first level, and at
/// most three more for each region and for the code of the kernel.
const TABLE_COUNT: u64 = 1 + 3 * (REGIONS.len() as u64 + 1);
/// @brief Physical address of the code that switches to user mode. It has the
/// same virtual address, and only the kernel can use it.
pub const KERNEL: u64 = TABLES + TABLE_COUNT * layout::PAGE;
/// @brief Size of the physical memory.
pub const SIZE: u64 = KERNEL + layout::PAGE - CONTENTS;

/// @brief The entry is valid.
const PRESENT: u64 = 1 << 0;
/// @brief The memory can be written.
const WRITABLE: u64 = 1 << 1;
/// @brief User mode can access it.
const USER: u64 = 1 << 2;
/// @brief The memory cannot be executed.
const NOT_EXECUTABLE: u64 = 1 << 63;

/// @brief Page tables that are being built.
struct Tables {
    /// @brief The entries of all the tables. The first table is the root.
    entries: Vec<[u64; 512]>,
}

impl Tables {
    /// @brief Maps a page.
    ///
    /// @param address Virtual address.
    ///
    /// @param physical Physical address.
    ///
    /// @param flags Permissions.
    fn map(&mut self, address: u64, physical: u64, flags: u64) {
        let mut table = 0;
        for level in [39, 30, 21] {
            let index = (address >> level & 511) as usize;
            if self.entries[table][index] == 0 {
                self.entries.push([0; 512]);
                let next = TABLES + (self.entries.len() as u64 - 1) * layout::PAGE;
                self.entries[table][index] = next | PRESENT | WRITABLE | USER;
            }
            let next = self.entries[table][index] & !0xfff;
            table = ((next - TABLES) / layout::PAGE) as usize;
        }
        self.entries[table][(address >> 12 & 511) as usize] = physical | PRESENT | flags;
    }
}

/// @brief Builds the page tables.
///
/// @return The contents of the memory at [`TABLES`].
fn page_tables() -> Vec<u8> {
    let mut tables = Tables {
        entries: vec![[0; 512]],
    };
    let mut physical = CONTENTS;
    for region in REGIONS {
        let mut flags = USER;
        if region.writable {
            flags |= WRITABLE;
        }
        if !region.executable {
            flags |= NOT_EXECUTABLE;
        }
        for offset in (0..region.size as u64).step_by(layout::PAGE_SIZE) {
            tables.map(region.start + offset, physical, flags);
            physical += layout::PAGE;
        }
    }
    tables.map(KERNEL, KERNEL, 0);
    assert!(tables.entries.len() as u64 <= TABLE_COUNT);
    let entries = tables.entries.iter().flatten();
    entries.flat_map(|entry| entry.to_le_bytes()).collect()
}

/// @brief How many instructions [`kernel`] has.
pub const KERNEL_INSTRUCTIONS: usize = 19;

/// @brief The code that switches paging and SSE on and goes to user mode.
///
/// @return The code. It leaves the processor in user mode, at the first address of
/// the code page of the cases.
fn kernel() -> Vec<u8> {
    let low = |address: u64| u32::try_from(address).expect("below 4 GiB").to_le_bytes();
    let mut code = Vec::new();
    // EFER |= SCE | NXE: mov ecx, 0xc0000080; rdmsr; or eax, 0x801; wrmsr
    code.extend(b"\xb9\x80\x00\x00\xc0\x0f\x32\x0d\x01\x08\x00\x00\x0f\x30");
    // STAR, the selectors for sysret:
    // mov ecx, 0xc0000081; xor eax, eax; mov edx, 0x00230010; wrmsr
    code.extend(b"\xb9\x81\x00\x00\xc0\x31\xc0\xba\x10\x00\x23\x00\x0f\x30");
    // CR4 |= PAE | OSFXSR | OSXMMEXCPT, the last two for SSE:
    // mov rax, cr4; or eax, 0x620; mov cr4, rax
    code.extend(b"\x0f\x20\xe0\x0d\x20\x06\x00\x00\x0f\x22\xe0");
    // mov eax, TABLES; mov cr3, rax
    code.push(0xb8);
    code.extend(low(TABLES));
    code.extend(b"\x0f\x22\xd8");
    // CR0 |= PG: mov rax, cr0; bts eax, 31; mov cr0, rax
    code.extend(b"\x0f\x20\xc0\x0f\xba\xe8\x1f\x0f\x22\xc0");
    // mov ecx, CODE; mov r11d, 0x202; sysretq
    code.push(0xb9);
    code.extend(low(layout::CODE));
    code.extend(b"\x41\xbb\x02\x02\x00\x00\x48\x0f\x07");
    code
}

/// @brief Builds the physical memory.
///
/// @return The contents of the [`SIZE`] bytes at [`CONTENTS`].
pub fn physical_memory() -> Vec<u8> {
    let mut memory = vec![0; Memory::SIZE];
    memory.extend(page_tables());
    memory.resize(usize::try_from(KERNEL - CONTENTS).expect("small"), 0);
    memory.extend(kernel());
    memory
}

#[cfg(test)]
mod tests {
    use super::*;

    /// @brief Translates an address as the processor does.
    fn translate(memory: &[u8], address: u64) -> Option<(u64, u64)> {
        let mut table = TABLES;
        let mut flags = 0;
        for level in [39, 30, 21, 12] {
            let place = usize::try_from(table - CONTENTS + (address >> level & 511) * 8).unwrap();
            let entry = u64::from_le_bytes(memory[place..place + 8].try_into().unwrap());
            if entry & PRESENT == 0 {
                return None;
            }
            table = entry & 0xf_ffff_f000;
            flags = entry;
        }
        Some((table + (address & 0xfff), flags))
    }

    #[test]
    fn every_byte_of_the_regions_is_mapped_with_its_permissions() {
        let memory = physical_memory();
        for region in REGIONS {
            for address in (region.start..region.end()).step_by(0x800) {
                let (physical, flags) = translate(&memory, address).unwrap();
                let position = Memory::position(address).unwrap() as u64;
                assert_eq!(physical, CONTENTS + position);
                assert_eq!(flags & WRITABLE != 0, region.writable);
                assert_eq!(flags & NOT_EXECUTABLE == 0, region.executable);
                assert_ne!(flags & USER, 0);
            }
        }
        assert_eq!(translate(&memory, layout::CODE - 1), None);
        assert_eq!(translate(&memory, KERNEL).unwrap().1 & USER, 0);
    }
}
