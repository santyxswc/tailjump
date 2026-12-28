/*
 * @file rival.rs
 * @brief Writes down a program for Unicorn, and measures it there.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 0.7.0
 * @copyright Apache-2.0
 */

//! @brief Writes down a program for Unicorn, and measures it there.

use oracle_unicorn::replay::{Answer, Change, Prepared, Registers, Script};
use tailjump_core::cpu::Cpu;
use tailjump_core::inst::{Gpr, Segment};
use tailjump_core::mem::{Access, AddressSpace, PAGE_SIZE, PageRange, Permissions};
use tailjump_linux::effects::Effect;

use crate::measure::{processor_time, rate};
use crate::program::Running;

/// @brief The two ways of using it: alone, and with a hook for each instruction
/// and each write.
pub const WAYS: [(&str, bool); 2] = [("Unicorn", false), ("Unicorn with hooks", true)];

/// @brief Copies the registers.
///
/// @param cpu The processor.
///
/// @return The registers.
fn registers(cpu: &Cpu) -> Registers {
    let others = [cpu.rip(), cpu.rflags(), cpu.segment_base(Segment::Fs)];
    let mut values = [0; 19];
    let all = Gpr::ALL.into_iter().map(|gpr| cpu.gpr(gpr)).chain(others);
    for (slot, value) in values.iter_mut().zip(all) {
        *slot = value;
    }
    Registers { values }
}

/// @brief Translates permissions.
///
/// @param permissions The permissions.
///
/// @return Read, write and execute.
fn allowed(permissions: Permissions) -> [bool; 3] {
    [Access::Read, Access::Write, Access::Execute].map(|access| permissions.allow(access))
}

/// @brief Writes down that pages are mapped, and what they have.
///
/// @param space The memory, with the pages already in it.
///
/// @param range Where they are.
///
/// @param permissions Their permissions.
///
/// @param\[out\] changes Where to write it down.
fn map(
    space: &AddressSpace,
    range: PageRange,
    permissions: Permissions,
    changes: &mut Vec<Change>,
) {
    changes.push(Change::Map {
        start: range.start(),
        size: range.size(),
        permissions: allowed(permissions),
    });
    let mut rest = Some(range);
    while let Some(address) = rest.and_then(|rest| space.first_stored(rest)) {
        write(space, address, 4096, changes);
        let next = address + PAGE_SIZE;
        rest = PageRange::new(next, range.end() - next).ok();
    }
}

/// @brief Writes down what some bytes are.
///
/// @param space The memory.
///
/// @param address Address of the first one.
///
/// @param length How many.
///
/// @param\[out\] changes Where to write it down.
fn write(space: &AddressSpace, address: u64, length: usize, changes: &mut Vec<Change>) {
    let mut bytes = vec![0; length];
    // A page after the end of its file has nothing.
    if space.peek(address, &mut bytes).is_ok() {
        changes.push(Change::Write { address, bytes });
    }
}

/// @brief Runs a program and writes down what Unicorn needs to repeat it.
///
/// @param file The ELF file.
///
/// @return The script.
///
/// @retval `Err(_)` It cannot be loaded or does not end by itself.
pub fn script(file: &[u8]) -> Result<Script, String> {
    let mut running = Running::load(file)?;
    let mut memory = Vec::new();
    let space = running.machine.space();
    for mapping in space.mappings() {
        map(space, mapping.range, mapping.permissions, &mut memory);
    }
    let start = registers(running.machine.cpu());
    let mut calls = Vec::new();
    loop {
        let mut asked = start;
        let (effects, continues) = running.next(|cpu| asked = registers(cpu))?;
        let space = running.machine.space();
        let mut changes = Vec::new();
        for effect in effects {
            match effect {
                Effect::Map {
                    range, permissions, ..
                } => map(space, range, permissions, &mut changes),
                Effect::Unmap { range } => changes.push(Change::Unmap {
                    start: range.start(),
                    size: range.size(),
                }),
                Effect::Protect { range, permissions } => changes.push(Change::Protect {
                    start: range.start(),
                    size: range.size(),
                    permissions: allowed(permissions),
                }),
                Effect::Write {
                    address: Some(address),
                    span,
                } => write(space, address, span.length, &mut changes),
                // The contents of a file are copied when it is mapped.
                _ => {}
            }
        }
        calls.push(Answer {
            asked,
            answered: registers(running.machine.cpu()),
            changes,
        });
        if !continues {
            break;
        }
    }
    Ok(Script {
        start,
        memory,
        calls,
    })
}

/// @brief Measures Unicorn once. Creating it is not in the time.
///
/// @param script The program.
///
/// @param watched Whether it has hooks.
///
/// @param instructions How many the program executes.
///
/// @return Millions of instructions per second.
///
/// @retval `Err(_)` It did not do the same.
pub fn measure(script: &Script, watched: bool, instructions: u64) -> Result<f64, String> {
    let prepared = Prepared::new(script, watched)?;
    let before = processor_time()?;
    let (seen, _) = prepared.run()?;
    let after = processor_time()?;
    // The registers at each system call already say that it did the same. This
    // says that the hooks were called. Unicorn calls them again for some
    // instructions, one in seven thousand with UPX.
    if watched && seen.abs_diff(instructions) > instructions / 100 {
        return Err(format!(
            "the hooks saw {seen} instructions and not {instructions}"
        ));
    }
    Ok(rate(instructions, after.saturating_sub(before)))
}

#[cfg(test)]
mod tests {
    use super::{measure, script};
    use crate::loads::program;

    /// @brief `getpid`, 1000 pushes, and `exit`.
    const CODE: [u8; 27] = [
        0xb8, 39, 0, 0, 0, // mov eax, 39
        0x0f, 0x05, // syscall
        0xb9, 0xe8, 3, 0, 0,    // mov ecx, 1000
        0x50, // push rax
        0xff, 0xc9, // dec ecx
        0x75, 0xfb, // jne to push
        0xb8, 60, 0, 0, 0, // mov eax, 60
        0x31, 0xff, // xor edi, edi
        0x0f, 0x05, // syscall
        0xf4, // hlt
    ];

    #[test]
    fn unicorn_does_the_same() {
        let mut script = script(&program(&CODE)).expect("it ends by itself");
        assert_eq!(script.calls.len(), 2);
        for watched in [false, true] {
            let speed = measure(&script, watched, 3006).expect("the registers are the same");
            assert!(speed > 0.0);
        }
        // Another number of instructions is noticed, and other registers too.
        assert!(measure(&script, true, 4000).is_err());
        script.calls[1].asked.values[0] ^= 1;
        assert!(measure(&script, false, 3006).is_err());
    }
}
