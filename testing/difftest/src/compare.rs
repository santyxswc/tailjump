/*
 * @file compare.rs
 * @brief Compares two outcomes of the same case.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Compares two outcomes of the same case.

use std::fmt;

use iced_x86::OpKind;

use crate::undefined::{Undefined, undefined};
use crate::{
    End, Exception, FLAGS_ALWAYS_SET, Flag, MachineState, Outcome, REGISTER_NAMES, Subject,
};

/// @brief A part of the outcome that is not the same in both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Difference {
    /// @brief How the step ended.
    End,
    /// @brief A general register, by its number.
    Register(usize),
    /// @brief The instruction pointer.
    Rip,
    /// @brief These bits of RFLAGS.
    Flags(u64),
    /// @brief The base of FS.
    FsBase,
    /// @brief The base of GS.
    GsBase,
    /// @brief A vector register, by its number.
    Vector(usize),
    /// @brief The register MXCSR.
    Mxcsr,
    /// @brief The byte of memory at this address.
    Memory(u64),
}

/// @brief Lists what is different, with nothing masked.
///
/// @param a One outcome.
///
/// @param b The other one.
///
/// @return The differences.
#[must_use]
pub fn differences(a: &Outcome, b: &Outcome) -> Vec<Difference> {
    let mut found = Vec::new();
    if !a.end.agrees(b.end) {
        found.push(Difference::End);
    }
    states(&a.after, &b.after, &mut found);
    found
}

/// @brief Compares two states.
///
/// @param a One state.
///
/// @param b The other one.
///
/// @param\[out\] found Receives the differences.
fn states(a: &MachineState, b: &MachineState, found: &mut Vec<Difference>) {
    for (index, (value, other)) in a.cpu.gpr.iter().zip(b.cpu.gpr).enumerate() {
        if *value != other {
            found.push(Difference::Register(index));
        }
    }
    if a.cpu.rip != b.cpu.rip {
        found.push(Difference::Rip);
    }
    let flags = a.cpu.rflags ^ b.cpu.rflags;
    if flags != 0 {
        found.push(Difference::Flags(flags));
    }
    if a.cpu.fs_base != b.cpu.fs_base {
        found.push(Difference::FsBase);
    }
    if a.cpu.gs_base != b.cpu.gs_base {
        found.push(Difference::GsBase);
    }
    for (index, (value, other)) in a.cpu.xmm.iter().zip(b.cpu.xmm).enumerate() {
        if *value != other {
            found.push(Difference::Vector(index));
        }
    }
    if a.cpu.mxcsr != b.cpu.mxcsr {
        found.push(Difference::Mxcsr);
    }
    let bytes = a.memory.differences(&b.memory);
    found.extend(bytes.into_iter().map(Difference::Memory));
}

/// @brief Lists what an instruction that failed changed. It must not change
/// anything, but for a floating-point exception: it says what it was in MXCSR.
///
/// @param before The state before it.
///
/// @param outcome What an implementation says.
///
/// @return The differences with the state before it. It is empty if there was
/// no exception.
#[must_use]
pub fn changed_by_fault(before: &MachineState, outcome: &Outcome) -> Vec<Difference> {
    let mut found = Vec::new();
    if outcome.end.is_fault() {
        states(before, &outcome.after, &mut found);
    }
    let added = outcome.after.cpu.mxcsr ^ before.cpu.mxcsr;
    if outcome.end == End::Exception(Exception::FloatingPoint) && added & before.cpu.mxcsr == 0 {
        found.retain(|difference| *difference != Difference::Mxcsr || added & !0x3f != 0);
    }
    found
}

/// @brief Removes the differences that the architecture allows.
///
/// @param subject The instruction and the state before it.
///
/// @param end How the step ended. The masks are for an instruction that
/// completed.
///
/// @param found The differences.
///
/// @return Those that are left.
#[must_use]
pub fn without_undefined(subject: &Subject<'_>, end: End, found: &[Difference]) -> Vec<Difference> {
    let masks = if end == End::Completed {
        undefined(subject)
    } else {
        Undefined::default()
    };
    let destination = |difference: &Difference| match *difference {
        Difference::Register(number) => {
            subject.instruction.op0_kind() == OpKind::Register
                && subject.instruction.op0_register().full_register().number() == number
        }
        Difference::Memory(address) => subject
            .address(0)
            .is_some_and(|start| address.wrapping_sub(start) < u64::from(subject.width() / 8)),
        _ => false,
    };
    found
        .iter()
        .filter(|difference| !(masks.destination && destination(difference)))
        .filter_map(|difference| match *difference {
            Difference::Flags(bits) => Some(bits & !masks.flags)
                .filter(|bits| *bits != 0)
                .map(Difference::Flags),
            other => Some(other),
        })
        .collect()
}

/// @brief Writes flags with their names.
///
/// @param rflags The register.
///
/// @return The value, the flags that are 1, and any other bit.
fn describe_flags(rflags: u64) -> String {
    let known = Flag::ALL
        .iter()
        .fold(FLAGS_ALWAYS_SET, |mask, flag| mask | flag.bit());
    let mut text = format!("{rflags:#x} [{}]", Flag::names(rflags));
    if rflags & !known != 0 || rflags & FLAGS_ALWAYS_SET != FLAGS_ALWAYS_SET {
        text += " with unexpected bits";
    }
    text
}

/// @brief One line of a report about a difference.
pub struct Line<'a> {
    /// @brief The difference.
    pub difference: Difference,
    /// @brief The state before the instruction.
    pub before: &'a MachineState,
    /// @brief One outcome.
    pub a: &'a Outcome,
    /// @brief The other one.
    pub b: &'a Outcome,
}

impl fmt::Display for Line<'_> {
    /// @brief Writes the name of the field, and its value before and in both
    /// outcomes.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (before, a, b) = (self.before, &self.a.after, &self.b.after);
        let number = |value: u64| format!("{value:#x}");
        let byte = |state: &MachineState, address| {
            let byte = state.memory.read(address, 1);
            byte.map_or_else(
                || "not mapped".to_owned(),
                |byte| format!("{:#04x}", byte[0]),
            )
        };
        let (name, before, a, b) = match self.difference {
            Difference::End => (
                "end".to_owned(),
                "-".to_owned(),
                self.a.end.to_string(),
                self.b.end.to_string(),
            ),
            Difference::Register(index) => (
                REGISTER_NAMES[index].to_owned(),
                number(before.cpu.gpr[index]),
                number(a.cpu.gpr[index]),
                number(b.cpu.gpr[index]),
            ),
            Difference::Rip => (
                "rip".to_owned(),
                number(before.cpu.rip),
                number(a.cpu.rip),
                number(b.cpu.rip),
            ),
            Difference::Flags(bits) => (
                format!("rflags ({})", Flag::names(bits)),
                describe_flags(before.cpu.rflags),
                describe_flags(a.cpu.rflags),
                describe_flags(b.cpu.rflags),
            ),
            Difference::FsBase => (
                "fs_base".to_owned(),
                number(before.cpu.fs_base),
                number(a.cpu.fs_base),
                number(b.cpu.fs_base),
            ),
            Difference::GsBase => (
                "gs_base".to_owned(),
                number(before.cpu.gs_base),
                number(a.cpu.gs_base),
                number(b.cpu.gs_base),
            ),
            Difference::Vector(index) => {
                let vector = |state: &MachineState| format!("{:#x}", state.cpu.xmm[index]);
                (format!("xmm{index}"), vector(before), vector(a), vector(b))
            }
            Difference::Mxcsr => (
                "mxcsr".to_owned(),
                number(before.cpu.mxcsr.into()),
                number(a.cpu.mxcsr.into()),
                number(b.cpu.mxcsr.into()),
            ),
            Difference::Memory(address) => (
                format!("memory {address:#x}"),
                byte(before, address),
                byte(a, address),
                byte(b, address),
            ),
        };
        write!(f, "{name}: before {before}; {a}; {b}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Case, Exception};

    /// @brief The outcome of an instruction that changes nothing.
    fn unchanged(text: &str, end: End) -> (Case, Outcome) {
        let case: Case = text.parse().unwrap();
        let after = case.machine();
        (case, Outcome { after, end })
    }

    #[test]
    fn every_field_is_compared() {
        let (_, a) = unchanged("code 90", End::Completed);
        assert_eq!(differences(&a, &a), []);
        let mut b = a.clone();
        b.end = End::SystemCall;
        b.after.cpu.gpr[3] = 1;
        b.after.cpu.rip = 1;
        b.after.cpu.rflags ^= Flag::Zf.bit();
        b.after.cpu.fs_base = 1;
        b.after.cpu.gs_base = 1;
        b.after.cpu.xmm[9] = 1 << 100;
        b.after.cpu.mxcsr = 0x1fa0;
        b.after.memory.write(0x2000_0000, &[1]);
        let found = differences(&a, &b);
        let expected = [
            Difference::End,
            Difference::Register(3),
            Difference::Rip,
            Difference::Flags(Flag::Zf.bit()),
            Difference::FsBase,
            Difference::GsBase,
            Difference::Vector(9),
            Difference::Mxcsr,
            Difference::Memory(0x2000_0000),
        ];
        assert_eq!(found, expected);
        let lines: Vec<String> = found
            .into_iter()
            .map(|difference| {
                let before = &a.after;
                let (a, b) = (&a, &b);
                Line {
                    difference,
                    before,
                    a,
                    b,
                }
                .to_string()
            })
            .collect();
        assert_eq!(lines[0], "end: before -; completed; system call");
        assert_eq!(lines[1], "rbx: before 0x0; 0x0; 0x1");
        assert_eq!(
            lines[3],
            "rflags (ZF): before 0x202 []; 0x202 []; 0x242 [ZF]"
        );
        assert_eq!(
            lines[6],
            "xmm9: before 0x0; 0x0; 0x10000000000000000000000000"
        );
        assert_eq!(lines[7], "mxcsr: before 0x1f80; 0x1f80; 0x1fa0");
        assert_eq!(lines[8], "memory 0x20000000: before 0x00; 0x00; 0x01");
    }

    #[test]
    fn undefined_results_are_masked_only_if_the_instruction_completed() {
        // bsf eax, dword ptr [rbx], of a zero.
        let (case, a) = unchanged("code 0f bc 03\nrbx 0x20000000", End::Completed);
        let subject = Subject::new(&case.code, &a.after).unwrap();
        let found = [
            Difference::Register(0),
            Difference::Register(1),
            Difference::Flags(Flag::Zf.bit() | Flag::Cf.bit()),
        ];
        assert_eq!(
            without_undefined(&subject, End::Completed, &found),
            [Difference::Register(1), Difference::Flags(Flag::Zf.bit())]
        );
        assert_eq!(without_undefined(&subject, End::SystemCall, &found), found);
    }

    #[test]
    fn an_undefined_destination_in_memory_is_masked_and_its_neighbours_are_not() {
        // shld word ptr [rbx], ax, 17
        let (case, a) = unchanged("code 66 0f a4 03 11\nrbx 0x20000000", End::Completed);
        let subject = Subject::new(&case.code, &a.after).unwrap();
        let found = [0x1fff_ffff, 0x2000_0000, 0x2000_0001, 0x2000_0002].map(Difference::Memory);
        assert_eq!(
            without_undefined(&subject, End::Completed, &found),
            [
                Difference::Memory(0x1fff_ffff),
                Difference::Memory(0x2000_0002)
            ]
        );
    }

    #[test]
    fn an_instruction_that_fails_must_not_change_anything() {
        let (_, mut a) = unchanged("code 90", End::Exception(Exception::DivideError));
        let before = a.after.clone();
        assert_eq!(changed_by_fault(&before, &a), []);
        a.after.cpu.gpr[0] = 1;
        assert_eq!(changed_by_fault(&before, &a), [Difference::Register(0)]);
        a.end = End::Completed;
        assert_eq!(changed_by_fault(&before, &a), []);
    }
}
