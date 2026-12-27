/*
 * @file cpuid.rs
 * @brief Which processor the emulator says that it is.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief Which processor the emulator says that it is.
//!
//! It is the first generation of the AMD Athlon 64, the processor for which
//! x86-64 was made: SSE2 and nothing after it. No bit is invented, so a program
//! that knows that model finds what it expects. There is no hypervisor bit.
//!
//! The answer is a contract. An instruction of an extension that is not
//! announced here raises #UD, and everything that says what the processor has
//! says the same, such as `AT_HWCAP` in Linux. See
//! `docs/adr/0021-cpuid-as-a-contract.md`.
//!
//! ```
//! use tailjump_core::cpu::cpuid::{FEATURES, cpuid};
//!
//! let vendor = cpuid(0, 0);
//! assert_eq!(vendor.ebx.to_le_bytes(), *b"Auth");
//! assert_eq!(cpuid(1, 0).edx, FEATURES);
//! // Neither AVX nor a hypervisor.
//! assert_eq!(cpuid(1, 0).ecx, 0);
//! ```

/// @brief EDX of leaf 1. Linux gives the same number in `AT_HWCAP`.
///
/// FPU, VME, DE, PSE, TSC, MSR, PAE, MCE, CX8, APIC, SEP, MTRR, PGE, MCA, CMOV,
/// PAT, PSE36, CLFSH, MMX, FXSR, SSE and SSE2.
pub const FEATURES: u32 = 0x078b_fbff;

/// @brief EDX of leaf 0x80000001: what leaf 1 has in common, SYSCALL, NX and long
/// mode.
///
/// The real one also has 3DNow! and its extensions, which later processors
/// dropped. They are not announced.
const EXTENDED_FEATURES: u32 = 0x2193_fbff;

/// @brief EAX of leaf 1: family 15, model 4, stepping 8.
const SIGNATURE: u32 = 0x0000_0f48;

/// @brief The name, in leaves 0x80000002 to 0x80000004.
const NAME: &[u8; 48] = b"AMD Athlon(tm) 64 Processor 3200+\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0";

/// @brief What `cpuid` leaves in the registers. The upper halves are cleared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Leaf {
    /// @brief EAX.
    pub eax: u32,
    /// @brief EBX.
    pub ebx: u32,
    /// @brief ECX.
    pub ecx: u32,
    /// @brief EDX.
    pub edx: u32,
}

/// @brief Writes a leaf from the order of the manual.
///
/// @param eax EAX.
///
/// @param ebx EBX.
///
/// @param ecx ECX.
///
/// @param edx EDX.
///
/// @return The leaf.
const fn leaf(eax: u32, ebx: u32, ecx: u32, edx: u32) -> Leaf {
    Leaf { eax, ebx, ecx, edx }
}

/// @brief Cuts a part of the name.
///
/// @param index Number of the part.
///
/// @return The 16 characters.
fn name(index: usize) -> Leaf {
    let mut words = NAME
        .as_chunks()
        .0
        .iter()
        .map(|word| u32::from_le_bytes(*word))
        .skip(index.saturating_mul(4));
    let mut next = || words.next().unwrap_or_default();
    leaf(next(), next(), next(), next())
}

/// @brief Answers `cpuid`.
///
/// @param function EAX.
///
/// @param _index ECX. No leaf of this processor has more than one part.
///
/// @return The four registers. All of them are zero for a leaf that does not
/// exist, as in every processor of this vendor.
#[must_use]
pub fn cpuid(function: u32, _index: u32) -> Leaf {
    // "AuthenticAMD", in the order EBX, EDX, ECX.
    let vendor = |last| leaf(last, 0x6874_7541, 0x444d_4163, 0x6974_6e65);
    match function {
        0 => vendor(1),
        // Lines of 64 bytes for `clflush`, one processor, and its number is 0.
        1 => leaf(SIGNATURE, 0x0000_0800, 0, FEATURES),
        0x8000_0000 => vendor(0x8000_0008),
        0x8000_0001 => leaf(SIGNATURE, 0, 0, EXTENDED_FEATURES),
        0x8000_0002 => name(0),
        0x8000_0003 => name(1),
        0x8000_0004 => name(2),
        // Two caches of 64 KiB in 2 ways, for data and for instructions, with
        // their translation buffers.
        0x8000_0005 => leaf(0xff08_ff08, 0xff20_ff20, 0x4002_0140, 0x4002_0140),
        // A second one of 512 KiB in 16 ways, and no third one.
        0x8000_0006 => leaf(0, 0x4200_4200, 0x0200_8140, 0),
        // 40 bits of physical addresses and 48 of virtual ones.
        0x8000_0008 => leaf(0x0000_3028, 0, 0, 0),
        _ => Leaf::default(),
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::{FEATURES, Leaf, cpuid};

    #[test]
    fn the_name_and_the_vendor_are_readable() {
        let text = |leaf: Leaf| {
            [leaf.eax, leaf.ebx, leaf.ecx, leaf.edx]
                .map(u32::to_le_bytes)
                .concat()
        };
        let parts = [0x8000_0002, 0x8000_0003, 0x8000_0004];
        let name: Vec<u8> = parts.into_iter().flat_map(|n| text(cpuid(n, 0))).collect();
        assert!(name.starts_with(b"AMD Athlon(tm) 64 Processor 3200+\0"));
        for (function, last) in [(0, 1), (0x8000_0000, 0x8000_0008)] {
            let Leaf { eax, ebx, ecx, edx } = cpuid(function, 0);
            assert_eq!(eax, last);
            let vendor = [ebx, edx, ecx].map(u32::to_le_bytes).concat();
            assert_eq!(vendor, b"AuthenticAMD");
        }
    }

    #[test]
    fn only_the_first_extensions_are_announced() {
        let has = |bit: u32| FEATURES & (1 << bit) != 0;
        // cmov, fxsave, SSE and SSE2.
        assert!([15, 24, 25, 26].into_iter().all(has));
        // SSE3, AVX, OSXSAVE and the bit of a hypervisor are in ECX.
        assert_eq!(cpuid(1, 0).ecx, 0);
        // syscall and 64-bit mode, without rdtscp.
        let extended = cpuid(0x8000_0001, 0);
        assert_eq!(
            extended.edx & (1 << 11 | 1 << 27 | 1 << 29),
            1 << 11 | 1 << 29
        );
        // popcnt, lzcnt and the AMD extensions.
        assert_eq!(extended.ecx, 0);
    }

    #[test]
    fn a_leaf_that_does_not_exist_is_zero() {
        for function in [
            2,
            4,
            7,
            0xd,
            0x4000_0000,
            0x8000_0009,
            0x8000_001d,
            u32::MAX,
        ] {
            assert_eq!(cpuid(function, 0), Leaf::default(), "{function:#x}");
        }
        assert_eq!(cpuid(1, 7), cpuid(1, 0));
    }
}
