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
    /// @brief The instructions, in alphabetical order.
    pub instructions: Vec<InstructionSupport>,
    /// @brief The system calls, by number.
    pub system_calls: Vec<SystemCallSupport>,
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
/// @return The instructions and the system calls.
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
        instructions,
        system_calls,
    }
}

impl fmt::Display for Support {
    /// @brief Writes the two tables in Markdown.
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
        writeln!(f, "## Instructions\n")?;
        writeln!(
            f,
            "They are the integer forms with registers of 8 to 64 bits. A form with vector \
             registers, such as the `movsd` that copies a floating-point number, is another \
             instruction. A program that reaches an instruction that is not here stops there.\n"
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
