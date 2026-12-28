/*
 * @file description.rs
 * @brief What a system call asks for, in words.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief What a system call asks for, in words.
//!
//! [`describe`] looks at the registers and the memory of a call that was not
//! answered yet, and gives a name and a meaning to each argument: a path, some
//! flags, the address of a socket. It has the calls that say what a program
//! does, whether the simulated kernel answers them or not, so a program that
//! asks for the network is understood without giving it one.
//!
//! Nothing is changed, and what is copied from the memory has a limit.
//!
//! ```
//! use tailjump_core::cpu::Cpu;
//! use tailjump_core::inst::Gpr;
//! use tailjump_core::mem::{AddressSpace, Limits};
//! use tailjump_linux::binfmt::Layout;
//! use tailjump_linux::description::{Meaning, describe};
//! use tailjump_linux::process::Call;
//!
//! let limits = Limits { pages: 1, mapping_size: 0, mappings: 0, object_size: 0, objects: 0 };
//! let bounds = Layout::default().bounds().ok_or("no usable address")?;
//! let space = AddressSpace::new(bounds, limits);
//!
//! // socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC, 0)
//! let mut cpu = Cpu::new();
//! cpu.set_gpr(Gpr::Rax, 41);
//! cpu.set_gpr(Gpr::Rdi, 2);
//! cpu.set_gpr(Gpr::Rsi, 0x8_0001);
//! let arguments = describe(&Call::of(&cpu), &space);
//! assert_eq!(arguments[0].name, "domain");
//! assert_eq!(arguments[0].meaning, Meaning::Flags("AF_INET".into()));
//! assert_eq!(arguments[1].meaning, Meaning::Flags("SOCK_STREAM|SOCK_CLOEXEC".into()));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod errors;
mod names;
mod table;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt::Write as _;

use tailjump_core::mem::{Access, AddressSpace};

pub use errors::error_name;
use names::Names;

pub use crate::network::SocketAddress;
use crate::process::Call;
use crate::syscalls;

/// @brief The most bytes that are shown of a path. The kernel takes 4095, which
/// would let a program fill a report.
const PATH: usize = 512;

/// @brief The most bytes that are shown of what a program sends or writes.
const DATA: usize = 64;

/// @brief The most strings of a list that are shown.
const STRINGS: usize = 32;

/// @brief The most bytes that are shown of each one.
const STRING: usize = 256;

/// @brief The most pieces of a list that are read, `UIO_MAXIOV`.
const PIECES: u64 = 1024;

/// @brief Size of `struct sockaddr_storage`, the largest address of a socket.
const SOCKET_ADDRESS: usize = 128;

/// @brief An argument of a system call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Argument {
    /// @brief Its name in the manual of Linux.
    pub name: &'static str,
    /// @brief The value of the register.
    pub value: u64,
    /// @brief What it means.
    pub meaning: Meaning,
}

/// @brief What an argument means. The bytes are those of the program, not
/// escaped.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Meaning {
    /// @brief An address, or something that is not known. The value says it all.
    Plain,
    /// @brief A number.
    Number(i64),
    /// @brief Permissions of a file, which are written in octal.
    Mode(u32),
    /// @brief One name or several with a bar in between, and in hexadecimal what
    /// has no name.
    Flags(String),
    /// @brief A path.
    Path(Text),
    /// @brief The strings of a list that ends in a null pointer.
    Strings {
        /// @brief The first ones.
        strings: Vec<Text>,
        /// @brief Whether there are more.
        more: bool,
    },
    /// @brief Bytes that the program gives.
    Data(Text),
    /// @brief The address of a socket.
    Socket(SocketAddress),
    /// @brief A length of time, or a moment of a clock.
    Time {
        /// @brief The seconds.
        seconds: i64,
        /// @brief The nanoseconds, which are not valid from 1,000,000,000.
        nanoseconds: i64,
    },
    /// @brief It is the address of one of these things, and cannot be read.
    Unreadable,
}

/// @brief Bytes of the memory of the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text {
    /// @brief The first ones.
    pub bytes: Vec<u8>,
    /// @brief Whether there are more.
    pub more: bool,
}

/// @brief How to read an argument.
#[derive(Debug, Clone, Copy)]
enum Kind {
    /// @brief An address of something that is not shown.
    Pointer,
    /// @brief An `int`.
    Int,
    /// @brief A number of 64 bits without sign.
    Size,
    /// @brief A number of 64 bits with sign.
    Offset,
    /// @brief The permissions of a file.
    Mode,
    /// @brief A path.
    Path,
    /// @brief An `int` with names.
    Named(&'static Names),
    /// @brief A list of strings.
    Strings,
    /// @brief Bytes. The number is the index of the argument with their size.
    Data(usize),
    /// @brief The address of a socket. The number is the index of its size.
    Socket(usize),
    /// @brief The address of a `struct timespec` that the program gives.
    Time,
    /// @brief Bytes in several pieces. The number is the index of the argument
    /// that says how many pieces there are.
    Pieces(usize),
}

/// @brief Describes the arguments of a system call.
///
/// @param call The call, before it is answered.
///
/// @param space The memory of the program.
///
/// @return The arguments. If the call is not one of those that are described,
/// they are the six registers, although most calls use fewer.
#[must_use]
pub fn describe(call: &Call, space: &AddressSpace) -> Vec<Argument> {
    let name = syscalls::name(call.number).unwrap_or_default();
    let known = table::ARGUMENTS.iter().find(|(known, _)| *known == name);
    let Some((_, kinds)) = known else {
        let names = ["rdi", "rsi", "rdx", "r10", "r8", "r9"];
        let arguments = names.into_iter().zip(call.arguments);
        return arguments
            .map(|(name, value)| Argument {
                name,
                value,
                meaning: Meaning::Plain,
            })
            .collect();
    };
    kinds
        .iter()
        .zip(call.arguments)
        .map(|((name, kind), value)| Argument {
            name,
            value,
            meaning: meaning(*kind, value, call, space),
        })
        .collect()
}

/// @brief What a program asked to execute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Execution {
    /// @brief The path. For the file of a descriptor it is `/dev/fd/N`, as the
    /// kernel calls it.
    pub path: Text,
    /// @brief The arguments, the name of the program first.
    pub arguments: Vec<Text>,
    /// @brief Whether there are more.
    pub more: bool,
}

/// @brief Finds out what a call to `execve` or `execveat` asks for.
///
/// @param call The call, of [`End::Executed`](crate::syscalls::End::Executed).
///
/// @param space The memory of the program.
///
/// @return What it asks for. What cannot be read is empty.
#[must_use]
pub fn execution(call: &Call, space: &AddressSpace) -> Execution {
    let mut execution = Execution {
        path: Text {
            bytes: Vec::new(),
            more: false,
        },
        arguments: Vec::new(),
        more: false,
    };
    for argument in describe(call, space) {
        match (argument.name, argument.meaning) {
            (_, Meaning::Path(path)) => execution.path = path,
            ("argv", Meaning::Strings { strings, more }) => {
                execution.arguments = strings;
                execution.more = more;
            }
            _ => {}
        }
    }
    if execution.path.bytes.is_empty() {
        let [descriptor, ..] = call.arguments;
        let path = format!("/dev/fd/{}", descriptor & 0xffff_ffff);
        execution.path.bytes = path.into_bytes();
    }
    execution
}

/// @brief Finds out what an argument means.
///
/// @param kind How to read it.
///
/// @param value Its value.
///
/// @param call The call.
///
/// @param space The memory of the program.
///
/// @return The meaning.
fn meaning(kind: Kind, value: u64, call: &Call, space: &AddressSpace) -> Meaning {
    let [a, b, c, d, ..] = value.to_le_bytes();
    let half = u32::from_le_bytes([a, b, c, d]);
    let size = |index| call.arguments.get(index).copied().unwrap_or(0);
    // A null pointer is often a way to say that there is nothing.
    let pointed = matches!(
        kind,
        Kind::Path | Kind::Strings | Kind::Data(_) | Kind::Socket(_) | Kind::Time | Kind::Pieces(_)
    );
    if pointed && value == 0 {
        return Meaning::Plain;
    }
    let read = match kind {
        Kind::Pointer => Some(Meaning::Plain),
        Kind::Int => Some(Meaning::Number(half.cast_signed().into())),
        Kind::Size => Some(i64::try_from(value).map_or(Meaning::Plain, Meaning::Number)),
        Kind::Offset => Some(Meaning::Number(value.cast_signed())),
        Kind::Mode => Some(Meaning::Mode(half)),
        Kind::Named(names) => Some(Meaning::Flags(names.write(half))),
        Kind::Path => string(space, value, PATH).map(Meaning::Path),
        Kind::Strings => strings(space, value),
        Kind::Data(index) => data(space, value, size(index)).map(Meaning::Data),
        Kind::Socket(index) => socket(space, value, size(index)).map(Meaning::Socket),
        Kind::Time => time(space, value),
        Kind::Pieces(index) => pieces(space, value, size(index)).map(Meaning::Data),
    };
    read.unwrap_or(Meaning::Unreadable)
}

/// @brief Reads bytes, as many as there are.
///
/// @param space The memory.
///
/// @param address Address of the first one.
///
/// @param most The most bytes.
///
/// @return The bytes. `None` if the first one cannot be read.
fn prefix(space: &AddressSpace, address: u64, most: usize) -> Option<Vec<u8>> {
    let wanted = u64::try_from(most).unwrap_or(u64::MAX);
    let readable = space.accessible_prefix(address, wanted, Access::Read);
    let mut bytes = vec![0; usize::try_from(readable).ok()?.min(most)];
    space.read(address, &mut bytes).ok()?;
    (most == 0 || !bytes.is_empty()).then_some(bytes)
}

/// @brief Reads a string that ends in a NUL.
///
/// @param space The memory.
///
/// @param address Its address.
///
/// @param most The most bytes that are read.
///
/// @return The string. `None` if it cannot be read to its end or to the limit.
fn string(space: &AddressSpace, address: u64, most: usize) -> Option<Text> {
    let mut bytes = prefix(space, address, most)?;
    let end = bytes.iter().position(|byte| *byte == 0);
    if end.is_none() && bytes.len() < most {
        return None;
    }
    bytes.truncate(end.unwrap_or(most));
    let more = end.is_none();
    Some(Text { bytes, more })
}

/// @brief Reads a list of strings.
///
/// @param space The memory.
///
/// @param address Address of the first pointer.
///
/// @return The strings. `None` if one of them or a pointer cannot be read.
fn strings(space: &AddressSpace, address: u64) -> Option<Meaning> {
    let mut strings = Vec::new();
    let mut next = address;
    loop {
        let mut pointer = [0; 8];
        space.read(next, &mut pointer).ok()?;
        let pointer = u64::from_le_bytes(pointer);
        let more = pointer != 0 && strings.len() >= STRINGS;
        if pointer == 0 || more {
            return Some(Meaning::Strings { strings, more });
        }
        strings.push(string(space, pointer, STRING)?);
        next = next.checked_add(8)?;
    }
}

/// @brief Reads bytes that the program gives.
///
/// @param space The memory.
///
/// @param address Their address.
///
/// @param size How many there are.
///
/// @return The first ones. `None` if they cannot be read.
fn data(space: &AddressSpace, address: u64, size: u64) -> Option<Text> {
    let most = usize::try_from(size).unwrap_or(usize::MAX);
    let bytes = prefix(space, address, most.min(DATA))?;
    let more = bytes.len() < most;
    Some(Text { bytes, more })
}

/// @brief Reads the address of a socket.
///
/// @param space The memory.
///
/// @param address Its address.
///
/// @param size Its size. The kernel takes it as an `int`.
///
/// @return The address. `None` if it cannot be read.
fn socket(space: &AddressSpace, address: u64, size: u64) -> Option<SocketAddress> {
    let size = usize::try_from(size & 0xffff_ffff).ok()?;
    let mut bytes = vec![0; size.min(SOCKET_ADDRESS)];
    space.read(address, &mut bytes).ok()?;
    SocketAddress::parse(&bytes)
}

/// @brief Reads a `struct timespec`.
///
/// @param space The memory.
///
/// @param address Its address.
///
/// @return The time. `None` if it cannot be read.
fn time(space: &AddressSpace, address: u64) -> Option<Meaning> {
    let [seconds, nanoseconds] = pair(space, address)?.map(u64::cast_signed);
    Some(Meaning::Time {
        seconds,
        nanoseconds,
    })
}

/// @brief Reads two numbers of 64 bits.
///
/// @param space The memory.
///
/// @param address The address of the first one.
///
/// @return The numbers. `None` if they cannot be read.
fn pair(space: &AddressSpace, address: u64) -> Option<[u64; 2]> {
    let mut bytes = [0; 16];
    space.read(address, &mut bytes).ok()?;
    let ([first, second], []) = bytes.as_chunks::<8>() else {
        return None;
    };
    Some([*first, *second].map(u64::from_le_bytes))
}

/// @brief Reads the bytes of a list of `struct iovec`, together.
///
/// @param space The memory.
///
/// @param address The address of the list.
///
/// @param count How many there are.
///
/// @return The first bytes. `None` if one of the pieces before the limit cannot
/// be read.
fn pieces(space: &AddressSpace, address: u64, count: u64) -> Option<Text> {
    let mut all = Text {
        bytes: Vec::new(),
        more: false,
    };
    let mut next = address;
    for index in 0..count {
        if index == PIECES || all.bytes.len() >= DATA {
            all.more = true;
            break;
        }
        let [start, size] = pair(space, next)?;
        next = next.checked_add(16)?;
        if size == 0 {
            continue;
        }
        let piece = data(space, start, size)?;
        let room = DATA.saturating_sub(all.bytes.len());
        all.more = piece.more || piece.bytes.len() > room;
        all.bytes.extend(piece.bytes.into_iter().take(room));
        if all.more {
            break;
        }
    }
    Some(all)
}

/// @brief Adds a name to others, with a bar in between.
///
/// @param\[in,out\] text The others.
///
/// @param name The name.
fn join(text: &mut String, name: impl core::fmt::Display) {
    if !text.is_empty() {
        text.push('|');
    }
    // Writing to a String cannot fail.
    let _ = write!(text, "{name}");
}
