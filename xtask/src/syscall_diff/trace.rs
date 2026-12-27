/*
 * @file trace.rs
 * @brief What a program did up to its end, or up to the entry point of the one that it unpacks.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief What a program did, up to its end or to the entry point of the one that
//! it unpacks, on the kernel or in the emulator, in the same form.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

/// @brief RIP, the 16 general registers in the order of their numbers, and
/// RFLAGS.
pub type Registers = [u64; 18];

/// @brief A system call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    /// @brief Its number.
    pub number: u64,
    /// @brief Address of the instruction after `syscall`.
    pub next: u64,
    /// @brief The six registers of the arguments.
    pub arguments: [u64; 6],
    /// @brief The string or the structure that it receives in hexadecimal, the
    /// hash of the bytes that it writes, or `-`.
    pub text: String,
    /// @brief The value of RAX after it, and what it left in memory. `None` if
    /// it did not return.
    pub result: Option<(u64, String)>,
}

/// @brief The memory above RSP.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Stack {
    /// @brief The value of RSP.
    pub start: u64,
    /// @brief The bytes up to the end of the stack.
    pub bytes: Vec<u8>,
}

/// @brief The memory of a process without the stack and what the kernel puts
/// there.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Memory {
    /// @brief The mapped ranges with their permissions as in `/proc/PID/maps`,
    /// in order. Two that touch and have the same permissions are one.
    pub areas: Vec<(Range<u64>, String)>,
    /// @brief The hash of each page that is not all zeros, by address.
    pub pages: BTreeMap<u64, u64>,
}

impl Memory {
    /// @brief Adds a range after the others.
    ///
    /// @param range The range.
    ///
    /// @param permissions Its permissions.
    pub fn push(&mut self, range: Range<u64>, permissions: &str) {
        match self.areas.last_mut() {
            Some((last, same)) if last.end == range.start && same == permissions => {
                last.end = range.end;
            }
            _ => self.areas.push((range, permissions.to_owned())),
        }
    }
}

/// @brief How the trace ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    /// @brief At the entry point of the original program.
    Entry {
        /// @brief The registers.
        registers: Registers,
        /// @brief The stack.
        stack: Stack,
        /// @brief The rest of the memory.
        memory: Memory,
    },
    /// @brief It ended by itself, with a code.
    Exit(u8),
    /// @brief A signal ended it.
    Killed(u8),
    /// @brief The emulator does not have an instruction: its name and its
    /// address.
    Unsupported(String),
    /// @brief The emulator stopped it for another reason.
    Stopped(String),
}

/// @brief What a program did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trace {
    /// @brief The registers before the first instruction.
    pub registers: Registers,
    /// @brief The stack before the first instruction.
    pub stack: Stack,
    /// @brief The system calls in order.
    pub calls: Vec<Call>,
    /// @brief What the emulator took from the kernel in the answers of the
    /// system calls, because it is not the same in every machine.
    pub adopted: BTreeSet<&'static str>,
    /// @brief How it ended.
    pub end: End,
}

/// @brief What the tracer reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Native {
    /// @brief Whether the kernel randomized the addresses.
    pub randomized: bool,
    /// @brief Where `[vvar]` and `[vdso]` are.
    pub vdso: Range<u64>,
    /// @brief What the program did.
    pub trace: Trace,
}

/// @brief Computes the FNV-1a hash of some bytes, as the tracer does.
///
/// @param bytes The bytes.
///
/// @return The hash.
pub fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3)
    })
}

/// @brief Writes bytes in hexadecimal, as the tracer does.
///
/// @param bytes The bytes.
///
/// @return The digits, or a dot if there are no bytes.
pub fn hexadecimal(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return ".".to_owned();
    }
    let digit = |value: u8| char::from_digit(value.into(), 16).unwrap_or('?');
    let pairs = bytes.iter().map(|byte| [byte >> 4, byte & 0xf]);
    pairs.flatten().map(digit).collect()
}

/// @brief Reads bytes in hexadecimal.
///
/// @param digits What [`hexadecimal`] writes.
///
/// @return The bytes, or `None` if they are something else.
pub fn from_hexadecimal(digits: &str) -> Option<Vec<u8>> {
    if digits == "." {
        return Some(Vec::new());
    }
    let pairs = digits.as_bytes().chunks(2);
    pairs
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect()
}

/// @brief Reads a number of the tracer.
///
/// @param digits Hexadecimal digits.
///
/// @return The number, or `None` if they are not one.
fn number(digits: &str) -> Option<u64> {
    u64::from_str_radix(digits, 16).ok()
}

/// @brief Reads all the numbers of a record.
///
/// @param fields The fields.
///
/// @return The numbers, or `None` if there are more or fewer.
fn numbers<const N: usize>(fields: &[&str]) -> Option<[u64; N]> {
    let numbers: Option<Vec<u64>> = fields.iter().map(|field| number(field)).collect();
    numbers?.try_into().ok()
}

/// @brief Reads the bytes of the stack.
///
/// @param fields The address and the digits.
///
/// @return The stack, or `None` if the record is malformed.
fn stack(fields: &[&str]) -> Option<Stack> {
    let [start, digits] = fields else { return None };
    Some(Stack {
        start: number(start)?,
        bytes: from_hexadecimal(digits)?,
    })
}

/// @brief Adds an area to the memory.
///
/// @param memory The memory.
///
/// @param fields The fields of the record.
///
/// @return `None` if the record is malformed.
fn area(memory: &mut Memory, fields: &[&str]) -> Option<()> {
    let [start, end, permissions, pages @ ..] = fields else {
        return None;
    };
    memory.push(number(start)?..number(end)?, permissions);
    for page in pages {
        let (address, hash) = page.split_once(':')?;
        memory.pages.insert(number(address)?, number(hash)?);
    }
    Some(())
}

impl Native {
    /// @brief Reads the output of the tracer.
    ///
    /// @param text The output.
    ///
    /// @return What it says.
    ///
    /// @retval `Err(String)` A line is malformed, or something is missing.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut native = Self {
            randomized: true,
            vdso: 0..0,
            trace: Trace {
                registers: [0; 18],
                stack: Stack::default(),
                calls: Vec::new(),
                adopted: BTreeSet::new(),
                end: End::Stopped("the tracer reported no end".to_owned()),
            },
        };
        for line in text.lines() {
            native
                .record(line)
                .ok_or_else(|| format!("the tracer wrote a line that is not known: {line:.200}"))?;
        }
        if native.trace.stack.bytes.is_empty() {
            return Err("the program did not start".to_owned());
        }
        Ok(native)
    }

    /// @brief Reads a line.
    ///
    /// @param line The line.
    ///
    /// @return `None` if it is malformed.
    fn record(&mut self, line: &str) -> Option<()> {
        let fields: Vec<&str> = line.split(' ').collect();
        let (name, fields) = fields.split_first()?;
        let trace = &mut self.trace;
        match (*name, fields) {
            ("randomize", [value]) => self.randomized = *value != "0",
            ("start", registers) => trace.registers = numbers(registers)?,
            ("kernel", range) => {
                let [start, end] = numbers(range)?;
                self.vdso = start..end;
            }
            ("stack", fields) => match &mut trace.end {
                End::Entry { stack: last, .. } => *last = stack(fields)?,
                _ => trace.stack = stack(fields)?,
            },
            ("call", [which, next, arguments @ .., text]) => trace.calls.push(Call {
                number: which.parse().ok()?,
                next: number(next)?,
                arguments: numbers(arguments)?,
                text: (*text).to_owned(),
                result: None,
            }),
            ("result", [value, text]) => {
                let result = (number(value)?, (*text).to_owned());
                trace.calls.last_mut()?.result = Some(result);
            }
            // What the signal does is in the last line.
            ("signal", [_, _]) => {}
            ("entry", registers) => {
                trace.end = End::Entry {
                    registers: numbers(registers)?,
                    stack: Stack::default(),
                    memory: Memory::default(),
                };
            }
            ("area", fields) => match &mut trace.end {
                End::Entry { memory, .. } => area(memory, fields)?,
                _ => return None,
            },
            ("exit", [code]) => trace.end = End::Exit(code.parse().ok()?),
            ("killed", [signal]) => trace.end = End::Killed(signal.parse().ok()?),
            _ => return None,
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// @brief What the tracer writes for a program that makes two calls.
    const OUTPUT: &str = "randomize 0
start 1 2 3 4 5 6 7 8 9 a b c d e f 10 11 202
kernel 7000 9000
stack 7ff0 0100ff
call 89 401000 1 2 3 4 5 6 2f61
result 1 2f
call 60 401002 0 0 0 0 0 0 -
";

    #[test]
    fn a_trace_is_read() {
        let native = Native::parse(&format!("{OUTPUT}exit 3\n")).expect("it is valid");
        assert!(!native.randomized);
        assert_eq!(native.vdso, 0x7000..0x9000);
        let trace = native.trace;
        assert_eq!((trace.registers[0], trace.registers[17]), (1, 0x202));
        assert_eq!(
            (trace.stack.start, trace.stack.bytes),
            (0x7ff0, vec![1, 0, 255])
        );
        assert_eq!(trace.calls[0].arguments, [1, 2, 3, 4, 5, 6]);
        assert_eq!(trace.calls[0].result, Some((1, "2f".to_owned())));
        assert_eq!(trace.calls[1].result, None);
        assert_eq!(trace.end, End::Exit(3));
    }

    #[test]
    fn the_memory_at_the_entry_point_is_read() {
        let entry = "entry 1 2 3 4 5 6 7 8 9 a b c d e f 10 11 202
stack 7ff8 00
area 1000 2000 r--p 1000:0a
area 2000 3000 r--p
area 3000 4000 r-xs
";
        let native = Native::parse(&format!("{OUTPUT}{entry}")).expect("it is valid");
        let End::Entry { stack, memory, .. } = native.trace.end else {
            panic!("another end");
        };
        assert_eq!((stack.start, native.trace.stack.start), (0x7ff8, 0x7ff0));
        assert_eq!(memory.pages, BTreeMap::from([(0x1000, 10)]));
        let areas = [
            (0x1000..0x3000, "r--p".to_owned()),
            (0x3000..0x4000, "r-xs".to_owned()),
        ];
        assert_eq!(memory.areas, areas);
    }

    #[test]
    fn a_malformed_trace_is_an_error() {
        for line in [
            "call 1 2",
            "area 1 2 r--p",
            "exit x",
            "stack 1 0g",
            "other",
            "",
        ] {
            let error = Native::parse(&format!("{OUTPUT}{line}\n"));
            assert!(error.is_err(), "{line}");
        }
        assert!(Native::parse("randomize 0\nexit 127\n").is_err());
    }

    #[test]
    fn bytes_are_written_as_the_tracer_does() {
        assert_eq!(hexadecimal(b""), ".");
        assert_eq!(hexadecimal(b"\x01\xff"), "01ff");
        for bytes in [&b""[..], b"\x01\xff"] {
            assert_eq!(
                from_hexadecimal(&hexadecimal(bytes)).as_deref(),
                Some(bytes)
            );
        }
        assert_eq!(from_hexadecimal("-"), None);
        // The test vectors of the authors of the hash.
        assert_eq!(hash(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(hash(b"a"), 0xaf63_dc4c_8601_ec8c);
    }
}
