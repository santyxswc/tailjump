/*
 * @file lib.rs
 * @brief The emulator of tailjump as a processor for the differential tests.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The emulator of tailjump as a processor for the differential tests.
//!
//! The regions of the cases are mapped once, over one object. An object is
//! written whatever the permissions of its mappings are, so each case replaces
//! the contents, as `oracle-native` does with the file that its child maps.

use std::fmt::Display;

use difftest::{
    Access, CpuState, End, Exception, HarnessError, MachineState, Memory, Outcome, Processor,
    REGIONS,
};
use tailjump_core::cpu::Cpu;
use tailjump_core::exec::{self, Step, StepError};
use tailjump_core::inst::{Gpr, Segment, Xmm};
use tailjump_core::mem::{
    self, AddressSpace, Backing, Bounds, FaultKind, Limits, ObjectId, Overlap, PageRange, Paging,
    Permissions,
};
use tailjump_decode_iced::IcedDecoder;

/// @brief Name of this processor in the reports.
pub const NAME: &str = "emulator";

/// @brief Creates the emulator.
///
/// @return The processor.
///
/// @retval `Err` The regions cannot be mapped.
pub fn create() -> Result<Box<dyn Processor>, String> {
    let emulated = Emulated::new().map_err(|error| error.to_string())?;
    Ok(Box::new(emulated))
}

/// @brief The emulator with the regions of the cases.
pub struct Emulated {
    /// @brief The registers.
    cpu: Cpu,
    /// @brief The memory.
    space: AddressSpace,
    /// @brief The contents of all the regions, one after another.
    object: ObjectId,
}

/// @brief Says that something failed.
///
/// @param what What was being done.
///
/// @return A function that adds the reason.
fn failed<E: Display>(what: &str) -> impl FnOnce(E) -> HarnessError {
    move |error| HarnessError(format!("{what}: {error}"))
}

impl Emulated {
    /// @brief Maps the regions.
    ///
    /// @return The emulator.
    ///
    /// @retval `Err` The memory of the emulator refused something.
    pub fn new() -> Result<Self, HarnessError> {
        // What a Linux program can map, with the usual minimum address.
        let usable = PageRange::new(0x1_0000, 0x7fff_fffe_f000).map_err(failed("the bounds"))?;
        let bounds = Bounds::new(Paging::FourLevel, usable).map_err(failed("the bounds"))?;
        let limits = Limits {
            pages: 16,
            mapping_size: 1 << 20,
            mappings: 16,
            object_size: Memory::SIZE as u64,
            objects: 1,
        };
        let mut space = AddressSpace::new(bounds, limits);
        let object = space
            .create_object(Memory::zeroed().as_bytes())
            .map_err(failed("the object"))?;
        let mut offset = 0;
        for region in REGIONS {
            let mut permissions = Permissions::READ;
            if region.writable {
                permissions = permissions | Permissions::WRITE;
            }
            if region.executable {
                permissions = permissions | Permissions::EXECUTE;
            }
            let size = region.size as u64;
            let range = PageRange::new(region.start, size).map_err(failed(region.name))?;
            let backing = Backing::Shared { object, offset };
            space
                .map(range, permissions, backing, Overlap::Refuse)
                .map_err(failed(region.name))?;
            offset += size;
        }
        Ok(Self {
            cpu: Cpu::new(),
            space,
            object,
        })
    }

    /// @brief Replaces the registers and the memory.
    ///
    /// @param state The new ones.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err` The memory cannot be written.
    pub fn load(&mut self, state: &MachineState) -> Result<(), HarnessError> {
        self.cpu = to_cpu(&state.cpu);
        self.space
            .write_object(self.object, 0, state.memory.as_bytes())
            .map_err(failed("writing the memory"))
    }

    /// @brief The registers, for whoever asks the engine about the state.
    ///
    /// @return The processor.
    #[must_use]
    pub const fn cpu(&self) -> &Cpu {
        &self.cpu
    }

    /// @brief The memory, for whoever asks the engine about the state.
    ///
    /// @return The address space.
    #[must_use]
    pub const fn space(&self) -> &AddressSpace {
        &self.space
    }

    /// @brief Executes one instruction from the state that the last one left.
    ///
    /// @return The state after it, and how it ended.
    ///
    /// @retval `Err` The memory cannot be read.
    fn advance(&mut self) -> Result<Outcome, HarnessError> {
        let end = match exec::step(&mut self.cpu, &mut self.space, &IcedDecoder) {
            Ok(Step::Finished | Step::Repeating) => End::Completed,
            Ok(Step::Syscall) => End::SystemCall,
            Err(StepError::Exception(exception)) => End::Exception(translate(exception)?),
            Err(StepError::Unsupported { .. }) => End::Unsupported,
            Err(StepError::Limit(_)) => End::Limit,
        };
        Ok(Outcome {
            after: self.state()?,
            end,
        })
    }

    /// @brief The registers and the memory as they are.
    ///
    /// @return The state.
    ///
    /// @retval `Err` The memory cannot be read.
    fn state(&self) -> Result<MachineState, HarnessError> {
        let mut bytes = vec![0; Memory::SIZE];
        self.space
            .read_object(self.object, 0, &mut bytes)
            .map_err(failed("reading the memory"))?;
        let memory = Memory::from_bytes(bytes)
            .ok_or_else(|| HarnessError("the memory has another size".to_owned()))?;
        Ok(MachineState {
            cpu: from_cpu(&self.cpu),
            memory,
        })
    }
}

impl Processor for Emulated {
    /// @brief Short name for the reports.
    ///
    /// @return [`NAME`].
    fn name(&self) -> &'static str {
        NAME
    }

    /// @brief The version.
    ///
    /// @return The version of the workspace, and the decoder.
    fn model(&self) -> String {
        format!("tailjump-core {} with iced-x86", env!("CARGO_PKG_VERSION"))
    }

    /// @brief Executes one instruction.
    ///
    /// @param before The state before it.
    ///
    /// @return The state after it, and how it ended.
    ///
    /// @retval `Err` The memory cannot be written or read.
    fn step(&mut self, before: &MachineState) -> Result<Outcome, HarnessError> {
        self.load(before)?;
        self.advance()
    }

    /// @brief Executes the next instruction of a sequence.
    ///
    /// @param before The state before it. If the last step left it, nothing is
    /// loaded.
    ///
    /// @return The state after it, and how it ended.
    ///
    /// @retval `Err` The memory cannot be written or read.
    fn follow(&mut self, before: &MachineState) -> Result<Outcome, HarnessError> {
        if self.state()? != *before {
            self.load(before)?;
        }
        self.advance()
    }
}

/// @brief Converts the registers of a case.
///
/// @param state The registers.
///
/// @return The processor of the emulator.
fn to_cpu(state: &CpuState) -> Cpu {
    let mut cpu = Cpu::new();
    for (gpr, value) in Gpr::ALL.into_iter().zip(state.gpr) {
        cpu.set_gpr(gpr, value);
    }
    cpu.set_rip(state.rip);
    cpu.set_rflags(state.rflags);
    cpu.set_segment_base(Segment::Fs, state.fs_base);
    cpu.set_segment_base(Segment::Gs, state.gs_base);
    for (number, value) in (0..).zip(state.xmm) {
        if let Some(xmm) = Xmm::new(number) {
            cpu.set_xmm(xmm, value);
        }
    }
    cpu.set_mxcsr(state.mxcsr);
    cpu
}

/// @brief Converts the registers of the emulator.
///
/// @param cpu The processor of the emulator.
///
/// @return The registers of the case.
fn from_cpu(cpu: &Cpu) -> CpuState {
    let mut xmm = [0; 16];
    for (number, value) in (0..).zip(&mut xmm) {
        *value = Xmm::new(number).map_or(0, |xmm| cpu.xmm(xmm));
    }
    CpuState {
        gpr: Gpr::ALL.map(|gpr| cpu.gpr(gpr)),
        rip: cpu.rip(),
        rflags: cpu.rflags(),
        fs_base: cpu.segment_base(Segment::Fs),
        gs_base: cpu.segment_base(Segment::Gs),
        xmm,
        mxcsr: cpu.mxcsr(),
    }
}

/// @brief Converts an exception of the emulator.
///
/// @param exception The exception.
///
/// @return The exception of the harness. The emulator says what the access of a
/// page fault was only if the page is mapped.
///
/// @retval `Err` It is one that did not exist when this was written.
fn translate(exception: exec::Exception) -> Result<Exception, HarnessError> {
    Ok(match exception {
        exec::Exception::DivideError => Exception::DivideError,
        exec::Exception::FloatingPoint => Exception::FloatingPoint,
        exec::Exception::InvalidOpcode => Exception::InvalidOpcode,
        exec::Exception::Breakpoint => Exception::Breakpoint,
        exec::Exception::StackFault { .. } => Exception::StackFault,
        exec::Exception::GeneralProtection(_) => Exception::GeneralProtection,
        exec::Exception::PageFault(fault) => Exception::PageFault {
            address: fault.address,
            access: match fault.kind {
                FaultKind::Protection { access } => Some(match access {
                    mem::Access::Read => Access::Read,
                    mem::Access::Write => Access::Write,
                    mem::Access::Execute => Access::Fetch,
                }),
                _ => None,
            },
        },
        other => return Err(HarnessError(format!("unknown exception: {other}"))),
    })
}
