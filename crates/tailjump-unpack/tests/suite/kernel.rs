/*
 * @file kernel.rs
 * @brief A small system for the tests.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief A small system for the tests.

use std::ops::ControlFlow;

use tailjump_core::cpu::Cpu;
use tailjump_core::exec::Exception;
use tailjump_core::inst::Gpr;
use tailjump_core::mem::{
    AddressSpace, Backing, ObjectId, Overlap, PAGE_SIZE, PageRange, PageSpan, PageVersion,
    Permissions,
};
use tailjump_unpack::{Effects, System};

/// @brief Ends the program.
pub const EXIT: u32 = 0;
/// @brief Maps RSI bytes at RDI, readable, writable and executable.
pub const MAP: u32 = 1;
/// @brief Unmaps RSI bytes at RDI.
pub const UNMAP: u32 = 2;
/// @brief Leaves RSI bytes at RDI without permission to write.
pub const SEAL: u32 = 3;
/// @brief Copies [`FILE`] to RDI, as `read` does.
pub const READ: u32 = 4;
/// @brief Maps the page of an object in memory at RDI, shared.
pub const SHARE: u32 = 5;
/// @brief Writes [`FILE`] in that object, as `write` does.
pub const STORE: u32 = 6;
/// @brief Maps a page that starts with [`FILE`] at RDI, private.
pub const OPEN: u32 = 7;

/// @brief The content of the only file: `xor edi, edi`, `xor eax, eax` and
/// `syscall`, which ends the program.
pub const FILE: [u8; 6] = [0x31, 0xff, 0x31, 0xc0, 0x0f, 0x05];

/// @brief The system.
#[derive(Debug, Clone, Default)]
pub struct Kernel {
    /// @brief The object of [`SHARE`], once it exists.
    shared: Option<ObjectId>,
    /// @brief How many calls were made.
    pub calls: u32,
    /// @brief Where a dynamic linker starts, if there is one.
    pub linker: Option<u64>,
    /// @brief Where somebody waits for the program, if there is one.
    pub caller: Option<u64>,
}

impl Kernel {
    /// @brief Gives the object of [`SHARE`].
    ///
    /// @param space The memory.
    ///
    /// @return The object, or `None` if there is no room.
    fn shared(&mut self, space: &mut AddressSpace) -> Option<ObjectId> {
        if self.shared.is_none() {
            self.shared = space.create_object(&[0; 4096]).ok();
        }
        self.shared
    }

    /// @brief Does what a call asks for.
    ///
    /// @param call Its number.
    ///
    /// @param at The range that the registers give.
    ///
    /// @param space The memory.
    ///
    /// @param\[out\] effects Receives what it wrote.
    ///
    /// @return `None` if it cannot be done.
    fn perform(
        &mut self,
        call: u32,
        at: PageRange,
        space: &mut AddressSpace,
        effects: &mut Effects,
    ) -> Option<()> {
        let code = Permissions::READ | Permissions::EXECUTE;
        let all = code | Permissions::WRITE;
        let page = PageRange::new(at.start(), PAGE_SIZE).ok()?;
        match call {
            MAP => space
                .map(at, all, Backing::Anonymous, Overlap::Replace)
                .ok(),
            UNMAP => space.unmap(at).ok(),
            SEAL => space.protect(at, code).ok(),
            READ => {
                let mut address = at.start();
                space
                    .write_with(at.start(), &FILE, |span| {
                        effects.wrote(Some(address), span);
                        address += span.length as u64;
                    })
                    .ok()
            }
            SHARE => {
                let object = self.shared(space)?;
                let backing = Backing::Shared { object, offset: 0 };
                space.map(page, all, backing, Overlap::Replace).ok()
            }
            STORE => {
                let object = self.shared(space)?;
                space.write_object(object, 0, &FILE).ok()?;
                let page = tailjump_core::mem::PageId::Object { object, index: 0 };
                let span = PageSpan {
                    version: PageVersion {
                        page,
                        generation: 0,
                    },
                    offset: 0,
                    length: FILE.len(),
                    copied_from: None,
                };
                effects.wrote(None, span);
                Some(())
            }
            OPEN => {
                let object = space.create_object(&FILE).ok()?;
                let backing = Backing::Private { object, offset: 0 };
                space.map(page, code, backing, Overlap::Replace).ok()?;
                effects.mapped(object);
                space.release_object(object).ok()
            }
            _ => None,
        }
    }
}

impl System for Kernel {
    type End = u64;

    /// @brief Answers a system call.
    ///
    /// @param cpu The registers.
    ///
    /// @param space The memory.
    ///
    /// @param\[out\] effects Receives what it wrote.
    ///
    /// @return Whether the program continues. It ends with the value of RDI, or
    /// with [`u64::MAX`] if it asks for something that cannot be done.
    fn call(
        &mut self,
        cpu: &mut Cpu,
        space: &mut AddressSpace,
        effects: &mut Effects,
    ) -> ControlFlow<u64> {
        self.calls += 1;
        let call = u32::try_from(cpu.gpr(Gpr::Rax)).unwrap_or(u32::MAX);
        let (start, size) = (cpu.gpr(Gpr::Rdi), cpu.gpr(Gpr::Rsi));
        if call == EXIT {
            return ControlFlow::Break(start);
        }
        let done = PageRange::covering(start, size.clamp(1, 1 << 30))
            .ok()
            .and_then(|range| self.perform(call, range, space, effects));
        if done.is_some() {
            ControlFlow::Continue(())
        } else {
            ControlFlow::Break(u64::MAX)
        }
    }

    /// @brief Tells whether the dynamic linker starts.
    ///
    /// @param cpu The registers.
    ///
    /// @param _space Not used.
    ///
    /// @return Whether RIP is there.
    fn is_hand_off(&self, cpu: &Cpu, _space: &AddressSpace) -> bool {
        self.linker == Some(cpu.rip())
    }

    /// @brief Tells whether the program returned to who called it.
    ///
    /// @param _exception Not used.
    ///
    /// @param cpu The registers.
    ///
    /// @return RIP, if it is there.
    fn end_of(&self, _exception: &Exception, cpu: &Cpu) -> Option<u64> {
        self.caller.filter(|caller| *caller == cpu.rip())
    }
}
