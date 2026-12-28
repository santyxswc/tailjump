/*
 * @file support.rs
 * @brief What the emulator executes, taken from its code.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief What the emulator executes, taken from its code.

use std::fmt;

use serde::Serialize;
use tailjump_core::cpu::cpuid::{FEATURES, cpuid};
use tailjump_core::inst::Mnemonic;
use tailjump_linux::syscalls::TABLE;

/// @brief The instructions and the system calls that the emulator has.
///
/// It serializes to the schema `tailjump.support/1`, and is displayed as
/// Markdown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Support {
    /// @brief Name and version of the report: `tailjump.support/1`.
    pub schema: &'static str,
    /// @brief The processor that a program sees.
    pub processor: ProcessorSupport,
    /// @brief The instructions, in alphabetical order.
    pub instructions: Vec<InstructionSupport>,
    /// @brief The system calls, by number.
    pub system_calls: Vec<SystemCallSupport>,
}

/// @brief The processor that the emulator says that it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct ProcessorSupport {
    /// @brief Its name, from `cpuid`.
    pub name: String,
    /// @brief The extensions that it announces in leaf 1 of `cpuid`, as Linux
    /// calls them.
    pub features: Vec<&'static str>,
}

/// @brief The names of the bits of EDX in leaf 1 of `cpuid`, those of
/// `/proc/cpuinfo`. A bit without a name is reserved, or is of processors that
/// are not announced.
const FEATURE_NAMES: [&str; 32] = [
    "fpu", "vme", "de", "pse", "tsc", "msr", "pae", "mce", "cx8", "apic", "", "sep", "mtrr", "pge",
    "mca", "cmov", "pat", "pse36", "pn", "clflush", "", "dts", "acpi", "mmx", "fxsr", "sse",
    "sse2", "ss", "ht", "tm", "ia64", "pbe",
];

/// @brief Describes the processor.
///
/// @return The description.
fn processor() -> ProcessorSupport {
    let leaves = [0x8000_0002, 0x8000_0003, 0x8000_0004].map(|leaf| cpuid(leaf, 0));
    let words = leaves.map(|leaf| [leaf.eax, leaf.ebx, leaf.ecx, leaf.edx]);
    let bytes: Vec<u8> = words
        .as_flattened()
        .iter()
        .flat_map(|word| word.to_le_bytes())
        .take_while(|byte| *byte != 0)
        .collect();
    let bits = (0..32).map(|bit| FEATURES & (1 << bit) != 0);
    ProcessorSupport {
        name: String::from_utf8_lossy(&bytes).into_owned(),
        features: FEATURE_NAMES
            .into_iter()
            .zip(bits)
            .filter_map(|(name, set)| set.then_some(name))
            .collect(),
    }
}

/// @brief An instruction that the emulator has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct InstructionSupport {
    /// @brief Its Intel name. A family has one, such as `jcc`.
    pub name: &'static str,
    /// @brief The members of the family, such as `jne`, or the same name.
    pub members: Vec<String>,
}

/// @brief A system call that the emulator has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct SystemCallSupport {
    /// @brief Its number on x86-64.
    pub number: u32,
    /// @brief Its name.
    pub name: &'static str,
    /// @brief What it does here and what it does not.
    pub support: &'static str,
}

/// @brief Lists what the emulator executes.
///
/// The list is made from the tables that the emulator uses, so it cannot say
/// something else.
///
/// @return The processor, the instructions and the system calls.
#[must_use]
pub fn support() -> Support {
    let mut instructions: Vec<_> = Mnemonic::ALL
        .chunk_by(|a, b| a.name() == b.name())
        .filter_map(|family| {
            Some(InstructionSupport {
                name: family.first()?.name(),
                members: family.iter().map(ToString::to_string).collect(),
            })
        })
        .collect();
    instructions.sort_by_key(|instruction| instruction.name);
    let mut system_calls: Vec<_> = TABLE
        .iter()
        .map(|call| SystemCallSupport {
            number: call.number,
            name: call.name(),
            support: call.support,
        })
        .collect();
    system_calls.sort_by_key(|call| call.number);
    Support {
        schema: "tailjump.support/1",
        processor: processor(),
        instructions,
        system_calls,
    }
}

impl fmt::Display for Support {
    /// @brief Writes the processor and the two tables in Markdown.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "# What the emulator executes\n")?;
        writeln!(
            f,
            "`tailjump support` prints this list, which is made from the code of the emulator.\n"
        )?;
        let ProcessorSupport { name, features } = &self.processor;
        writeln!(f, "## Processor\n")?;
        writeln!(
            f,
            "A program sees an {name}, which has: {}.\n",
            features.join(", ")
        )?;
        writeln!(
            f,
            "So there are three kinds of instruction:\n\n\
             1. Those of the table below. They are executed.\n\
             2. Those that this processor does not have, such as AVX, BMI or `rdrand`. They raise \
             #UD, as they would there, and Linux sends `SIGILL`.\n\
             3. Those that it has and the emulator does not, such as x87 and most of the \
             operations with floating-point numbers. The run stops there with exit code 6, because \
             nothing true can be said about what comes later.\n"
        )?;
        writeln!(f, "## Instructions\n")?;
        writeln!(
            f,
            "Integers have 8 to 64 bits, and the vectors of SSE2 have integers too. A \
             floating-point number is alone in its register: `cvtsi2ss`, `divss`, `movss` and \
             `ucomiss` are also `cvtsi2sd`, `divsd`, `movsd` and `ucomisd`, with 64 bits. `movs` \
             and `cmps` are the instructions of strings.\n"
        )?;
        writeln!(f, "| Name | Members |\n| --- | --- |")?;
        for InstructionSupport { name, members } in &self.instructions {
            let members: Vec<_> = members.iter().map(|name| format!("`{name}`")).collect();
            writeln!(f, "| `{name}` | {} |", members.join(", "))?;
        }
        writeln!(f, "\n## System calls\n")?;
        writeln!(
            f,
            "Any other one returns `ENOSYS` and is in the report, or ends the run with \
             `--strict-syscalls`.\n"
        )?;
        writeln!(f, "| Number | Name | What it does |\n| ---: | --- | --- |")?;
        for call in &self.system_calls {
            writeln!(
                f,
                "| {} | `{}` | {} |",
                call.number, call.name, call.support
            )?;
        }
        Ok(())
    }
}
