/*
 * @file state.rs
 * @brief The state of a processor before and after one instruction.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The state of a processor before and after one instruction.
//!
//! The types belong to no implementation. They have what a user program can
//! see of the integer part of the processor and of SSE, and a small memory at
//! fixed addresses.

use std::fmt;

/// @brief A bit of RFLAGS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u64)]
pub enum Flag {
    /// @brief Carry.
    Cf = 1 << 0,
    /// @brief Parity.
    Pf = 1 << 2,
    /// @brief Carry out of the lower four bits.
    Af = 1 << 4,
    /// @brief Zero.
    Zf = 1 << 6,
    /// @brief Sign.
    Sf = 1 << 7,
    /// @brief Direction of the string instructions.
    Df = 1 << 10,
    /// @brief Overflow.
    Of = 1 << 11,
}

impl Flag {
    /// @brief The flags of a state, in the order of their bits.
    pub const ALL: [Self; 7] = [
        Self::Cf,
        Self::Pf,
        Self::Af,
        Self::Zf,
        Self::Sf,
        Self::Df,
        Self::Of,
    ];

    /// @brief The bit in RFLAGS.
    ///
    /// @return A number with one bit set.
    #[must_use]
    pub const fn bit(self) -> u64 {
        self as u64
    }

    /// @brief Names the flags of a mask.
    ///
    /// @param mask Bits of RFLAGS.
    ///
    /// @return For example `CF OF`.
    #[must_use]
    pub fn names(mask: u64) -> String {
        let names: Vec<String> = Self::ALL
            .iter()
            .filter(|flag| mask & flag.bit() != 0)
            .map(|flag| format!("{flag:?}").to_uppercase())
            .collect();
        names.join(" ")
    }
}

/// @brief The flags that an arithmetic instruction writes.
pub const STATUS_FLAGS: u64 = Flag::Cf.bit()
    | Flag::Pf.bit()
    | Flag::Af.bit()
    | Flag::Zf.bit()
    | Flag::Sf.bit()
    | Flag::Of.bit();

/// @brief The bits of RFLAGS that are 1 in every state: bit 1, which is always
/// so, and IF, because a user program runs with interrupts enabled.
///
/// The bits that are not here and have no [`Flag`] are 0 in every state. An
/// implementation keeps to itself those that it needs, such as the trap flag.
pub const FLAGS_ALWAYS_SET: u64 = 1 << 1 | 1 << 9;

/// @brief Names of the general registers, in the order of their encoding.
pub const REGISTER_NAMES: [&str; 16] = [
    "rax", "rcx", "rdx", "rbx", "rsp", "rbp", "rsi", "rdi", "r8", "r9", "r10", "r11", "r12", "r13",
    "r14", "r15",
];

/// @brief The registers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CpuState {
    /// @brief The general registers, in the order of [`REGISTER_NAMES`].
    pub gpr: [u64; 16],
    /// @brief Address of the next instruction.
    pub rip: u64,
    /// @brief The flags: those of [`Flag`] and [`FLAGS_ALWAYS_SET`].
    pub rflags: u64,
    /// @brief Base of the segment FS.
    pub fs_base: u64,
    /// @brief Base of the segment GS.
    pub gs_base: u64,
    /// @brief The vector registers, XMM0 to XMM15.
    pub xmm: [u128; 16],
    /// @brief Control and status of the floating-point operations of SSE.
    pub mxcsr: u32,
}

/// @brief MXCSR as a program finds it when it starts.
pub const INITIAL_MXCSR: u32 = 0x1f80;

impl Default for CpuState {
    /// @brief Zeros, at the start of the code page.
    ///
    /// @return The state.
    fn default() -> Self {
        Self {
            gpr: [0; 16],
            rip: layout::CODE,
            rflags: FLAGS_ALWAYS_SET,
            fs_base: 0,
            gs_base: 0,
            xmm: [0; 16],
            mxcsr: INITIAL_MXCSR,
        }
    }
}

/// @brief A range of mapped memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    /// @brief What it is for.
    pub name: &'static str,
    /// @brief First address, a multiple of the page size.
    pub start: u64,
    /// @brief Size in bytes, a multiple of the page size.
    pub size: usize,
    /// @brief Whether it can be written.
    pub writable: bool,
    /// @brief Whether it can be executed. Everything can be read.
    pub executable: bool,
}

impl Region {
    /// @brief The first address after the region.
    ///
    /// @return The address.
    #[must_use]
    pub const fn end(&self) -> u64 {
        self.start + self.size as u64
    }
}

/// @brief The addresses of the regions.
///
/// All but one are below 2 GiB, where every kind of operand reaches them: 32-bit
/// addresses, absolute displacements and displacements from RIP. The other one
/// needs more than 32 bits, so that an address that lost its upper half is
/// noticed. There is nothing mapped next to them, except for the two pages of
/// data that the read-only page follows.
pub mod layout {
    /// @brief Size of a page.
    pub const PAGE: u64 = 0x1000;
    /// @brief The same, for the size of an array.
    pub const PAGE_SIZE: usize = 0x1000;
    /// @brief The code: one page that can be executed and not written.
    pub const CODE: u64 = 0x1000_0000;
    /// @brief The data: two pages that can be written.
    pub const DATA: u64 = 0x2000_0000;
    /// @brief One page that can only be read, right after [`DATA`].
    pub const CONSTANTS: u64 = 0x2000_2000;
    /// @brief The stack: one page that can be written.
    pub const STACK: u64 = 0x3000_0000;
    /// @brief One page that can be written, at an address of 45 bits.
    pub const HIGH: u64 = 0x1234_5678_9000;
}

/// @brief The mapped memory. It is the same in every case, and nothing else is
/// mapped.
pub const REGIONS: [Region; 5] = [
    region("code", layout::CODE, 1, false, true),
    region("data", layout::DATA, 2, true, false),
    region("constants", layout::CONSTANTS, 1, false, false),
    region("stack", layout::STACK, 1, true, false),
    region("high", layout::HIGH, 1, true, false),
];

/// @brief Describes a region.
///
/// @param name What it is for.
///
/// @param start First address.
///
/// @param pages Size in pages.
///
/// @param writable Whether it can be written.
///
/// @param executable Whether it can be executed.
///
/// @return The region.
const fn region(
    name: &'static str,
    start: u64,
    pages: usize,
    writable: bool,
    executable: bool,
) -> Region {
    Region {
        name,
        start,
        size: pages * 0x1000,
        writable,
        executable,
    }
}

/// @brief The contents of [`REGIONS`].
#[derive(Clone, PartialEq, Eq)]
pub struct Memory(Box<[u8]>);

impl Memory {
    /// @brief Size of all the regions together.
    pub const SIZE: usize = {
        let mut size = 0;
        let mut index = 0;
        while index < REGIONS.len() {
            size += REGIONS[index].size;
            index += 1;
        }
        size
    };

    /// @brief Takes the contents from an implementation.
    ///
    /// @param bytes The regions, one after another in the order of [`REGIONS`].
    ///
    /// @return The memory, or `None` if the size is not [`Memory::SIZE`].
    #[must_use]
    pub fn from_bytes(bytes: Vec<u8>) -> Option<Self> {
        (bytes.len() == Self::SIZE).then(|| Self(bytes.into_boxed_slice()))
    }

    /// @brief Memory full of zeros.
    ///
    /// @return The memory.
    #[must_use]
    pub fn zeroed() -> Self {
        Self(vec![0; Self::SIZE].into_boxed_slice())
    }

    /// @brief Writes all of it.
    ///
    /// @param word Gives each word of 8 bytes, from its number.
    pub(crate) fn fill(&mut self, word: impl Fn(u64) -> u64) {
        for (index, bytes) in (0..).zip(self.0.as_chunks_mut::<8>().0) {
            *bytes = word(index).to_le_bytes();
        }
    }

    /// @brief The contents, in the form of [`Memory::from_bytes`].
    ///
    /// @return The bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// @brief Finds a byte in [`Memory::as_bytes`].
    ///
    /// @param address Its address.
    ///
    /// @return The position, or `None` if nothing is mapped there.
    #[must_use]
    pub fn position(address: u64) -> Option<usize> {
        let mut before = 0;
        for region in &REGIONS {
            if (region.start..region.end()).contains(&address) {
                return Some(before + usize::try_from(address - region.start).ok()?);
            }
            before += region.size;
        }
        None
    }

    /// @brief The address of a byte of [`Memory::as_bytes`].
    ///
    /// @param position Its position.
    ///
    /// @return The address, or `None` if the position is after the end.
    #[must_use]
    pub fn address(position: usize) -> Option<u64> {
        let mut before = 0;
        for region in &REGIONS {
            if position < before + region.size {
                return Some(region.start + (position - before) as u64);
            }
            before += region.size;
        }
        None
    }

    /// @brief Reads bytes, whatever the permissions are.
    ///
    /// @param address Address of the first one.
    ///
    /// @param count How many.
    ///
    /// @return The bytes, or `None` if one of them is not mapped.
    #[must_use]
    pub fn read(&self, address: u64, count: usize) -> Option<Vec<u8>> {
        (0..count as u64)
            .map(|offset| Some(self.0[Self::position(address.wrapping_add(offset))?]))
            .collect()
    }

    /// @brief Writes the bytes that fall in a region, whatever its permissions
    /// are, and ignores the others.
    ///
    /// @param address Address of the first one.
    ///
    /// @param bytes The bytes.
    pub fn write(&mut self, address: u64, bytes: &[u8]) {
        for (offset, byte) in (0..).zip(bytes) {
            if let Some(position) = Self::position(address.wrapping_add(offset)) {
                self.0[position] = *byte;
            }
        }
    }

    /// @brief Lists the bytes that are different in another memory.
    ///
    /// @param other The other one.
    ///
    /// @return Their addresses.
    #[must_use]
    pub fn differences(&self, other: &Self) -> Vec<u64> {
        if self == other {
            return Vec::new();
        }
        let pairs = self.0.iter().zip(&other.0).enumerate();
        pairs
            .filter(|(_, (a, b))| a != b)
            .filter_map(|(position, _)| Self::address(position))
            .collect()
    }
}

impl fmt::Debug for Memory {
    /// @brief Writes how much is not zero, because the contents are too long.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let count = self.0.iter().filter(|byte| **byte != 0).count();
        write!(f, "Memory({count} bytes that are not zero)")
    }
}

/// @brief Everything that an instruction can read or change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MachineState {
    /// @brief The registers.
    pub cpu: CpuState,
    /// @brief The memory. The instruction is in it, at RIP.
    pub memory: Memory,
}

/// @brief What an access to memory wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// @brief To read data.
    Read,
    /// @brief To write data, or to read and write it.
    Write,
    /// @brief To fetch an instruction.
    Fetch,
}

/// @brief An exception of the processor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exception {
    /// @brief #DE.
    DivideError,
    /// @brief #BP, of `int3`. The only one here that is reported after the
    /// instruction and not before it: RIP is the address of the next one.
    Breakpoint,
    /// @brief #XM: a floating-point operation found something that MXCSR does not
    /// mask. The only exception with which something changes: the flags of MXCSR.
    FloatingPoint,
    /// @brief #UD.
    InvalidOpcode,
    /// @brief #SS: an address that is not canonical, in an access that uses the
    /// stack segment.
    StackFault,
    /// @brief #GP.
    GeneralProtection,
    /// @brief #PF.
    PageFault {
        /// @brief The address that the processor reports, the first one that
        /// could not be accessed.
        address: u64,
        /// @brief What the access was, if the implementation can tell.
        access: Option<Access>,
    },
}

/// @brief How a step ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// @brief The instruction, or one iteration of it, was executed.
    Completed,
    /// @brief It was `syscall`, and the kernel would have the control now.
    SystemCall,
    /// @brief It caused an exception.
    Exception(Exception),
    /// @brief The implementation knows that it does not execute this form of the
    /// instruction. It says something about the implementation, so it is counted
    /// apart and compared with nothing.
    Unsupported,
    /// @brief The implementation was not given enough memory of the host.
    Limit,
}

impl End {
    /// @brief Tells whether two implementations say the same.
    ///
    /// @param other The other answer.
    ///
    /// @return Whether they are equal. The kind of access of a page fault
    /// counts only if both know it.
    #[must_use]
    pub fn agrees(self, other: Self) -> bool {
        match (self, other) {
            (
                Self::Exception(Exception::PageFault { address, access }),
                Self::Exception(Exception::PageFault {
                    address: other_address,
                    access: other_access,
                }),
            ) => {
                address == other_address
                    && (access == other_access || access.is_none() || other_access.is_none())
            }
            _ => self == other,
        }
    }

    /// @brief Tells whether the instruction must not have changed anything.
    ///
    /// @return `true` for every exception but [`Exception::Breakpoint`], and for
    /// an instruction that was not executed for another reason.
    #[must_use]
    pub fn is_fault(self) -> bool {
        match self {
            Self::Completed | Self::SystemCall => false,
            Self::Exception(exception) => exception != Exception::Breakpoint,
            Self::Unsupported | Self::Limit => true,
        }
    }
}

/// @brief What an implementation answers about one step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// @brief The state after it.
    pub after: MachineState,
    /// @brief How it ended.
    pub end: End,
}

impl fmt::Display for End {
    /// @brief Writes it as a phrase.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Completed => f.write_str("completed"),
            Self::SystemCall => f.write_str("system call"),
            Self::Unsupported => f.write_str("not supported"),
            Self::Limit => f.write_str("out of memory of the host"),
            Self::Exception(exception) => match exception {
                Exception::DivideError => f.write_str("#DE divide error"),
                Exception::Breakpoint => f.write_str("#BP breakpoint"),
                Exception::FloatingPoint => f.write_str("#XM floating-point exception"),
                Exception::InvalidOpcode => f.write_str("#UD invalid opcode"),
                Exception::StackFault => f.write_str("#SS stack fault"),
                Exception::GeneralProtection => f.write_str("#GP general protection"),
                Exception::PageFault { address, access } => {
                    write!(f, "#PF page fault at {address:#x}")?;
                    match access {
                        Some(Access::Read) => f.write_str(", reading"),
                        Some(Access::Write) => f.write_str(", writing"),
                        Some(Access::Fetch) => f.write_str(", fetching"),
                        None => Ok(()),
                    }
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_and_addresses_are_inverse() {
        for position in 0..Memory::SIZE {
            let address = Memory::address(position).unwrap();
            assert_eq!(Memory::position(address), Some(position));
        }
        assert_eq!(Memory::address(Memory::SIZE), None);
        assert_eq!(Memory::position(layout::CODE - 1), None);
        assert_eq!(Memory::position(layout::CONSTANTS + layout::PAGE), None);
    }

    #[test]
    fn regions_are_pages_that_do_not_overlap() {
        for pair in REGIONS.windows(2) {
            assert!(pair[0].end() <= pair[1].start || pair[1].end() <= pair[0].start);
        }
        for region in REGIONS {
            assert_eq!(region.start % layout::PAGE, 0);
            assert_eq!(region.size as u64 % layout::PAGE, 0);
        }
    }

    #[test]
    fn memory_is_read_and_written_across_regions_that_touch() {
        let mut memory = Memory::zeroed();
        memory.write(layout::CONSTANTS - 1, &[1, 2]);
        assert_eq!(memory.read(layout::CONSTANTS - 1, 2), Some(vec![1, 2]));
        assert_eq!(memory.read(layout::CODE - 1, 2), None);
        // The byte that is not mapped is ignored.
        memory.write(layout::CODE - 1, &[7, 8]);
        assert_eq!(memory.read(layout::CODE, 1), Some(vec![8]));
        assert_eq!(
            memory.differences(&Memory::zeroed()),
            [layout::CODE, layout::CONSTANTS - 1, layout::CONSTANTS]
        );
        assert_eq!(Memory::from_bytes(vec![0]), None);
    }

    #[test]
    fn an_unknown_kind_of_access_agrees_with_any() {
        let fault = |address, access| End::Exception(Exception::PageFault { address, access });
        assert!(fault(1, None).agrees(fault(1, Some(Access::Read))));
        assert!(!fault(1, Some(Access::Write)).agrees(fault(1, Some(Access::Read))));
        assert!(!fault(1, None).agrees(fault(2, None)));
        assert!(!fault(1, None).agrees(End::Completed));
    }
}
