/*
 * @file compare.rs
 * @brief Compares two traces of a program.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Compares two traces of a program: that of the kernel and that of the
//! emulator. Only the differences that have a name are allowed.

use std::collections::BTreeSet;

use super::emulate::name;
use super::trace::{Call, End, Memory, Registers, Stack, Trace};

/// @brief The entries of the auxiliary vector that can have another value, and
/// why.
const ALLOWED: [(u64, &str); 10] = [
    (11, "AT_UID: the user that runs the test"),
    (12, "AT_EUID: the user that runs the test"),
    (13, "AT_GID: the user that runs the test"),
    (14, "AT_EGID: the user that runs the test"),
    (16, "AT_HWCAP: the processor"),
    (26, "AT_HWCAP2: the processor"),
    (27, "AT_RSEQ_FEATURE_SIZE: the version of the kernel"),
    (28, "AT_RSEQ_ALIGN: the version of the kernel"),
    (33, "AT_SYSINFO_EHDR: there is no vDSO"),
    (51, "AT_MINSIGSTKSZ: the processor"),
];

/// @brief `AT_RANDOM`.
const RANDOM_ADDRESS: u64 = 25;

/// @brief What the random bytes are called in the report.
const RANDOM: &str = "the 16 bytes at AT_RANDOM";

/// @brief Names of the registers, in the order of the traces.
const REGISTERS: [&str; 18] = [
    "rip", "rax", "rcx", "rdx", "rbx", "rsp", "rbp", "rsi", "rdi", "r8", "r9", "r10", "r11", "r12",
    "r13", "r14", "r15", "rflags",
];

/// @brief The flag RF, which a breakpoint of the processor sets.
const RESUME: u64 = 1 << 16;

/// @brief What a comparison found.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Findings {
    /// @brief The differences that are not allowed.
    pub differences: Vec<String>,
    /// @brief The names of those that are allowed and were there.
    pub allowed: BTreeSet<&'static str>,
}

/// @brief Lists what a program can find in its stack with another value.
///
/// @param stack The stack.
///
/// @return The address and the size of each value.
pub fn free_values(stack: &Stack) -> Vec<(u64, usize)> {
    let Some(parts) = parts(stack) else {
        return Vec::new();
    };
    let start = parts.strings - 16 * parts.auxiliary.len() as u64;
    let mut values = Vec::new();
    for (address, (kind, value)) in (start..).step_by(16).zip(parts.auxiliary) {
        if kind == RANDOM_ADDRESS {
            values.push((value, 16));
        } else if ALLOWED.iter().any(|(allowed, _)| *allowed == kind) {
            values.push((address + 8, 8));
        }
    }
    values
}

/// @brief The parts of a stack that a program starts with.
struct Parts {
    /// @brief The number of arguments, their addresses and those of the
    /// environment, with the two zeros.
    pointers: Vec<u64>,
    /// @brief The auxiliary vector, with `AT_NULL`.
    auxiliary: Vec<(u64, u64)>,
    /// @brief Where what comes after it starts.
    strings: u64,
    /// @brief What comes after it.
    rest: Vec<u8>,
}

/// @brief Takes a stack apart.
///
/// @param stack The stack, with RSP at the number of arguments.
///
/// @return Its parts, or `None` if it does not have that form.
fn parts(stack: &Stack) -> Option<Parts> {
    let (words, _) = stack.bytes.as_chunks::<8>();
    let mut words = words.iter().map(|word| u64::from_le_bytes(*word));
    let count = words.next()?;
    let mut pointers = vec![count];
    for _ in 0..2 {
        loop {
            let pointer = words.next()?;
            pointers.push(pointer);
            if pointer == 0 {
                break;
            }
        }
    }
    let mut auxiliary = Vec::new();
    loop {
        let entry = (words.next()?, words.next()?);
        auxiliary.push(entry);
        if entry.0 == 0 {
            break;
        }
    }
    let size = 8 * (pointers.len() + 2 * auxiliary.len());
    Some(Parts {
        pointers,
        auxiliary,
        strings: stack.start + size as u64,
        rest: stack.bytes.get(size..)?.to_vec(),
    })
}

impl Findings {
    /// @brief Adds a difference if two values are not the same.
    ///
    /// @param what What they are.
    ///
    /// @param kernel The value on the kernel.
    ///
    /// @param emulator The value in the emulator.
    fn equal<T: PartialEq + std::fmt::Debug>(&mut self, what: &str, kernel: &T, emulator: &T) {
        if kernel != emulator {
            self.differences.push(format!(
                "{what}: kernel {kernel:x?}, emulator {emulator:x?}"
            ));
        }
    }

    /// @brief Compares two stacks field by field.
    ///
    /// @param when At what moment.
    ///
    /// @param kernel The one of the kernel.
    ///
    /// @param emulator The one of the emulator.
    ///
    /// @param exact Whether no difference is allowed.
    fn stacks(&mut self, when: &str, kernel: &Stack, emulator: &Stack, exact: bool) {
        self.equal(&format!("{when}: rsp"), &kernel.start, &emulator.start);
        let (Some(left), Some(right)) = (parts(kernel), parts(emulator)) else {
            self.differences
                .push(format!("{when}: a stack without its form"));
            return;
        };
        self.equal(
            &format!("{when}: argc, argv and envp"),
            &left.pointers,
            &right.pointers,
        );
        let types = |parts: &Parts| parts.auxiliary.iter().map(|it| it.0).collect::<Vec<_>>();
        self.equal(
            &format!("{when}: types of the auxiliary vector"),
            &types(&left),
            &types(&right),
        );
        for ((kind, kernel), (_, emulator)) in left.auxiliary.iter().zip(&right.auxiliary) {
            if kernel == emulator {
                continue;
            }
            let allowed = ALLOWED.iter().find(|(allowed, _)| allowed == kind);
            match allowed.filter(|_| !exact) {
                Some((_, name)) => {
                    self.allowed.insert(name);
                }
                None => self.equal(
                    &format!("{when}: entry {kind} of the auxiliary vector"),
                    kernel,
                    emulator,
                ),
            }
        }
        let random = left
            .auxiliary
            .iter()
            .find(|(kind, _)| *kind == RANDOM_ADDRESS);
        let random = random.map_or(0, |(_, address)| *address);
        self.equal(
            &format!("{when}: size of the strings"),
            &left.rest.len(),
            &right.rest.len(),
        );
        for (address, (kernel, emulator)) in (left.strings..).zip(left.rest.iter().zip(&right.rest))
        {
            if kernel == emulator {
                continue;
            }
            if !exact && (random..random + 16).contains(&address) {
                self.allowed.insert(RANDOM);
                continue;
            }
            self.equal(&format!("{when}: byte at {address:#x}"), kernel, emulator);
            break;
        }
    }

    /// @brief Compares the registers.
    ///
    /// @param when At what moment.
    ///
    /// @param kernel Those of the kernel.
    ///
    /// @param emulator Those of the emulator.
    fn registers(&mut self, when: &str, kernel: &Registers, emulator: &Registers) {
        for (name, (kernel, emulator)) in REGISTERS.iter().zip(kernel.iter().zip(emulator)) {
            let kernel = if *name == "rflags" {
                kernel & !RESUME
            } else {
                *kernel
            };
            self.equal(&format!("{when}: {name}"), &kernel, emulator);
        }
    }

    /// @brief Compares the memory at the entry point.
    ///
    /// @param kernel That of the kernel.
    ///
    /// @param emulator That of the emulator.
    fn memories(&mut self, kernel: &Memory, emulator: &Memory) {
        self.equal("entry: memory map", &kernel.areas, &emulator.areas);
        let pages = |memory: &Memory| memory.pages.keys().copied().collect::<BTreeSet<_>>();
        let all: BTreeSet<u64> = pages(kernel).union(&pages(emulator)).copied().collect();
        let different: Vec<u64> = all
            .into_iter()
            .filter(|page| kernel.pages.get(page) != emulator.pages.get(page))
            .collect();
        if let Some(first) = different.first() {
            self.differences.push(format!(
                "entry: {} pages have other bytes, the first one is {first:#x}",
                different.len()
            ));
        }
    }
}

/// @brief Writes a call on a line.
///
/// @param call The call, if there is one.
///
/// @return The line.
fn line(call: Option<&Call>) -> String {
    let Some(call) = call else {
        return "nothing".to_owned();
    };
    let result = call.result.as_ref();
    let result = result.map_or("no return".to_owned(), |(value, text)| {
        format!("{value:#x} {text}")
    });
    format!(
        "{}({:x?}) {} at {:#x} = {result}",
        name(call.number),
        call.arguments,
        call.text,
        call.next
    )
}

/// @brief Compares two traces.
///
/// The emulator takes the values that are allowed to be different from the
/// kernel before the first instruction, so nothing is allowed after it.
///
/// @param kernel The one of the kernel.
///
/// @param emulator The one of the emulator.
///
/// @return What is different. After the first system call that is, the others
/// are not compared.
pub fn compare(kernel: &Trace, emulator: &Trace) -> Findings {
    let mut findings = Findings::default();
    let mut start = kernel.registers;
    // The exec has not returned yet, and RAX still has what `ptrace` sees.
    start[1] = emulator.registers[1];
    findings.registers("start", &start, &emulator.registers);
    findings.stacks("start", &kernel.stack, &emulator.stack, false);

    let most = kernel.calls.len().max(emulator.calls.len());
    for index in 0..most {
        let (left, right) = (kernel.calls.get(index), emulator.calls.get(index));
        if left != right {
            findings.differences.push(format!(
                "system call {index}:\n    kernel   {}\n    emulator {}",
                line(left),
                line(right)
            ));
            break;
        }
    }
    match (&kernel.end, &emulator.end) {
        (
            End::Entry {
                registers,
                stack,
                memory,
            },
            End::Entry {
                registers: other_registers,
                stack: other_stack,
                memory: other_memory,
            },
        ) => {
            findings.registers("entry", registers, other_registers);
            findings.stacks("entry", stack, other_stack, true);
            findings.memories(memory, other_memory);
        }
        (left, right) if left == right => {}
        (left, right) => findings.differences.push(format!(
            "end: kernel {}, emulator {}",
            ending(left),
            ending(right)
        )),
    }
    findings
}

/// @brief Says how a trace ends.
///
/// @param end The end.
///
/// @return A few words.
fn ending(end: &End) -> String {
    match end {
        End::Entry { registers, .. } => format!("at the entry point {:#x}", registers[0]),
        End::Exit(code) => format!("exit code {code}"),
        End::Killed(signal) => format!("signal {signal}"),
        End::Stopped(why) => format!("stopped: {why}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// @brief A trace with one argument, one variable and one call.
    ///
    /// @return The trace.
    fn trace() -> Trace {
        let words: [u64; 11] = [1, 0x9000, 0, 0x9002, 0, 25, 0x1058, 16, 7, 0, 0];
        let mut bytes: Vec<u8> = words.into_iter().flat_map(u64::to_le_bytes).collect();
        bytes.extend([0xaa; 16]);
        bytes.extend(b"p\0A=b\0");
        let stack = Stack {
            start: 0x1000,
            bytes,
        };
        let mut memory = Memory::default();
        memory.push(0x4000..0x5000, "r-xp");
        memory.pages.insert(0x4000, 5);
        Trace {
            registers: [2; 18],
            stack: stack.clone(),
            calls: vec![Call {
                number: 3,
                next: 0x4002,
                arguments: [0; 6],
                text: "-".to_owned(),
                result: Some((0, "-".to_owned())),
            }],
            end: End::Entry {
                registers: [3; 18],
                stack,
                memory,
            },
        }
    }

    /// @brief Changes the end of a trace.
    ///
    /// @param change Receives the registers and the memory.
    ///
    /// @return The trace.
    fn with_end(change: impl FnOnce(&mut Registers, &mut Memory)) -> Trace {
        let mut trace = trace();
        if let End::Entry {
            registers, memory, ..
        } = &mut trace.end
        {
            change(registers, memory);
        }
        trace
    }

    #[test]
    fn what_has_a_name_is_allowed() {
        let mut kernel = trace();
        assert_eq!(compare(&kernel, &trace()), Findings::default());
        kernel.registers[1] = 9;
        // AT_HWCAP and a random byte.
        kernel.stack.bytes[8 * 8] = 1;
        kernel.stack.bytes[11 * 8 + 3] = 1;
        let findings = compare(&kernel, &trace());
        assert_eq!(findings.differences, [""; 0]);
        assert_eq!(findings.allowed.len(), 2);
        let flags = with_end(|registers, _| registers[17] |= RESUME);
        assert_eq!(compare(&flags, &trace()), Findings::default());
    }

    #[test]
    fn the_values_that_can_change_are_found() {
        let values = free_values(&trace().stack);
        assert_eq!(values, [(0x1058, 16), (0x1040, 8)]);
        assert_eq!(free_values(&Stack::default()), []);
    }

    #[test]
    fn everything_else_is_a_difference() {
        let mut changed = Vec::new();
        for (byte, text) in [
            (0, "argc"),
            (8, "argc"),
            (5 * 8, "types"),
            (6 * 8, "entry 25"),
            (11 * 8 + 16, "byte at 0x1068"),
        ] {
            let mut other = trace();
            other.stack.bytes[byte] ^= 3;
            changed.push((other, text));
        }
        let mut other = trace();
        other.registers[4] = 0;
        changed.push((other, "start: rbx"));
        let mut other = trace();
        other.stack.start += 16;
        changed.push((other, "start: rsp"));
        let mut other = trace();
        other.calls[0].result = Some((1, "-".to_owned()));
        changed.push((other, "system call 0"));
        let mut other = trace();
        other.calls.clear();
        changed.push((other, "emulator nothing"));
        let mut other = trace();
        other.end = End::Killed(5);
        changed.push((other, "emulator signal 5"));
        changed.push((with_end(|registers, _| registers[2] = 0), "entry: rcx"));
        // What is allowed at the start is not allowed later.
        for (byte, text) in [(8 * 8, "entry: entry 16"), (11 * 8, "entry: byte")] {
            let mut other = trace();
            if let End::Entry { stack, .. } = &mut other.end {
                stack.bytes[byte] ^= 1;
            }
            changed.push((other, text));
        }
        changed.push((
            with_end(|_, memory| memory.push(0x5000..0x6000, "rw-p")),
            "memory map",
        ));
        changed.push((
            with_end(|_, memory| memory.pages = [(0x4000, 6)].into()),
            "1 pages",
        ));
        changed.push((with_end(|_, memory| memory.pages.clear()), "1 pages"));
        for (other, text) in changed {
            let findings = compare(&trace(), &other);
            let all = findings.differences.join("\n");
            assert!(all.contains(text), "{text}: {all}");
        }
    }
}
