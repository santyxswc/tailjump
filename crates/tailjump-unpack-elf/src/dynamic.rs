/*
 * @file dynamic.rs
 * @brief Recognizes a dynamic program that is ready for its dynamic linker.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

//! @brief Recognizes a dynamic program that is ready for its dynamic linker.

use alloc::vec;
use alloc::vec::Vec;

use tailjump_core::cpu::Cpu;
use tailjump_core::inst::Gpr;
use tailjump_core::mem::AddressSpace;
use tailjump_elf::SegmentKind;

use crate::image::Image;
use crate::memory::Memory;
use crate::stack::{AT_BASE, AT_ENTRY, AT_PHDR, StartStack};

/// @brief Longest path of a dynamic linker that Linux accepts, with its NUL.
const LONGEST_PATH: u64 = 4096;

/// @brief A dynamic program in memory, when its dynamic linker is about to
/// start.
///
/// Linux gives the same to a dynamic linker, and a packer has to do what Linux
/// does: the program is mapped, and the auxiliary vector says where it is and
/// where it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DynamicStart {
    /// @brief Address where the program starts. `AT_ENTRY` and the ELF header in
    /// memory agree on it.
    pub entry: u64,
    /// @brief What was added to the addresses of the file of the program.
    pub bias: u64,
    /// @brief The path in its `PT_INTERP`, without the NUL.
    pub interpreter: Vec<u8>,
    /// @brief `AT_BASE`, where the dynamic linker is, if the vector has it.
    pub linker_base: Option<u64>,
}

impl DynamicStart {
    /// @brief Looks at a program.
    ///
    /// It does not look at where RIP is. Whoever calls it has to know that a
    /// dynamic linker starts there.
    ///
    /// @param cpu The registers.
    ///
    /// @param space The memory.
    ///
    /// @return What it is, or `None` if the stack is not the one of a program
    /// that starts, if there is no ELF header where `AT_PHDR` says, if its entry
    /// point is not `AT_ENTRY`, or if it asks for no dynamic linker.
    #[must_use]
    pub fn read(cpu: &Cpu, space: &AddressSpace) -> Option<Self> {
        let stack = StartStack::read(space, cpu.gpr(Gpr::Rsp))?;
        let image = Image::read(space, stack.value(AT_PHDR)? & !0xfff)?;
        let entry = image.entry();
        if stack.value(AT_ENTRY) != Some(entry) {
            return None;
        }
        let path = image
            .segments
            .iter()
            .find(|segment| segment.kind() == SegmentKind::Interp)?;
        if !(2..=LONGEST_PATH).contains(&path.p_filesz) {
            return None;
        }
        let mut interpreter = vec![0; usize::try_from(path.p_filesz).ok()?];
        let address = path.p_vaddr.wrapping_add(image.bias);
        Memory::read(space, address, &mut interpreter)?;
        let length = interpreter.iter().position(|byte| *byte == 0)?;
        interpreter.truncate(length);
        Some(Self {
            entry,
            bias: image.bias,
            interpreter,
            linker_base: stack.value(AT_BASE),
        })
    }
}
