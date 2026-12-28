/*
 * @file behaviour.rs
 * @brief What a program asked the kernel for.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief What a program asked the kernel for.

use std::collections::BTreeMap;
use std::fmt;

use serde::Serialize;
use tailjump_core::mem::AddressSpace;
use tailjump_linux::description::{self, Argument, Meaning, SocketAddress, Text};
use tailjump_linux::process::Call;
use tailjump_linux::syscalls;

use crate::finding::Hex;
use crate::text::{FileText, escape_data};

/// @brief The most calls that are in the report.
const MOST: usize = 1024;

/// @brief The most calls with one number. A program that reads a file byte by
/// byte does not hide what it does later.
const MOST_OF_ONE: u32 = 64;

/// @brief The system calls that a program made.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct SystemCalls {
    /// @brief How many it made.
    pub total: u64,
    /// @brief The first 64 with each number, up to 1024, in order.
    pub calls: Vec<SystemCallReport>,
}

/// @brief A system call, with what its arguments mean.
///
/// It displays as `openat(dirfd=AT_FDCWD, pathname="/etc/passwd", ...) = -1
/// ENOENT`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct SystemCallReport {
    /// @brief Its place among all the calls of the program, from 1.
    pub index: u64,
    /// @brief Address of the instruction.
    pub address: Hex,
    /// @brief The number.
    pub number: u32,
    /// @brief The name in Linux, or `None` if Linux does not have it.
    pub name: Option<&'static str>,
    /// @brief The arguments. If the call is not one of those that are described,
    /// the six registers.
    pub arguments: Vec<ArgumentReport>,
    /// @brief What it returned. `None` if the program did not continue.
    pub result: Option<Hex>,
    /// @brief The name of the error, if it returned one.
    pub error: Option<&'static str>,
}

/// @brief An argument of a system call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct ArgumentReport {
    /// @brief The name in the manual of Linux.
    pub name: &'static str,
    /// @brief The value of the register.
    pub value: Hex,
    /// @brief What it means: a number, the names of some flags, a path, some
    /// bytes or the address of a socket. What the program wrote is escaped.
    pub text: Option<String>,
    /// @brief Whether the text has only the start.
    #[serde(skip_serializing_if = "is_false")]
    pub truncated: bool,
    /// @brief The address of a socket, by parts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub socket: Option<SocketReport>,
    /// @brief Whether the text is shown between quotes.
    #[serde(skip)]
    quoted: bool,
}

/// @brief Tells whether something that is rarely true is not.
///
/// @param value The value, as serde gives it.
///
/// @return Its opposite.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde calls it with a reference"
)]
const fn is_false(value: &bool) -> bool {
    !*value
}

/// @brief The address of a socket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct SocketReport {
    /// @brief `inet`, `inet6`, `unix` or the number of another family.
    pub family: String,
    /// @brief The address of the machine.
    pub address: Option<String>,
    /// @brief The port.
    pub port: Option<u16>,
    /// @brief The path of a socket of this machine.
    pub path: Option<FileText>,
}

impl fmt::Display for SocketReport {
    /// @brief Writes `192.0.2.1:4444`, a path or the family.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (&self.address, self.port, &self.path) {
            (Some(address), Some(port), _) if self.family == "inet6" => {
                write!(f, "[{address}]:{port}")
            }
            (Some(address), Some(port), _) => write!(f, "{address}:{port}"),
            (_, _, Some(path)) => write!(f, "unix:{path}"),
            _ => write!(f, "family {}", self.family),
        }
    }
}

impl From<&SocketAddress> for SocketReport {
    /// @brief Describes an address.
    ///
    /// @param socket The address.
    ///
    /// @return The description.
    fn from(socket: &SocketAddress) -> Self {
        let (family, address, port, path) = match socket {
            SocketAddress::Inet { address, port } => (
                "inet".to_owned(),
                Some(address.to_string()),
                Some(*port),
                None,
            ),
            SocketAddress::Inet6 { address, port } => (
                "inet6".to_owned(),
                Some(address.to_string()),
                Some(*port),
                None,
            ),
            SocketAddress::Unix { path } => {
                ("unix".to_owned(), None, None, Some(FileText::new(path)))
            }
            SocketAddress::Other { family, .. } => (family.to_string(), None, None, None),
            // The enum is open, and this version has no other one.
            _ => ("unknown".to_owned(), None, None, None),
        };
        Self {
            family,
            address,
            port,
            path,
        }
    }
}

/// @brief Escapes bytes that go between quotes.
///
/// @param bytes The bytes.
///
/// @return The text, in quotes.
fn quote(bytes: &[u8]) -> String {
    format!("\"{}\"", escape_data(bytes).replace('"', r"\x22"))
}

impl From<Argument> for ArgumentReport {
    /// @brief Writes what an argument means.
    ///
    /// @param argument The argument.
    ///
    /// @return The description.
    fn from(argument: Argument) -> Self {
        let mut truncated = false;
        let mut quoted = false;
        let mut socket = None;
        let text = match &argument.meaning {
            Meaning::Number(number) => Some(number.to_string()),
            Meaning::Mode(mode) => Some(format!("{mode:#05o}").replacen("0o", "0", 1)),
            Meaning::Flags(flags) => Some(flags.clone()),
            Meaning::Path(Text { bytes, more }) | Meaning::Data(Text { bytes, more }) => {
                truncated = *more;
                quoted = true;
                Some(escape_data(bytes))
            }
            Meaning::Strings { strings, more } => {
                truncated = *more || strings.iter().any(|string| string.more);
                let strings: Vec<_> = strings.iter().map(|it| quote(&it.bytes)).collect();
                Some(format!("[{}]", strings.join(", ")))
            }
            Meaning::Socket(address) => {
                let report = SocketReport::from(address);
                let text = report.to_string();
                socket = Some(report);
                Some(text)
            }
            Meaning::Time {
                seconds,
                nanoseconds,
            } => Some(format!("{{{seconds} s, {nanoseconds} ns}}")),
            Meaning::Unreadable => Some("unreadable".to_owned()),
            // The value says it all.
            _ => None,
        };
        Self {
            name: argument.name,
            value: Hex(argument.value),
            text,
            truncated,
            socket,
            quoted,
        }
    }
}

impl fmt::Display for ArgumentReport {
    /// @brief Writes `name=meaning`.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}=", self.name)?;
        match &self.text {
            Some(text) if self.quoted => write!(f, "\"{}\"", text.replace('"', r"\x22"))?,
            Some(text) => f.write_str(text)?,
            None => self.value.fmt(f)?,
        }
        f.write_str(if self.truncated { "..." } else { "" })
    }
}

impl SystemCallReport {
    /// @brief Describes a call that was not answered yet.
    ///
    /// @param index Its place among the calls of the program.
    ///
    /// @param call The call.
    ///
    /// @param space The memory of the program.
    ///
    /// @return The description, without a result.
    pub(crate) fn new(index: u64, call: &Call, space: &AddressSpace) -> Self {
        let arguments = description::describe(call, space);
        Self {
            index,
            address: Hex(call.instruction()),
            number: call.number,
            name: syscalls::name(call.number),
            arguments: arguments.into_iter().map(Into::into).collect(),
            result: None,
            error: None,
        }
    }

    /// @brief Adds what the call returned.
    ///
    /// @param result The value that it left in RAX.
    pub(crate) fn answer(&mut self, result: u64) {
        self.result = Some(Hex(result));
        self.error = description::error_name(result);
    }
}

impl fmt::Display for SystemCallReport {
    /// @brief Writes the call in one line.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.name {
            Some(name) => f.write_str(name)?,
            None => write!(f, "system_call_{}", self.number)?,
        }
        let arguments: Vec<_> = self.arguments.iter().map(ToString::to_string).collect();
        write!(f, "({})", arguments.join(", "))?;
        match (self.result, self.error) {
            (None, _) => Ok(()),
            (_, Some(error)) => write!(f, " = -1 {error}"),
            // An address is easier to read in hexadecimal.
            (Some(Hex(small)), _) if small < 1 << 20 => write!(f, " = {small}"),
            (Some(address), _) => write!(f, " = {address}"),
        }
    }
}

/// @brief Decides which calls are in the report.
#[derive(Debug, Default)]
pub struct Behaviour {
    /// @brief What is in the report.
    report: SystemCalls,
    /// @brief How many were kept with each number.
    kept: BTreeMap<u32, u32>,
}

impl Behaviour {
    /// @brief Counts a call.
    ///
    /// @param number Its number.
    ///
    /// @return Its place, and whether it has to be described to be kept.
    pub fn count(&mut self, number: u32) -> (u64, bool) {
        self.report.total = self.report.total.saturating_add(1);
        if self.report.calls.len() >= MOST {
            return (self.report.total, false);
        }
        // The map has fewer entries than the list.
        let kept = self.kept.entry(number).or_default();
        let keep = *kept < MOST_OF_ONE;
        *kept = kept.saturating_add(u32::from(keep));
        (self.report.total, keep)
    }

    /// @brief Adds a call to the report.
    ///
    /// @param call The call.
    pub fn keep(&mut self, call: SystemCallReport) {
        self.report.calls.push(call);
    }

    /// @brief Ends the run.
    ///
    /// @return What goes in the report.
    pub fn finish(self) -> SystemCalls {
        self.report
    }
}
