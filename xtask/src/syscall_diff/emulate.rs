/*
 * @file emulate.rs
 * @brief Runs a program in the emulator and records the same as the tracer.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Runs a program in the emulator and records the same as the tracer.

use std::collections::BTreeSet;
use std::ops::{ControlFlow, Range};

use tailjump_core::cpu::Cpu;
use tailjump_core::inst::Gpr;
use tailjump_core::machine::{Budget, Events, Exit, Hooks, Machine, Transfer};
use tailjump_core::mem::{Access, AddressSpace, Backing, Limits, PAGE_SIZE};
use tailjump_decode_iced::IcedDecoder;
use tailjump_elf::parse;
use tailjump_linux::binfmt::{Launch, Layout};
use tailjump_linux::exec::{Program, exec};
use tailjump_linux::process::Process;
use tailjump_linux::signal::Signal;
use tailjump_linux::syscalls::{self, dispatch};

use super::compare::free_values;
use super::trace::{
    Call, End, Memory, Native, Registers, Stack, Trace, from_hexadecimal, hash, hexadecimal,
};

/// @brief Size of the stack of the emulator, which is not compared as an area.
const STACK_SIZE: u64 = 8 << 20;

/// @brief The most instructions that a program executes. The largest sample
/// needs a tenth.
const MOST_INSTRUCTIONS: u64 = 200_000_000;

/// @brief What a program receives.
#[derive(Debug, Clone)]
pub struct Input<'a> {
    /// @brief Contents of the file.
    pub file: &'a [u8],
    /// @brief Its path.
    pub path: &'a str,
    /// @brief The arguments after its name.
    pub arguments: &'a [&'a str],
    /// @brief The environment.
    pub environment: &'a [(&'a str, &'a str)],
}

/// @brief Where a run stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Entry {
    /// @brief Nowhere.
    None,
    /// @brief At an address.
    At(u64),
    /// @brief At the first branch after the unpacker frees its own memory.
    Found,
}

/// @brief Stops at the entry point of the original program.
struct Stop {
    /// @brief Where it is.
    entry: Entry,
    /// @brief Whether the unpacker has just freed its own memory.
    armed: bool,
}

/// @brief End of the addresses of the programs that are not position
/// independent. The unpacker works far above.
const LOW: u64 = 1 << 32;

/// @brief Tells whether a system call frees memory.
///
/// @param call The call.
///
/// @return Whether it is `munmap`.
fn frees(call: &Call) -> bool {
    name(call.number) == "munmap"
}

impl Hooks for Stop {
    type Stop = ();

    /// @brief The unpacker gets there with a branch.
    const EVENTS: Events = Events::TRANSFER;

    /// @brief Sees where a branch goes.
    ///
    /// @param transfer The branch.
    ///
    /// @return Whether to go on.
    fn transfer(&mut self, transfer: &Transfer) -> ControlFlow<()> {
        let there = match self.entry {
            Entry::None => false,
            Entry::At(address) => transfer.to == address,
            Entry::Found => self.armed,
        };
        if there {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    }
}

/// @brief Gives the registers in the order of the tracer.
///
/// @param cpu The processor.
///
/// @return The registers.
fn registers(cpu: &Cpu) -> Registers {
    let mut all = [0; 18];
    let general = Gpr::ALL.into_iter().map(|gpr| cpu.gpr(gpr));
    let values = [cpu.rip()].into_iter().chain(general).chain([cpu.rflags()]);
    for (slot, value) in all.iter_mut().zip(values) {
        *slot = value;
    }
    all
}

/// @brief Reads the stack from RSP to its end.
///
/// @param cpu The processor.
///
/// @param space The memory.
///
/// @return The stack.
fn stack(cpu: &Cpu, space: &AddressSpace) -> Stack {
    let start = cpu.gpr(Gpr::Rsp);
    let end = Layout::default().map_window;
    let size = usize::try_from(end.saturating_sub(start)).unwrap_or_default();
    let mut bytes = vec![0; size];
    if space.peek(start, &mut bytes).is_err() {
        bytes.clear();
    }
    Stack { start, bytes }
}

/// @brief Describes the memory without the stack and the place of the vDSO.
///
/// @param space The memory.
///
/// @param vdso The place of the vDSO.
///
/// @return The memory.
fn memory(space: &AddressSpace, vdso: &Range<u64>) -> Memory {
    let mut memory = Memory::default();
    let stack = Layout::default().map_window - STACK_SIZE;
    for mapping in space.mappings() {
        let range = mapping.range.start()..mapping.range.end();
        if range.start >= stack || range == *vdso {
            continue;
        }
        let letter = |access, letter| {
            if mapping.permissions.allow(access) {
                letter
            } else {
                '-'
            }
        };
        let permissions = String::from_iter([
            letter(Access::Read, 'r'),
            letter(Access::Write, 'w'),
            letter(Access::Execute, 'x'),
            match mapping.backing {
                Backing::Shared { .. } => 's',
                _ => 'p',
            },
        ]);
        memory.push(range.clone(), &permissions);
        let mut page = [0; 4096];
        for address in range.step_by(usize::try_from(PAGE_SIZE).unwrap_or(4096)) {
            // What is past the end of a file cannot be read.
            if space.peek(address, &mut page).is_ok() && page.iter().any(|byte| *byte != 0) {
                memory.pages.insert(address, hash(&page));
            }
        }
    }
    memory
}

/// @brief Reads the string at an address.
///
/// @param space The memory.
///
/// @param address The address.
///
/// @return Its bytes in hexadecimal.
fn string(space: &AddressSpace, address: u64) -> String {
    let mut byte = [0];
    if space.peek(address, &mut byte).is_err() {
        return String::new();
    }
    let bytes: Vec<u8> = (address..address.saturating_add(PAGE_SIZE))
        .map_while(|address| space.peek(address, &mut byte).ok().map(|()| byte[0]))
        .take_while(|byte| *byte != 0)
        .collect();
    hexadecimal(&bytes)
}

/// @brief Reads bytes of the program.
///
/// @param space The memory.
///
/// @param address The address.
///
/// @param size How many.
///
/// @return The bytes, or `None` if they cannot be read.
fn bytes(space: &AddressSpace, address: u64, size: u64) -> Option<Vec<u8>> {
    let mut bytes = vec![0; usize::try_from(size).ok().filter(|size| *size < 1 << 30)?];
    space.peek(address, &mut bytes).ok()?;
    Some(bytes)
}

/// @brief Makes the text of some bytes that the tracer only gives as a hash.
///
/// @param bytes The bytes.
///
/// @return The hash.
fn digest(bytes: Option<&[u8]>) -> String {
    bytes.map_or("unreadable".to_owned(), |it| format!("#{:016x}", hash(it)))
}

/// @brief Reads bytes as the tracer does when it prints all of them.
///
/// @param space The memory.
///
/// @param address The address.
///
/// @param size How many.
///
/// @return Those before the first that cannot be read, in hexadecimal.
fn peeked(space: &AddressSpace, address: u64, size: u64) -> String {
    let mut byte = [0];
    let bytes: Vec<u8> = (address..address.saturating_add(size))
        .map_while(|address| space.peek(address, &mut byte).ok().map(|()| byte[0]))
        .collect();
    if bytes.is_empty() && size > 0 {
        return String::new();
    }
    hexadecimal(&bytes)
}

/// @brief Reads the buffers of `readv` or `writev`.
///
/// @param space The memory.
///
/// @param vector Address of the list.
///
/// @param count How many there are.
///
/// @param room The most bytes to read.
///
/// @return The bytes, or `None` if one cannot be read.
fn parts(space: &AddressSpace, vector: u64, count: u64, mut room: u64) -> Option<Vec<u8>> {
    let mut all = Vec::new();
    for index in 0..count.min(1024) {
        let part = bytes(space, vector.checked_add(16 * index)?, 16)?;
        let (words, _) = part.as_chunks::<8>();
        let [address, size] = [words[0], words[1]].map(u64::from_le_bytes);
        let size = size.min(room);
        room -= size;
        if size > 0 {
            all.extend(bytes(space, address, size)?);
        }
    }
    Some(all)
}

/// @brief Finds the structure that a system call fills.
///
/// @param call The call.
///
/// @return Its address and its size, or `None` if there is none.
fn structure(call: &Call) -> Option<(u64, u64)> {
    let [first, second, third, fourth, ..] = call.arguments;
    let (address, size) = match name(call.number) {
        "stat" | "fstat" | "lstat" => (second, 144),
        "rt_sigaction" => (third, 32),
        "rt_sigprocmask" => (third, 8),
        "uname" => (first, 390),
        "gettimeofday" => (first, 16),
        "time" => (first, 8),
        "getrlimit" | "clock_gettime" => (second, 16),
        "prlimit64" => (fourth, 16),
        "arch_prctl" if matches!(first, 0x1003 | 0x1004) => (second, 8),
        _ => return None,
    };
    (address != 0).then_some((address, size))
}

/// @brief Decides what of the answer of a system call is not the same in every
/// machine.
///
/// @param call The call, which did not fail.
///
/// @return A name for it and the parts of the memory: an offset and a size.
/// If there is no part, or it is `time`, so is what it returns. `None` if nothing is.
fn depends(call: &Call) -> Option<(&'static str, Vec<(usize, usize)>)> {
    Some(match name(call.number) {
        "getpid" | "getppid" | "gettid" | "set_tid_address" => {
            ("the numbers of the process", vec![])
        }
        "getuid" | "geteuid" | "getgid" | "getegid" => ("the user that runs the test", vec![]),
        "time" if call.arguments[0] == 0 => ("the time", vec![]),
        "time" => ("the time", vec![(0, 8)]),
        "uname" => ("the names of uname", vec![(0, 390)]),
        "gettimeofday" | "clock_gettime" => ("the time", vec![(0, 16)]),
        "getrandom" => ("the bytes of getrandom", vec![(0, usize::MAX)]),
        "getrlimit" | "prlimit64" => ("the resource limits", vec![(0, 16)]),
        // The device and the inode, the user and the group, and the dates.
        "stat" | "fstat" | "lstat" => (
            "fstat: the device, the inode, the user and the dates",
            vec![(0, 16), (28, 8), (72, 48)],
        ),
        _ => return None,
    })
}

/// @brief Takes from the kernel what depends on the machine in the answer of a
/// system call.
///
/// @param native What the kernel answered to the same call.
///
/// @param made What the emulator did.
///
/// @param cpu The registers. RAX can change.
///
/// @param space The memory.
///
/// @return The name of what was different, or `None` if nothing was taken.
fn adopt_answer(
    native: &Call,
    made: &Call,
    cpu: &mut Cpu,
    space: &mut AddressSpace,
) -> Option<&'static str> {
    let same = native.number == made.number && native.arguments == made.arguments;
    let (value, text) = native.result.as_ref()?;
    let (ours, other) = made.result.as_ref()?;
    let failed = |value: u64| value > (-4096_i64).cast_unsigned();
    if !same || failed(*value) || failed(*ours) || (value, text) == (ours, other) {
        return None;
    }
    let (what, places) = depends(made)?;
    if places.is_empty() || name(made.number) == "time" {
        cpu.set_gpr(Gpr::Rax, *value);
    }
    if places.is_empty() {
        return Some(what);
    }
    let start = structure(made).map_or(made.arguments[0], |(address, _)| address);
    let bytes = from_hexadecimal(text)?;
    for (offset, size) in places {
        let end = offset.saturating_add(size).min(bytes.len());
        let part = bytes.get(offset..end)?;
        space.write(start + offset as u64, part).ok()?;
    }
    Some(what)
}

/// @brief Describes the system call that is about to be made.
///
/// @param cpu The processor.
///
/// @param space The memory.
///
/// @return The call without its result.
fn call(cpu: &Cpu, space: &AddressSpace) -> Call {
    let arguments = [Gpr::Rdi, Gpr::Rsi, Gpr::Rdx, Gpr::R10, Gpr::R8, Gpr::R9];
    let arguments = arguments.map(|gpr| cpu.gpr(gpr));
    let [first, second, third, ..] = arguments;
    let number = cpu.gpr(Gpr::Rax);
    Call {
        number,
        next: cpu.rip(),
        arguments,
        text: match name(number) {
            "open" | "stat" | "lstat" | "readlink" | "memfd_create" => string(space, first),
            "openat" | "readlinkat" => string(space, second),
            "write" => digest(bytes(space, second, third).as_deref()),
            "writev" => digest(parts(space, second, third, u64::MAX).as_deref()),
            "connect" => peeked(space, second, third.min(128)),
            "nanosleep" => peeked(space, first, 16),
            _ => "-".to_owned(),
        },
        result: None,
    }
}

/// @brief Gives the name of a system call.
///
/// @param number Its number.
///
/// @return The name, or nothing if there is no such call.
pub fn name(number: u64) -> &'static str {
    let number = u32::try_from(number).ok();
    number.and_then(syscalls::name).unwrap_or_default()
}

/// @brief Describes what a system call returned.
///
/// @param call The call.
///
/// @param result The value of RAX.
///
/// @param space The memory.
///
/// @return The value, and what it left in memory.
fn result(call: &Call, result: u64, space: &AddressSpace) -> (u64, String) {
    let failed = result > (-4096_i64).cast_unsigned();
    let left = || bytes(space, call.arguments[1], result);
    let [first, second, third, ..] = call.arguments;
    let text = match name(call.number) {
        _ if !failed && structure(call).is_some() => {
            let (address, size) = structure(call).unwrap_or_default();
            peeked(space, address, size)
        }
        "getrandom" if !failed => peeked(space, first, result),
        "readv" if !failed => digest(parts(space, second, third, result).as_deref()),
        "readlink" if !failed => hexadecimal(&left().unwrap_or_default()),
        "read" | "pread64" if !failed => digest(left().as_deref()),
        _ => "-".to_owned(),
    };
    (result, text)
}

/// @brief Runs a program.
///
/// @param input The program.
///
/// @param native What the program did on the kernel. The size of the vDSO comes
/// from there, the values that are not the same in every machine, and where to
/// stop.
///
/// @return What it did.
///
/// @retval `Err(String)` It did not start.
pub fn emulate(input: &Input<'_>, native: &Native) -> Result<Trace, String> {
    let entry = match &native.trace.end {
        End::Entry { registers, .. } => Entry::At(registers[0]),
        _ => Entry::None,
    };
    start(input, native, entry)
}

/// @brief Runs a program up to some place.
///
/// @param input The program.
///
/// @param native What [`emulate`] receives.
///
/// @param entry Where to stop.
///
/// @return What it did.
///
/// @retval `Err(String)` It did not start.
fn start(input: &Input<'_>, native: &Native, entry: Entry) -> Result<Trace, String> {
    let elf = parse(input.file).map_err(|error| error.to_string())?;
    let vdso = &native.vdso;
    let layout = Layout {
        vdso_size: vdso.end - vdso.start,
        ..Layout::default()
    };
    let bytes = |text: &&str| text.as_bytes().to_vec();
    let mut arguments = vec![input.path.as_bytes().to_vec()];
    arguments.extend(input.arguments.iter().map(bytes));
    let environment = input.environment.iter();
    let environment: Vec<Vec<u8>> = environment
        .map(|(name, value)| format!("{name}={value}").into_bytes())
        .collect();
    let started = exec(&Program {
        file: input.file,
        elf: &elf,
        launch: Launch {
            path: input.path.as_bytes(),
            arguments: &arguments,
            environment: &environment,
            random: [0; 16],
        },
        files: &[],
        layout,
        limits: Limits {
            pages: 1 << 16,
            mapping_size: u64::MAX,
            mappings: 4096,
            object_size: u64::MAX,
            objects: 1024,
        },
        output_limit: 1 << 20,
    })
    .map_err(|error| error.to_string())?;
    let mut process = started.process;
    let mut trace = Trace {
        registers: registers(&started.cpu),
        stack: stack(&started.cpu, &started.space),
        calls: Vec::new(),
        adopted: BTreeSet::new(),
        end: End::Exit(0),
    };
    let mut space = started.space;
    adopt(&mut space, &trace.stack, &native.trace.stack)?;
    let mut machine = Machine::new(started.cpu, space, IcedDecoder);
    trace.end = follow(&mut machine, &mut process, &mut trace, native, entry);
    Ok(trace)
}

/// @brief Finds the entry point of the program that another one unpacks: where
/// it goes after it frees its own memory.
///
/// @param input The packed program, which has a fixed address.
///
/// @return The entry point.
///
/// @retval `Err(String)` It does not start, or does not get to it.
pub fn find_entry(input: &Input<'_>) -> Result<u64, String> {
    let nothing = Native {
        randomized: false,
        vdso: 0..Layout::default().vdso_size,
        trace: Trace {
            registers: [0; 18],
            stack: Stack::default(),
            calls: Vec::new(),
            adopted: BTreeSet::new(),
            end: End::Exit(0),
        },
    };
    match start(input, &nothing, Entry::Found)?.end {
        End::Entry { registers, .. } => Ok(registers[0]),
        end => Err(format!("it does not get to an entry point: {end:x?}")),
    }
}

/// @brief Takes from the kernel the values that depend on the machine.
///
/// @param space The memory.
///
/// @param stack The stack of the emulator.
///
/// @param native The one of the kernel. If it does not have the same form,
/// nothing changes and the comparison says it.
///
/// @return Nothing.
///
/// @retval `Err(String)` The stack cannot be written.
fn adopt(space: &mut AddressSpace, stack: &Stack, native: &Stack) -> Result<(), String> {
    let values = free_values(native);
    if values
        .iter()
        .map(|it| it.0)
        .ne(free_values(stack).iter().map(|it| it.0))
    {
        return Ok(());
    }
    for (address, size) in values {
        let start = usize::try_from(address.saturating_sub(native.start)).ok();
        let bytes = start.and_then(|start| native.bytes.get(start..start.checked_add(size)?));
        space
            .write(address, bytes.unwrap_or_default())
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// @brief Runs a program that has started.
///
/// @param machine The machine.
///
/// @param process The process.
///
/// @param trace Receives the system calls, and what was taken from the kernel.
///
/// @param native What the program did on the kernel.
///
/// @param entry Where to stop.
///
/// @return How it ended.
fn follow(
    machine: &mut Machine<IcedDecoder>,
    process: &mut Process,
    trace: &mut Trace,
    native: &Native,
    entry: Entry,
) -> End {
    let mut budget = Budget::new(MOST_INSTRUCTIONS);
    let mut armed = false;
    let calls = &mut trace.calls;
    loop {
        match machine.run(&mut budget, &mut Stop { entry, armed }) {
            Exit::Syscall => {
                let mut made = call(machine.cpu(), machine.space());
                let (cpu, space) = machine.parts_mut();
                let flow = dispatch(cpu, space, process);
                if flow.is_continue() {
                    made.result = Some(result(&made, cpu.gpr(Gpr::Rax), space));
                    let same = native.trace.calls.get(calls.len());
                    let what = same.and_then(|call| adopt_answer(call, &made, cpu, space));
                    if what.is_some() {
                        made.result = Some(result(&made, cpu.gpr(Gpr::Rax), space));
                        trace.adopted.extend(what);
                    }
                }
                calls.push(made);
                // The last call of the unpacker frees its own memory, from a
                // place inside the program that it has written.
                armed = machine.cpu().rip() < LOW && calls.last().is_some_and(frees);
                match flow {
                    ControlFlow::Continue(()) => {}
                    ControlFlow::Break(syscalls::End::Exit { code }) => return End::Exit(code),
                    ControlFlow::Break(end) => return End::Stopped(format!("{end:?}")),
                }
            }
            Exit::Slice => {}
            Exit::Hook(()) => {
                return End::Entry {
                    registers: registers(machine.cpu()),
                    stack: stack(machine.cpu(), machine.space()),
                    memory: memory(machine.space(), &native.vdso),
                };
            }
            Exit::Exception(exception) => return End::Killed(Signal::of(&exception).number()),
            Exit::Unsupported { mnemonic, .. } => {
                let address = machine.cpu().rip();
                return End::Unsupported(format!("{mnemonic} at {address:#x}"));
            }
            Exit::Limit(limit) => return End::Stopped(limit.to_string()),
        }
    }
}
