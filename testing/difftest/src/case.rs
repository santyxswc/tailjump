/*
 * @file case.rs
 * @brief One case: how to build the state before an instruction, and its text form.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief One case: how to build the state before an instruction, and its text
//! form.

use std::fmt;
use std::str::FromStr;

use crate::random::mix;
use crate::{
    CpuState, FLAGS_ALWAYS_SET, Flag, INITIAL_MXCSR, MachineState, Memory, REGISTER_NAMES, layout,
};

/// @brief Bytes that are placed in the memory of a case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Patch {
    /// @brief Address of the first one.
    pub address: u64,
    /// @brief The bytes.
    pub bytes: Vec<u8>,
}

/// @brief A recipe for a [`MachineState`], short enough to be read and written
/// by hand.
///
/// The text form has one setting per line, and what is left out is zero, except
/// MXCSR, which is 0x1f80:
///
/// ```
/// use difftest::Case;
///
/// let text = "
///     ## Anything after a hash is a comment.
///     code 48 01 03
///     rip 0x10000000
///     rax 0x1
///     rbx 0x20000000
///     rflags 0x202
///     xmm3 0xffeeddccbbaa99887766554433221100
///     memory 0x20000000 ff ff ff ff
/// ";
/// let case: Case = text.parse()?;
/// assert_eq!(case.code, [0x48, 0x01, 0x03]);
/// assert_eq!(case.to_string().parse(), Ok(case));
/// # Ok::<(), String>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case {
    /// @brief The registers.
    pub cpu: CpuState,
    /// @brief The bytes of the instruction, which are placed at RIP.
    pub code: Vec<u8>,
    /// @brief Seed of the bytes that fill the memory, or 0 for zeros. The rest
    /// of the code page is always full of `int3`.
    pub fill: u64,
    /// @brief What is placed over the filling, in this order.
    pub patches: Vec<Patch>,
}

/// @brief `int3`.
const INT3: u8 = 0xcc;

impl Case {
    /// @brief Builds the state.
    ///
    /// @return The state before the instruction.
    #[must_use]
    pub fn machine(&self) -> MachineState {
        let mut memory = Memory::zeroed();
        if self.fill != 0 {
            memory.fill(|index| mix(self.fill.wrapping_add(index)));
        }
        memory.write(layout::CODE, &[INT3; layout::PAGE_SIZE]);
        for patch in &self.patches {
            memory.write(patch.address, &patch.bytes);
        }
        memory.write(self.cpu.rip, &self.code);
        MachineState {
            cpu: self.cpu.clone(),
            memory,
        }
    }
}

/// @brief Writes bytes in hexadecimal, separated by spaces.
///
/// @param bytes The bytes.
///
/// @return The text.
pub fn hexadecimal(bytes: &[u8]) -> String {
    let bytes: Vec<String> = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    bytes.join(" ")
}

impl fmt::Display for Case {
    /// @brief Writes the text form.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "code {}", hexadecimal(&self.code))?;
        writeln!(f, "rip {:#x}", self.cpu.rip)?;
        writeln!(f, "rflags {:#x}", self.cpu.rflags)?;
        let registers = REGISTER_NAMES.iter().zip(self.cpu.gpr);
        let others = [
            ("fs_base", self.cpu.fs_base),
            ("gs_base", self.cpu.gs_base),
            ("fill", self.fill),
        ];
        for (name, value) in registers.map(|(name, value)| (*name, value)).chain(others) {
            if value != 0 {
                writeln!(f, "{name} {value:#x}")?;
            }
        }
        for (number, value) in self.cpu.xmm.iter().enumerate() {
            if *value != 0 {
                writeln!(f, "xmm{number} {value:#x}")?;
            }
        }
        if self.cpu.mxcsr != INITIAL_MXCSR {
            writeln!(f, "mxcsr {:#x}", self.cpu.mxcsr)?;
        }
        for patch in &self.patches {
            writeln!(
                f,
                "memory {:#x} {}",
                patch.address,
                hexadecimal(&patch.bytes)
            )?;
        }
        Ok(())
    }
}

/// @brief Reads a number.
///
/// @param text Hexadecimal, with `0x`.
///
/// @return The number.
///
/// @retval `Err` It is something else.
fn number<T: TryFrom<u128>>(text: &str) -> Result<T, String> {
    text.strip_prefix("0x")
        .and_then(|digits| u128::from_str_radix(digits, 16).ok())
        .and_then(|number| T::try_from(number).ok())
        .ok_or_else(|| format!("`{text}` is not a hexadecimal number with 0x"))
}

/// @brief Reads bytes.
///
/// @param text Hexadecimal, separated by spaces.
///
/// @return The bytes.
///
/// @retval `Err` One of them is something else, or there is none.
fn bytes(text: &str) -> Result<Vec<u8>, String> {
    let bytes: Result<Vec<u8>, _> = text
        .split_whitespace()
        .map(|byte| u8::from_str_radix(byte, 16))
        .collect();
    bytes
        .ok()
        .filter(|bytes| !bytes.is_empty())
        .ok_or_else(|| format!("`{text}` is not a list of bytes"))
}

impl FromStr for Case {
    type Err = String;

    /// @brief Reads the text form.
    ///
    /// @param text The text.
    ///
    /// @return The case.
    ///
    /// @retval `Err` A line is not understood, there is no instruction, or the
    /// flags are not those of [`crate::CpuState`].
    fn from_str(text: &str) -> Result<Self, String> {
        let mut case = Self {
            cpu: CpuState::default(),
            code: Vec::new(),
            fill: 0,
            patches: Vec::new(),
        };
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or_default().trim();
            if line.is_empty() {
                continue;
            }
            let (name, value) = line
                .split_once(' ')
                .ok_or_else(|| format!("`{line}` has no value"))?;
            let value = value.trim();
            match name {
                "code" => case.code = bytes(value)?,
                "rip" => case.cpu.rip = number(value)?,
                "rflags" => case.cpu.rflags = number(value)?,
                "fs_base" => case.cpu.fs_base = number(value)?,
                "gs_base" => case.cpu.gs_base = number(value)?,
                "mxcsr" => case.cpu.mxcsr = number(value)?,
                "fill" => case.fill = number(value)?,
                "memory" => {
                    let (address, contents) = value
                        .split_once(' ')
                        .ok_or_else(|| format!("`{line}` has no bytes"))?;
                    case.patches.push(Patch {
                        address: number(address)?,
                        bytes: bytes(contents)?,
                    });
                }
                _ if name.starts_with("xmm") => {
                    let index = name[3..].parse::<usize>().ok();
                    let register = index.and_then(|index| case.cpu.xmm.get_mut(index));
                    *register.ok_or_else(|| format!("`{name}` is unknown"))? = number(value)?;
                }
                _ => {
                    let index = REGISTER_NAMES
                        .iter()
                        .position(|register| *register == name)
                        .ok_or_else(|| format!("`{name}` is unknown"))?;
                    case.cpu.gpr[index] = number(value)?;
                }
            }
        }
        if case.code.is_empty() {
            return Err("there is no line `code`".to_owned());
        }
        let known = Flag::ALL.iter().fold(0, |mask, flag| mask | flag.bit());
        if case.cpu.rflags & !known != FLAGS_ALWAYS_SET {
            return Err(format!("{:#x} are not valid flags", case.cpu.rflags));
        }
        Ok(case)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mistakes_in_the_text_are_reported() {
        for (text, message) in [
            ("", "there is no line `code`"),
            ("code", "`code` has no value"),
            ("code zz", "`zz` is not a list of bytes"),
            ("code 90\nrax 1", "`1` is not a hexadecimal number with 0x"),
            ("code 90\nymm0 0x1", "`ymm0` is unknown"),
            ("code 90\nxmm16 0x1", "`xmm16` is unknown"),
            (
                "code 90\nrax 0x10000000000000000",
                "`0x10000000000000000` is not a hexadecimal number with 0x",
            ),
            ("code 90\nmemory 0x1", "`memory 0x1` has no bytes"),
            ("code 90\nrflags 0x302", "0x302 are not valid flags"),
        ] {
            assert_eq!(text.parse::<Case>().unwrap_err(), message);
        }
    }

    #[test]
    fn the_state_has_the_code_the_filling_and_the_patches() {
        let case: Case = "code 90 90\nrip 0x10000fff\nfill 0x1\nmemory 0x20000001 aa"
            .parse()
            .unwrap();
        let state = case.machine();
        // The second byte of the code is outside the page.
        assert_eq!(state.memory.read(0x1000_0ffe, 2), Some(vec![INT3, 0x90]));
        let data = state.memory.read(layout::DATA, 8).unwrap();
        assert_eq!(data[1], 0xaa);
        assert_ne!(data[2..], [0; 6]);
        assert_eq!(case.machine(), state);
    }
}
