/*
 * @file calls.rs
 * @brief Makes any system call and checks what must always hold.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Makes any system call and checks what must always hold.
//!
//! The fuzz target `syscall` uses this file too.

use std::collections::BTreeMap;
use std::ops::ControlFlow;

use tailjump_core::cpu::Cpu;
use tailjump_core::inst::{Gpr, Segment};
use tailjump_core::mem::{
    Access, AddressSpace, Backing, Limits, Overlap, PAGE_SIZE, PageId, PageRange, Permissions,
};
use tailjump_linux::binfmt::Layout;
use tailjump_linux::description::{describe, execution};
use tailjump_linux::effects::{Effect, Observer};
use tailjump_linux::files::{Files, MissingFiles};
use tailjump_linux::network::NetworkRequests;
use tailjump_linux::process::{Call, Process, Stream, UnknownCalls};
use tailjump_linux::syscalls::{End, dispatch_with, name};

/// @brief First address of the memory.
pub const MEMORY: u64 = 0x10_0000;

/// @brief The most bytes that the process can write.
pub const OUTPUT_LIMIT: usize = 0x5000;

/// @brief The numbers of the system calls that there are, and one that is not.
pub const NUMBERS: [u64; 53] = [
    0, 1, 2, 3, 4, 5, 6, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 20, 25, 26, 35, 39, 41, 42, 44, 59,
    60, 63, 77, 89, 96, 97, 101, 102, 104, 107, 108, 110, 158, 186, 201, 218, 228, 230, 231, 257,
    267, 273, 302, 318, 319, 322, 5000,
];

/// @brief `writev`, which writes to the outputs as `write` does.
const WRITEV: u64 = 20;

/// @brief `mremap`. With some flags it is a call that there is not.
const MREMAP: u64 = 25;

/// @brief `ptrace`. With another request than `PTRACE_TRACEME`, which is 0, it
/// is a call that there is not.
const PTRACE: u64 = 101;

/// @brief What each page of the memory is: `Some` with its permissions, or
/// nothing.
const PAGES: [Option<Permissions>; 6] = [
    Some(Permissions::READ),
    Some(Permissions::READ.union(Permissions::WRITE)),
    None,
    Some(Permissions::NONE),
    Some(Permissions::READ.union(Permissions::EXECUTE)),
    // The one with the paths.
    Some(Permissions::READ),
];

/// @brief The paths at the start of the last page, [`PATH_ROOM`] bytes each.
pub const PATHS: [&[u8]; 7] = [
    b"/proc/self/exe",
    b"/proc/self/status",
    b"/bin/program",
    b"notes",
    b"/etc/passwd",
    b"../../x/",
    b"",
];

/// @brief Address of the first path.
pub const FIRST_PATH: u64 = MEMORY + 5 * PAGE_SIZE;

/// @brief A range without addresses.
const NOTHING: (u64, u64) = (0, 0);

/// @brief Where the heap starts.
const HEAP: u64 = MEMORY + 8 * PAGE_SIZE;

/// @brief Distance between two paths.
pub const PATH_ROOM: u64 = 32;

/// @brief The byte that the memory has at the start.
///
/// @param address The address.
///
/// @return The byte.
fn filler(address: u64) -> u8 {
    address.to_le_bytes()[0] ^ address.to_le_bytes()[1]
}

/// @brief Makes the memory that [`PAGES`] describes.
///
/// @return The memory.
pub fn memory() -> AddressSpace {
    let limits = Limits {
        pages: 64,
        mapping_size: u64::MAX,
        mappings: 16,
        object_size: u64::MAX,
        objects: 6,
    };
    let bounds = Layout::default().bounds().expect("usable addresses");
    let mut space = AddressSpace::new(bounds, limits);
    for (page, permissions) in (0..).zip(PAGES) {
        let start = MEMORY + page * PAGE_SIZE;
        let range = PageRange::new(start, PAGE_SIZE).expect("a page");
        let Some(permissions) = permissions else {
            continue;
        };
        let writable = Permissions::READ.union(Permissions::WRITE);
        space
            .map(range, writable, Backing::Anonymous, Overlap::Refuse)
            .expect("it is free");
        let mut bytes: Vec<u8> = (start..start + PAGE_SIZE).map(filler).collect();
        if start == FIRST_PATH {
            for (path, room) in PATHS.iter().zip(bytes.chunks_mut(32)) {
                room.fill(0);
                room[..path.len()].copy_from_slice(path);
            }
        }
        space.write(start, &bytes).expect("it is writable");
        space.protect(range, permissions).expect("it is mapped");
    }
    space
}

/// @brief What a descriptor is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Open {
    /// @brief The standard input.
    Input,
    /// @brief An output.
    Output(Stream),
    /// @brief Anything else.
    File,
}

/// @brief A process with its memory, and what the test knows about it.
pub struct Session {
    /// @brief The memory.
    space: AddressSpace,
    /// @brief The process.
    process: Process,
    /// @brief Whether it was made strict.
    strict: bool,
    /// @brief The descriptors.
    open: BTreeMap<u64, Open>,
    /// @brief The program break.
    program_break: u64,
}

/// @brief What a call told.
struct Told(Vec<Effect>);

impl Observer for Told {
    /// @brief Keeps a change.
    ///
    /// @param _call The call.
    ///
    /// @param effect The change.
    fn observe(&mut self, _call: &Call, effect: &Effect) {
        self.0.push(*effect);
    }
}

/// @brief Checks that a call told every change that it made to the pages near
/// [`MEMORY`].
///
/// @param before The memory before it.
///
/// @param after The memory after it.
///
/// @param effects What it told.
fn check_effects(before: &AddressSpace, after: &AddressSpace, effects: &[Effect]) {
    for address in (0..64).map(|page| MEMORY + page * PAGE_SIZE) {
        let access = |space: &AddressSpace| space.mapping_at(address).map(|it| it.permissions);
        let mapped = |effect: &Effect| match effect {
            Effect::Map { range, .. } | Effect::Unmap { range } | Effect::Protect { range, .. } => {
                range.contains(address)
            }
            _ => false,
        };
        let moved = effects.iter().any(mapped);
        assert!(moved || access(before) == access(after), "{address:#x}");
        let (Ok(old), Ok(new)) = (before.page_at(address), after.page_at(address)) else {
            continue;
        };
        let written = effects.iter().any(|effect| match effect {
            Effect::Write { span, .. } => span.version.page == new.page,
            Effect::Resize { object, .. } => {
                matches!(new.page, PageId::Object { object: other, .. } if other == *object)
            }
            _ => false,
        });
        assert!(moved || written || old == new, "{address:#x}");
    }
}

/// @brief What must hold about the memory after a call.
///
/// @param before The memory before it.
///
/// @param after The memory after it.
///
/// @param changed The two ranges that the call can have changed.
fn check_mappings(before: &AddressSpace, after: &AddressSpace, changed: [(u64, u64); 2]) {
    let ends = |space: &AddressSpace| {
        let mappings = space.mappings();
        mappings
            .flat_map(|mapping| [mapping.range.start(), mapping.range.end()])
            .collect::<Vec<_>>()
    };
    // Nothing changes between two of these addresses.
    let after_each = changed.map(|(_, end)| end).to_vec();
    let mut places = [ends(before), ends(after), after_each].concat();
    places.retain(|address| {
        let mut ranges = changed.iter();
        ranges.all(|(start, end)| address < start || address >= end)
    });
    for address in places {
        let access = |space: &AddressSpace| space.mapping_at(address).map(|it| it.permissions);
        assert_eq!(access(before), access(after), "{address:#x}");
    }
}

/// @brief What `write` has to do with an output, worked out one byte at a time.
///
/// @param space The memory.
///
/// @param address The address.
///
/// @param count The count.
///
/// @return The first bytes, up to one more than the limit of the output.
///
/// @retval `Err(i64)` The negative error number.
fn expected_write(space: &AddressSpace, address: u64, count: u64) -> Result<Vec<u8>, i64> {
    let end = u128::from(address) + u128::from(count);
    if end > 0x7fff_ffff_f000 {
        return Err(-14);
    }
    let bytes: Vec<u8> = (address..address + count)
        .take(OUTPUT_LIMIT + 1)
        .map_while(|address| {
            let mut byte = [0];
            space.read(address, &mut byte).ok().map(|()| byte[0])
        })
        .collect();
    if bytes.is_empty() && count > 0 {
        return Err(-14);
    }
    Ok(bytes)
}

/// @brief Gives all that a process wrote, one byte at a time.
///
/// @param process The process.
///
/// @return The stream of each byte, and the byte.
fn everything(process: &Process) -> Vec<(Stream, u8)> {
    let pieces = process.output().pieces();
    pieces
        .flat_map(|(stream, bytes)| bytes.iter().map(move |byte| (stream, *byte)))
        .collect()
}

/// @brief Says whether there is a system call with these arguments.
///
/// @param number The number.
///
/// @param first The first argument.
///
/// @param not_counted Whether the process did not count it as unknown, which is
/// believed for `mremap`.
///
/// @return Whether there is.
fn is_known(number: u64, first: u64, not_counted: bool) -> bool {
    match number {
        5000 => false,
        MREMAP => not_counted,
        PTRACE => first == 0,
        _ => NUMBERS.contains(&number),
    }
}

impl Session {
    /// @brief Starts a process with two files: its program and `/bin/notes`.
    ///
    /// @param strict Whether an unknown system call ends it.
    ///
    /// @return The session.
    pub fn new(strict: bool) -> Self {
        let mut space = memory();
        let mut object = |content| space.create_object(content).expect("there is room");
        let files = Files::new(b"/bin/program", object(b"\x7fELF and more"));
        let files = files.with(b"notes", object(&[b'n'; 5000]));
        let process = Process::new(OUTPUT_LIMIT)
            .with_addresses(Layout::default(), HEAP)
            .with_files(files.expect("a valid path"))
            .with_strict_calls(strict);
        Self {
            space,
            process,
            strict,
            open: BTreeMap::from([
                (0, Open::Input),
                (1, Open::Output(Stream::Stdout)),
                (2, Open::Output(Stream::Stderr)),
            ]),
            program_break: HEAP,
        }
    }

    /// @brief Counts the pages that are mapped.
    ///
    /// @return How many there are.
    pub fn mapped_pages(&self) -> u64 {
        let mappings = self.space.mappings();
        mappings.map(|it| it.range.size() / PAGE_SIZE).sum()
    }

    /// @brief Makes one system call and checks the registers, the memory, the
    /// output and the answer.
    ///
    /// @param number What RAX has.
    ///
    /// @param arguments The six arguments.
    ///
    /// @return Whether the program continues.
    pub fn check(&mut self, number: u64, arguments: [u64; 6]) -> ControlFlow<End> {
        let mut cpu = Cpu::new();
        for (register, value) in (0..).zip(Gpr::ALL) {
            cpu.set_gpr(value, 0x1111 * register);
        }
        let registers = [Gpr::Rdi, Gpr::Rsi, Gpr::Rdx, Gpr::R10, Gpr::R8, Gpr::R9];
        for (register, value) in registers.into_iter().zip(arguments) {
            cpu.set_gpr(register, value);
        }
        cpu.set_gpr(Gpr::Rax, number);
        cpu.set_rip(0x40_1002);
        let before = cpu.clone();
        let space = self.space.clone();
        let written = everything(&self.process);
        let pages = self.mapped_pages();
        let unknown = self.process.unknown_calls().total();

        assert!(describe(&Call::of(&cpu), &self.space).len() <= 6);

        let mut told = Told(Vec::new());
        let flow = dispatch_with(&mut cpu, &mut self.space, &mut self.process, &mut told);
        check_effects(&space, &self.space, &told.0);

        let result = cpu.gpr(Gpr::Rax);
        cpu.set_gpr(Gpr::Rax, number);
        let mut expected = before.clone();
        match number % (1 << 32) {
            // arch_prctl
            158 => {
                for segment in [Segment::Fs, Segment::Gs] {
                    let base = cpu.segment_base(segment);
                    assert!(base < 0x7fff_ffff_f000);
                    expected.set_segment_base(segment, base);
                }
            }
            // nanosleep and clock_nanosleep
            35 | 230 => {
                assert!(cpu.time_stamp() >= before.time_stamp());
                expected.set_time_stamp(cpu.time_stamp());
            }
            _ => {}
        }
        assert_eq!(cpu, expected, "only RAX changes");
        let limits = self.space.limits();
        assert!(self.space.pages_in_use() <= limits.pages);
        assert!(self.space.mappings().count() <= limits.mappings);
        assert!(self.process.files().missing().first().len() <= MissingFiles::KEPT);
        assert!(self.process.network().first().len() <= NetworkRequests::KEPT);
        let number = number % (1 << 32);
        let calls = self.process.unknown_calls();
        let known = is_known(number, arguments[0], calls.total() == unknown);
        assert_eq!(calls.total(), unknown + u64::from(!known));
        assert!(calls.first().len() <= UnknownCalls::KEPT);

        let output = everything(&self.process);
        assert!(output.len() <= OUTPUT_LIMIT);
        assert!(output.starts_with(&written), "the output only grows");
        let added = &output[written.len()..];
        let stream = match self.open.get(&(arguments[0] % (1 << 32))) {
            Some(Open::Output(stream)) if matches!(number, 1 | WRITEV) => Some(*stream),
            _ => None,
        };
        if let Some(stream) = stream
            && number == WRITEV
        {
            assert!(added.iter().all(|(to, _)| *to == stream));
            match flow {
                ControlFlow::Continue(()) => {
                    assert_eq!(
                        result.cast_signed().max(0).unsigned_abs(),
                        added.len() as u64
                    );
                }
                ControlFlow::Break(end) => assert_eq!(end, End::OutputLimit),
            }
            return flow;
        }
        if let Some(stream) = stream {
            let room = OUTPUT_LIMIT - written.len();
            let expected = expected_write(&space, arguments[1], arguments[2]);
            check_write(flow, result, (stream, added), room, &expected);
            return flow;
        }
        assert_eq!(added, []);

        match flow {
            ControlFlow::Continue(()) => {
                let failed = result.cast_signed() < 0;
                assert!(!failed || self.mapped_pages() == pages);
                self.check_result(&space, number, arguments, result);
            }
            ControlFlow::Break(End::Exit { code }) => {
                assert!(matches!(number, 60 | 231));
                assert_eq!(code, arguments[0].to_le_bytes()[0]);
            }
            ControlFlow::Break(End::Executed(call)) => {
                assert!(matches!(number, 59 | 322));
                assert_ne!(execution(&call, &self.space).path.bytes, b"");
            }
            ControlFlow::Break(End::Unknown(_)) => assert!(self.strict && !known),
            // The memory of the emulator can end at any time.
            ControlFlow::Break(End::Memory(_)) => assert!(known),
            ControlFlow::Break(end) => panic!("{end:?}"),
        }
        flow
    }

    /// @brief Checks what a call returned and what it did to the memory and to
    /// the descriptors.
    ///
    /// @param before The memory before it.
    ///
    /// @param number The number.
    ///
    /// @param arguments The arguments.
    ///
    /// @param result The value of RAX.
    fn check_result(
        &mut self,
        before: &AddressSpace,
        number: u64,
        arguments: [u64; 6],
        result: u64,
    ) {
        let failed = result.cast_signed() < 0;
        if failed {
            assert!(result.cast_signed() > -4096, "{result:#x}");
        }
        let [first, second, third, ..] = arguments;
        let name = u32::try_from(number).ok().and_then(name).unwrap_or("");
        let round = |size: u64| size.next_multiple_of(PAGE_SIZE);
        let changed = match name {
            "mmap" if !failed => {
                let end = result + round(second);
                assert!(result >= 0x1_0000 && end <= 0x7fff_ffff_f000);
                assert_eq!(result % PAGE_SIZE, 0);
                let range = PageRange::new(result, round(second)).expect("whole pages");
                let mapped = self.space.mapping_at(result).expect("it is mapped");
                assert_eq!(mapped.range.intersection(&range), Some(range));
                assert_eq!(mapped.permissions.allow(Access::Write), third & 2 != 0);
                assert_eq!(mapped.permissions.allow(Access::Execute), third & 4 != 0);
                [(result, end), NOTHING]
            }
            "mremap" if !failed => {
                let end = result + round(third);
                let range = PageRange::new(result, round(third)).expect("whole pages");
                let mapped = self.space.mapping_at(result).expect("it is mapped");
                assert!(result == first || mapped.range.intersection(&range) == Some(range));
                [
                    (first, first + round(second).max(round(third))),
                    (result, end),
                ]
            }
            "munmap" if !failed => {
                let end = first + round(second);
                let left = self.space.mappings().any(|mapping| {
                    let range = mapping.range;
                    range.start() < end && range.end() > first
                });
                assert!(!left, "something is still there");
                [(first, end), NOTHING]
            }
            // It can fail in the middle.
            "mprotect" => {
                let end = first.saturating_add(second).saturating_add(4096);
                [(first, end), NOTHING]
            }
            "brk" => {
                let larger = result.max(self.program_break);
                self.program_break = result;
                assert!(result >= HEAP);
                [(HEAP, round(larger)), NOTHING]
            }
            _ => [NOTHING; 2],
        };
        check_mappings(before, &self.space, changed);
        let descriptor = first % (1 << 32);
        match name {
            "open" | "openat" | "memfd_create" | "socket" if !failed => {
                let free = (0..1024).find(|number| !self.open.contains_key(number));
                assert_eq!(Some(result), free);
                self.open.insert(result, Open::File);
            }
            "close" => {
                let was = self.open.remove(&descriptor);
                let expected = if was.is_some() { 0 } else { -9 };
                assert_eq!(result.cast_signed(), expected);
            }
            "read" | "write" | "pread64" if !failed => {
                assert!(self.open.contains_key(&descriptor));
                assert!(result <= third);
            }
            "" => assert_eq!(result.cast_signed(), -38),
            _ => {}
        }
        if !NUMBERS.contains(&number) || number == 5000 {
            assert_eq!(result.cast_signed(), -38);
        }
    }
}

/// @brief Checks a call to `write` with an output.
///
/// @param flow Whether the program continues.
///
/// @param result The value of RAX.
///
/// @param added The stream, and what the output has now that it did not have.
///
/// @param room What fitted in the output.
///
/// @param expected What [`expected_write`] says.
fn check_write(
    flow: ControlFlow<End>,
    result: u64,
    (stream, added): (Stream, &[(Stream, u8)]),
    room: usize,
    expected: &Result<Vec<u8>, i64>,
) {
    match expected {
        Err(error) => {
            assert_eq!(flow, ControlFlow::Continue(()));
            assert_eq!(result.cast_signed(), *error);
            assert_eq!(added, []);
        }
        Ok(bytes) => {
            let kept = bytes.iter().take(room).map(|byte| (stream, *byte));
            assert!(kept.eq(added.iter().copied()));
            if bytes.len() > room {
                assert_eq!(flow, ControlFlow::Break(End::OutputLimit));
            } else {
                assert_eq!(flow, ControlFlow::Continue(()));
                assert_eq!(result, bytes.len() as u64);
            }
        }
    }
}
