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

use std::ops::ControlFlow;

use tailjump_core::cpu::Cpu;
use tailjump_core::inst::Gpr;
use tailjump_core::mem::{
    Access, AddressSpace, Backing, Limits, Overlap, PAGE_SIZE, PageRange, Permissions,
};
use tailjump_linux::binfmt::Layout;
use tailjump_linux::process::{Process, Stream, UnknownCalls};
use tailjump_linux::syscalls::{End, dispatch};

/// @brief First address of the memory.
pub const MEMORY: u64 = 0x10_0000;

/// @brief The most bytes that the process can write.
pub const OUTPUT_LIMIT: usize = 0x5000;

/// @brief What each page of the memory is: `Some` with its permissions, or
/// nothing.
const PAGES: [Option<Permissions>; 5] = [
    Some(Permissions::READ),
    Some(Permissions::READ.union(Permissions::WRITE)),
    None,
    Some(Permissions::NONE),
    Some(Permissions::READ.union(Permissions::EXECUTE)),
];

/// @brief Tells which byte is at an address that the process can read.
///
/// @param address Any address.
///
/// @return The byte, or `None` if it cannot be read.
fn readable(address: u64) -> Option<u8> {
    let page = address.checked_sub(MEMORY)? / PAGE_SIZE;
    let permissions = (*PAGES.get(usize::try_from(page).ok()?)?)?;
    permissions
        .allow(Access::Read)
        .then(|| address.to_le_bytes()[0] ^ address.to_le_bytes()[1])
}

/// @brief Makes the memory that [`PAGES`] describes.
///
/// @return The memory.
pub fn memory() -> AddressSpace {
    let limits = Limits {
        pages: 64,
        mapping_size: u64::MAX,
        mappings: 16,
        object_size: 0,
        objects: 0,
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
        let bytes: Vec<u8> = (start..start + PAGE_SIZE)
            .map(|address| address.to_le_bytes()[0] ^ address.to_le_bytes()[1])
            .collect();
        space.write(start, &bytes).expect("it is writable");
        space.protect(range, permissions).expect("it is mapped");
    }
    space
}

/// @brief What `write` has to do, worked out one byte at a time.
///
/// @param arguments The descriptor, the address and the count.
///
/// @return The stream and the bytes.
///
/// @retval `Err(i64)` The negative error number.
fn expected_write(arguments: [u64; 3]) -> Result<(Stream, Vec<u8>), i64> {
    let [descriptor, address, count] = arguments;
    let stream = match descriptor % (1 << 32) {
        1 => Stream::Stdout,
        2 => Stream::Stderr,
        _ => return Err(-9),
    };
    let end = u128::from(address) + u128::from(count);
    if end > 0x7fff_ffff_f000 {
        return Err(-14);
    }
    let bytes: Vec<u8> = (address..address + count).map_while(readable).collect();
    if bytes.is_empty() && count > 0 {
        return Err(-14);
    }
    Ok((stream, bytes))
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

/// @brief Makes one system call and checks the registers, the memory, the output
/// and the answer.
///
/// @param space The memory, from [`memory`].
///
/// @param process The process.
///
/// @param strict Whether the process was made strict.
///
/// @param number What RAX has.
///
/// @param arguments The six arguments.
///
/// @return Whether the program continues.
pub fn check(
    space: &mut AddressSpace,
    process: &mut Process,
    strict: bool,
    number: u64,
    arguments: [u64; 6],
) -> ControlFlow<End> {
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
    let (before, written, unknown) = (
        cpu.clone(),
        everything(process),
        process.unknown_calls().total(),
    );

    let flow = dispatch(&mut cpu, space, process);

    let result = cpu.gpr(Gpr::Rax);
    cpu.set_gpr(Gpr::Rax, number);
    assert_eq!(cpu, before, "only RAX changes");
    let output = everything(process);
    assert!(output.len() <= OUTPUT_LIMIT);
    assert!(output.starts_with(&written), "the output only grows");
    let added = &output[written.len()..];
    let known = matches!(number % (1 << 32), 1 | 60 | 231);
    let calls = process.unknown_calls();
    assert_eq!(calls.total(), unknown + u64::from(!known));
    assert!(calls.first().len() <= UnknownCalls::KEPT);
    match number % (1 << 32) {
        1 => {
            let [descriptor, address, count, ..] = arguments;
            match expected_write([descriptor, address, count]) {
                Err(error) => {
                    assert_eq!(flow, ControlFlow::Continue(()));
                    assert_eq!(result.cast_signed(), error);
                    assert_eq!(added, []);
                }
                Ok((stream, bytes)) => {
                    let room = OUTPUT_LIMIT - written.len();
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
        60 | 231 => {
            let code = arguments[0].to_le_bytes()[0];
            assert_eq!(flow, ControlFlow::Break(End::Exit { code }));
        }
        _ if strict => assert!(matches!(flow, ControlFlow::Break(End::Unknown(_)))),
        _ => {
            assert_eq!(flow, ControlFlow::Continue(()));
            assert_eq!(result.cast_signed(), -38);
        }
    }
    flow
}
