/*
 * @file machine.rs
 * @brief Drives Unicorn one instruction at a time.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Drives Unicorn one instruction at a time.

use difftest::{
    CpuState, End, Exception, HarnessError, MachineState, Memory, Outcome, Processor, Subject,
    layout,
};
use unicorn_engine::{Arch, Context, Mode, Prot, RegisterX86, Unicorn, X86Insn, uc_error};

use crate::{NAME, tables};

/// @brief The version of Unicorn. Asking the library needs unsafe code, so a test
/// compares it with the lock file.
const VERSION: &str = "2.1.5";

/// @brief Where the emulation should stop. The number of instructions is what
/// stops it, and 0 is the only address that Unicorn does not look up when it
/// ends. With any other one that is not mapped it would remember a page fault.
const NOWHERE: u64 = 0;

/// @brief The trap flag. With it the emulated processor translates a single
/// instruction and causes a debug exception after it. Without it Unicorn also
/// translates the ones that follow, and an exception for those hides the one
/// under test.
const TRAP_FLAG: u64 = 1 << 8;

/// @brief The general registers, in the order of [`difftest::REGISTER_NAMES`].
const REGISTERS: [RegisterX86; 16] = [
    RegisterX86::RAX,
    RegisterX86::RCX,
    RegisterX86::RDX,
    RegisterX86::RBX,
    RegisterX86::RSP,
    RegisterX86::RBP,
    RegisterX86::RSI,
    RegisterX86::RDI,
    RegisterX86::R8,
    RegisterX86::R9,
    RegisterX86::R10,
    RegisterX86::R11,
    RegisterX86::R12,
    RegisterX86::R13,
    RegisterX86::R14,
    RegisterX86::R15,
];

/// @brief The vector registers, in order.
const VECTORS: [RegisterX86; 16] = [
    RegisterX86::XMM0,
    RegisterX86::XMM1,
    RegisterX86::XMM2,
    RegisterX86::XMM3,
    RegisterX86::XMM4,
    RegisterX86::XMM5,
    RegisterX86::XMM6,
    RegisterX86::XMM7,
    RegisterX86::XMM8,
    RegisterX86::XMM9,
    RegisterX86::XMM10,
    RegisterX86::XMM11,
    RegisterX86::XMM12,
    RegisterX86::XMM13,
    RegisterX86::XMM14,
    RegisterX86::XMM15,
];

/// @brief What the callbacks noticed during a step.
#[derive(Debug, Clone, Copy, Default)]
struct Events {
    /// @brief Vector of the first exception.
    exception: Option<u32>,
    /// @brief Whether `syscall` was executed.
    system_call: bool,
}

/// @brief The emulator, in user mode and with the regions mapped.
pub struct Machine {
    /// @brief The emulator.
    engine: Unicorn<'static, Events>,
    /// @brief The registers right after the switch to user mode.
    clean: Context,
}

/// @brief Says that Unicorn refused something.
///
/// @param what What was being done.
///
/// @return A function that adds the reason.
fn failed(what: &str) -> impl FnOnce(uc_error) -> HarnessError {
    move |error| HarnessError(format!("{what}: {error:?}"))
}

/// @brief Tells whether an instruction would end this process.
///
/// `idiv` of 16 or 32 bits is a division of the host in Unicorn. The lowest
/// dividend by -1 has no result there either, and the host receives a SIGFPE
/// instead of the emulated program (`helper_idivl_EAX` in
/// `qemu/target/i386/int_helper.c`).
///
/// @param before The state before the instruction.
///
/// @return Whether it is one of those with that dividend, whatever the divisor
/// is, because Unicorn can read another one.
fn ends_the_host(before: &MachineState) -> bool {
    let mut lengths = (1..=15).rev();
    let code = lengths.find_map(|length| before.memory.read(before.cpu.rip, length));
    let Some(subject) = code.and_then(|code| Subject::new(&code, before)) else {
        return false;
    };
    let bits = subject.width();
    let lowest = |value: u64, sign: u64| value & (u64::MAX >> (64 - bits)) == sign;
    subject.operation == "idiv"
        && matches!(bits, 16 | 32)
        && lowest(before.cpu.gpr[0], 0)
        && lowest(before.cpu.gpr[2], 1 << (bits - 1))
}

impl Machine {
    /// @brief Creates the emulator and takes it to user mode.
    ///
    /// @return The emulator.
    ///
    /// @retval `Err` Unicorn refused something.
    pub fn new() -> Result<Self, HarnessError> {
        let mut engine = Unicorn::new_with_data(Arch::X86, Mode::MODE_64, Events::default())
            .map_err(failed("uc_open"))?;
        engine
            .mem_map(tables::CONTENTS, tables::SIZE, Prot::ALL)
            .map_err(failed("uc_mem_map"))?;
        engine
            .mem_write(tables::CONTENTS, &tables::physical_memory())
            .map_err(failed("uc_mem_write"))?;
        engine
            .emu_start(tables::KERNEL, NOWHERE, 0, tables::KERNEL_INSTRUCTIONS)
            .map_err(failed("switching to user mode"))?;
        // After an exception Unicorn would execute the instruction again.
        engine
            .add_intr_hook(|engine, vector| {
                engine.get_data_mut().exception.get_or_insert(vector);
                // It cannot fail while the emulator is running.
                let _ = engine.emu_stop();
            })
            .map_err(failed("adding a hook"))?;
        engine
            .add_insn_sys_hook(X86Insn::SYSCALL, 1, 0, |engine| {
                engine.get_data_mut().system_call = true;
                let _ = engine.emu_stop();
            })
            .map_err(failed("adding a hook"))?;
        let clean = engine.context_init().map_err(failed("uc_context_save"))?;
        Ok(Self { engine, clean })
    }

    /// @brief Writes a register.
    ///
    /// @param register The register.
    ///
    /// @param value The value.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err` Unicorn refused.
    fn write(&mut self, register: RegisterX86, value: u64) -> Result<(), HarnessError> {
        self.engine
            .reg_write(register, value)
            .map_err(failed("uc_reg_write"))
    }

    /// @brief Reads a register.
    ///
    /// @param register The register.
    ///
    /// @return The value.
    ///
    /// @retval `Err` Unicorn refused.
    fn read(&self, register: RegisterX86) -> Result<u64, HarnessError> {
        self.engine
            .reg_read(register)
            .map_err(failed("uc_reg_read"))
    }

    /// @brief Reads all the registers of a case.
    ///
    /// @return The registers.
    ///
    /// @retval `Err` Unicorn refused.
    fn registers(&self) -> Result<CpuState, HarnessError> {
        let mut gpr = [0; 16];
        for (value, register) in gpr.iter_mut().zip(REGISTERS) {
            *value = self.read(register)?;
        }
        let mut xmm = [0; 16];
        for (value, register) in xmm.iter_mut().zip(VECTORS) {
            let bytes = self
                .engine
                .reg_read_long(register)
                .map_err(failed("uc_reg_read"))?;
            let bytes = <[u8; 16]>::try_from(&*bytes)
                .map_err(|_| HarnessError("a vector register has another size".to_owned()))?;
            *value = u128::from_le_bytes(bytes);
        }
        let mxcsr = self.read(RegisterX86::MXCSR)?;
        Ok(CpuState {
            gpr,
            rip: self.read(RegisterX86::RIP)?,
            rflags: self.read(RegisterX86::RFLAGS)? & !TRAP_FLAG,
            fs_base: self.read(RegisterX86::FS_BASE)?,
            gs_base: self.read(RegisterX86::GS_BASE)?,
            xmm,
            mxcsr: u32::try_from(mxcsr)
                .map_err(|_| HarnessError(format!("MXCSR is {mxcsr:#x}")))?,
        })
    }

    /// @brief Names the exception that the callback saw.
    ///
    /// @param vector Its number.
    ///
    /// @return The exception. Unicorn does not say what the access of a page
    /// fault was.
    ///
    /// @retval `Err` It is one that no instruction under test causes.
    fn exception(&self, vector: u32) -> Result<Exception, HarnessError> {
        Ok(match vector {
            0 => Exception::DivideError,
            3 => Exception::Breakpoint,
            12 => Exception::StackFault,
            13 => Exception::GeneralProtection,
            14 => Exception::PageFault {
                address: self.read(RegisterX86::CR2)?,
                access: None,
            },
            _ => return Err(HarnessError(format!("exception {vector} is not expected"))),
        })
    }
}

impl Processor for Machine {
    /// @brief Short name for the reports.
    ///
    /// @return [`NAME`].
    fn name(&self) -> &'static str {
        NAME
    }

    /// @brief The version of Unicorn.
    ///
    /// @return The version.
    fn model(&self) -> String {
        format!("Unicorn {VERSION}, its default x86-64 processor")
    }

    /// @brief Executes one instruction.
    ///
    /// @param before The state before it.
    ///
    /// @return The state after it, and how it ended.
    ///
    /// @retval `Err` Unicorn refused something.
    fn step(&mut self, before: &MachineState) -> Result<Outcome, HarnessError> {
        if ends_the_host(before) {
            return Ok(Outcome {
                after: before.clone(),
                end: End::Unsupported,
            });
        }
        self.engine
            .mem_write(tables::CONTENTS, before.memory.as_bytes())
            .map_err(failed("uc_mem_write"))?;
        // Writing the memory from outside does not discard what was translated.
        self.engine
            .ctl_remove_cache(layout::CODE, layout::CODE + layout::PAGE)
            .map_err(failed("uc_ctl_remove_cache"))?;
        // It remembers the last exception, because nobody handled it, and would
        // turn the next one into a double fault.
        self.engine
            .context_restore(&self.clean)
            .map_err(failed("uc_context_restore"))?;
        for (register, value) in REGISTERS.into_iter().zip(before.cpu.gpr) {
            self.write(register, value)?;
        }
        for (register, value) in VECTORS.into_iter().zip(before.cpu.xmm) {
            self.engine
                .reg_write_long(register, &value.to_le_bytes())
                .map_err(failed("uc_reg_write"))?;
        }
        self.write(RegisterX86::MXCSR, before.cpu.mxcsr.into())?;
        self.write(RegisterX86::RFLAGS, before.cpu.rflags | TRAP_FLAG)?;
        self.write(RegisterX86::FS_BASE, before.cpu.fs_base)?;
        self.write(RegisterX86::GS_BASE, before.cpu.gs_base)?;

        *self.engine.get_data_mut() = Events::default();
        let result = self.engine.emu_start(before.cpu.rip, NOWHERE, 0, 1);
        let events = *self.engine.get_data();

        let mut cpu = self.registers()?;
        let end = match (result, events.exception) {
            _ if events.system_call => {
                // Unicorn calls the hook instead of doing what the instruction
                // does, so this is not an independent opinion.
                cpu.gpr[1] = cpu.rip;
                cpu.gpr[11] = cpu.rflags;
                End::SystemCall
            }
            (Err(uc_error::INSN_INVALID), _) => End::Exception(Exception::InvalidOpcode),
            (Err(error), _) => return Err(failed("uc_emu_start")(error)),
            // A `nop` with F3 is a `pause`, which ends without the debug
            // exception. Unicorn goes on to the next instruction, which may not
            // be there. Except for `int3`, an exception never moves RIP.
            (Ok(()), None | Some(13 | 14)) if cpu.rip != before.cpu.rip => End::Completed,
            (Ok(()), Some(1)) => End::Completed,
            (Ok(()), Some(vector)) => End::Exception(self.exception(vector)?),
            (Ok(()), None) => {
                return Err(HarnessError("there was no debug exception".to_owned()));
            }
        };
        let mut memory = vec![0; Memory::SIZE];
        self.engine
            .mem_read(tables::CONTENTS, &mut memory)
            .map_err(failed("uc_mem_read"))?;
        Ok(Outcome {
            after: MachineState {
                cpu,
                memory: Memory::from_bytes(memory)
                    .ok_or_else(|| HarnessError("the memory has another size".to_owned()))?,
            },
            end,
        })
    }
}

#[cfg(test)]
mod tests {
    use difftest::Case;

    use super::{VERSION, ends_the_host};

    #[test]
    fn the_version_is_the_one_of_the_lock_file() {
        let lock = include_str!("../../../Cargo.lock");
        let entry = format!("name = \"unicorn-engine-sys\"\nversion = \"{VERSION}\"\n");
        assert!(lock.contains(&entry));
    }

    #[test]
    fn a_division_that_the_host_cannot_do_is_not_given_to_unicorn() {
        for (text, ends) in [
            ("code f7 f9\nrdx 0x80000000\nrcx 0xffffffff", true),
            ("code 66 f7 f9\nrdx 0x8000\nrcx 0xffff", true),
            ("code f7 f9\nrdx 0x80000000\nrax 0x1", false),
            ("code f7 f1\nrdx 0x80000000", false),
            ("code 48 f7 f9\nrdx 0x8000000000000000", false),
            ("code 90", false),
        ] {
            let before = text.parse::<Case>().unwrap().machine();
            assert_eq!(ends_the_host(&before), ends, "{text}");
        }
    }
}
