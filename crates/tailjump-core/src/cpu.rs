/*
 * @file cpu.rs
 * @brief The state of the processor that a program sees.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The state of the processor that a program sees.
//!
//! [`Cpu`] has the general-purpose registers, the instruction pointer, the
//! flags, the bases of FS and GS, the vector registers of SSE and the counter
//! that `rdtsc` reads. The registers of x87 are not here. [`cpuid`] says which
//! processor it is.
//!
//! ```
//! use tailjump_core::cpu::{Cpu, Flags};
//! use tailjump_core::inst::{Gpr, Reg, Width};
//!
//! let mut cpu = Cpu::new();
//! cpu.set_gpr(Gpr::Rax, u64::MAX);
//!
//! // A write of 16 bits keeps the others, and one of 32 bits clears them.
//! cpu.write(Reg::new(Gpr::Rax, Width::W16), 0);
//! assert_eq!(cpu.gpr(Gpr::Rax), 0xffff_ffff_ffff_0000);
//! cpu.write(Reg::new(Gpr::Rax, Width::W32), 1);
//! assert_eq!(cpu.gpr(Gpr::Rax), 1);
//!
//! cpu.set_flags(Flags::CF | Flags::ZF);
//! assert_eq!(cpu.rflags(), 0x243);
//! ```

pub mod cpuid;
mod flags;

pub use flags::Flags;

use crate::inst::{Gpr, Reg, RegPart, Segment, Width, Xmm};

/// @brief The registers of one thread in 64-bit mode.
///
/// Every register can hold any value. An address that is not canonical in RIP
/// or in RSP is a fault when it is used, and not when it is written.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Cpu {
    /// @brief The general-purpose registers, in the order of the encoding.
    gprs: [u64; 16],
    /// @brief Address of the next instruction.
    rip: u64,
    /// @brief The flags that an instruction can change.
    flags: Flags,
    /// @brief Base of the segment FS.
    fs_base: u64,
    /// @brief Base of the segment GS.
    gs_base: u64,
    /// @brief The vector registers. The first byte in memory is the lowest one.
    xmms: [u128; 16],
    /// @brief Control and status of the floating-point operations of SSE.
    mxcsr: u32,
    /// @brief The time-stamp counter.
    time_stamp: u64,
}

impl Cpu {
    /// @brief Bits of RFLAGS that a program always sees set: bit 1, which is
    /// reserved, and IF, because the interrupts of the machine are enabled.
    pub const FIXED_FLAGS: u64 = 0x202;

    /// @brief MXCSR as a program finds it when it starts: every exception is
    /// masked, and results are rounded to the nearest.
    pub const INITIAL_MXCSR: u32 = 0x1f80;

    /// @brief A processor with every register at zero, except MXCSR, and every
    /// flag clear.
    ///
    /// @return The state.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            gprs: [0; 16],
            rip: 0,
            flags: Flags::NONE,
            fs_base: 0,
            gs_base: 0,
            xmms: [0; 16],
            mxcsr: Self::INITIAL_MXCSR,
            time_stamp: 0,
        }
    }

    /// @brief Reads a whole general-purpose register.
    ///
    /// @param gpr The register.
    ///
    /// @return Its 64 bits.
    #[must_use]
    pub fn gpr(&self, gpr: Gpr) -> u64 {
        // The number of a register is always inside the array.
        self.gprs
            .get(usize::from(gpr.number()))
            .copied()
            .unwrap_or_default()
    }

    /// @brief Writes a whole general-purpose register.
    ///
    /// @param gpr The register.
    ///
    /// @param value Its 64 bits.
    pub fn set_gpr(&mut self, gpr: Gpr, value: u64) {
        if let Some(slot) = self.gprs.get_mut(usize::from(gpr.number())) {
            *slot = value;
        }
    }

    /// @brief Reads a register operand.
    ///
    /// @param reg The register and the part of it.
    ///
    /// @return The value of the part, with zeros above it.
    #[inline]
    #[must_use]
    pub fn read(&self, reg: Reg) -> u64 {
        let whole = self.gpr(reg.gpr());
        match reg.part() {
            RegPart::Low(width) => whole & width.mask(),
            RegPart::HighByte => (whole >> 8) & Width::W8.mask(),
        }
    }

    /// @brief Writes a register operand as an instruction does.
    ///
    /// A write of 32 bits clears the upper half of the register. One of 8 or 16
    /// bits keeps everything else.
    ///
    /// @param reg The register and the part of it.
    ///
    /// @param value The value. The bits that do not fit are dropped.
    #[inline]
    pub fn write(&mut self, reg: Reg, value: u64) {
        let whole = self.gpr(reg.gpr());
        let replaced = match reg.part() {
            RegPart::Low(Width::W32 | Width::W64) => value & reg.width().mask(),
            RegPart::Low(width) => (whole & !width.mask()) | (value & width.mask()),
            RegPart::HighByte => (whole & !0xff00) | ((value & 0xff) << 8),
        };
        self.set_gpr(reg.gpr(), replaced);
    }

    /// @brief The instruction pointer.
    ///
    /// @return Address of the next instruction.
    #[must_use]
    pub const fn rip(&self) -> u64 {
        self.rip
    }

    /// @brief Moves the instruction pointer.
    ///
    /// @param address Address of the next instruction.
    pub const fn set_rip(&mut self, address: u64) {
        self.rip = address;
    }

    /// @brief The flags that instructions change.
    ///
    /// @return The ones that are set.
    #[must_use]
    pub const fn flags(&self) -> Flags {
        self.flags
    }

    /// @brief Replaces the flags that instructions change.
    ///
    /// @param flags The ones to set. The others are cleared.
    pub const fn set_flags(&mut self, flags: Flags) {
        self.flags = flags;
    }

    /// @brief RFLAGS as the program sees it.
    ///
    /// @return The flags with [`Cpu::FIXED_FLAGS`].
    #[must_use]
    pub const fn rflags(&self) -> u64 {
        self.flags.bits() | Self::FIXED_FLAGS
    }

    /// @brief Takes the flags from a value of RFLAGS.
    ///
    /// @param value The value. The bits that are not in [`Flags::ALL`] are
    /// ignored.
    pub const fn set_rflags(&mut self, value: u64) {
        self.flags = Flags::from_bits(value);
    }

    /// @brief The base address of a segment.
    ///
    /// @param segment The segment.
    ///
    /// @return The address.
    #[must_use]
    pub const fn segment_base(&self, segment: Segment) -> u64 {
        match segment {
            Segment::Fs => self.fs_base,
            Segment::Gs => self.gs_base,
        }
    }

    /// @brief Changes the base address of a segment.
    ///
    /// @param segment The segment.
    ///
    /// @param base The address.
    pub const fn set_segment_base(&mut self, segment: Segment, base: u64) {
        match segment {
            Segment::Fs => self.fs_base = base,
            Segment::Gs => self.gs_base = base,
        }
    }

    /// @brief Reads a vector register.
    ///
    /// @param xmm The register.
    ///
    /// @return Its 128 bits.
    #[must_use]
    pub fn xmm(&self, xmm: Xmm) -> u128 {
        // The number of a register is always inside the array.
        self.xmms
            .get(usize::from(xmm.number()))
            .copied()
            .unwrap_or_default()
    }

    /// @brief Writes a vector register.
    ///
    /// @param xmm The register.
    ///
    /// @param value Its 128 bits.
    pub fn set_xmm(&mut self, xmm: Xmm, value: u128) {
        if let Some(slot) = self.xmms.get_mut(usize::from(xmm.number())) {
            *slot = value;
        }
    }

    /// @brief The register MXCSR: how the floating-point operations of SSE round,
    /// which of their exceptions stop the program, and which ones happened.
    ///
    /// The operations read all of it, and only add exceptions. No instruction
    /// that the engine executes loads another value, so in a program the rest is
    /// always that of [`Cpu::INITIAL_MXCSR`]. The bit 6 turns denormal operands
    /// into zeros, as in every processor with 64 bits.
    ///
    /// @return Its value.
    #[must_use]
    pub const fn mxcsr(&self) -> u32 {
        self.mxcsr
    }

    /// @brief Replaces MXCSR.
    ///
    /// @param value Its value. It is not checked.
    pub const fn set_mxcsr(&mut self, value: u32) {
        self.mxcsr = value;
    }

    /// @brief The time-stamp counter, which is what `rdtsc` gives.
    ///
    /// It has nothing to do with the clock of the host. It goes up by one with
    /// each instruction that is executed, and with each iteration of a repeated
    /// one, so the same program always sees the same times.
    ///
    /// @return Its value.
    #[must_use]
    pub const fn time_stamp(&self) -> u64 {
        self.time_stamp
    }

    /// @brief Changes the time-stamp counter: where it starts, or time that goes
    /// by without executing anything.
    ///
    /// @param value Its value.
    pub const fn set_time_stamp(&mut self, value: u64) {
        self.time_stamp = value;
    }
}

impl Default for Cpu {
    /// @brief The same as [`Cpu::new`].
    ///
    /// @return The state.
    fn default() -> Self {
        Self::new()
    }
}
