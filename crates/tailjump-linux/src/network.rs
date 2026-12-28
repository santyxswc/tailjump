/*
 * @file network.rs
 * @brief What a program tries to do with the network.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief What a program tries to do with the network.
//!
//! There is no network. A program can make a socket, because in Linux it can
//! make one without a network too, and what it asks for then fails. Where it
//! wanted to go is kept here.

use alloc::vec::Vec;
use core::net::{Ipv4Addr, Ipv6Addr};

use crate::process::Call;

/// @brief The address that a program gives to a socket.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SocketAddress {
    /// @brief `AF_INET`.
    Inet {
        /// @brief The address.
        address: Ipv4Addr,
        /// @brief The port.
        port: u16,
    },
    /// @brief `AF_INET6`.
    Inet6 {
        /// @brief The address.
        address: Ipv6Addr,
        /// @brief The port.
        port: u16,
    },
    /// @brief `AF_UNIX`.
    Unix {
        /// @brief The path, or a zero and a name. The bytes are hostile.
        path: Vec<u8>,
    },
    /// @brief Another family, or an address that is too short for its family.
    Other {
        /// @brief The number of the family.
        family: u16,
        /// @brief The bytes after it, at most 126. They are hostile.
        bytes: Vec<u8>,
    },
}

/// @brief The bytes at a position.
///
/// @param bytes All of them.
///
/// @param start The position.
///
/// @return The bytes, or `None` if they are not all there.
fn part<const N: usize>(bytes: &[u8], start: usize) -> Option<[u8; N]> {
    bytes.get(start..)?.first_chunk().copied()
}

impl SocketAddress {
    /// @brief Reads a `struct sockaddr`.
    ///
    /// @param bytes The structure, with the size that the program gave.
    ///
    /// @return The address, or `None` if not even the family is there.
    pub(crate) fn parse(bytes: &[u8]) -> Option<Self> {
        let family = u16::from_le_bytes(part(bytes, 0)?);
        let rest = bytes.get(2..)?;
        let port = part(rest, 0).map(u16::from_be_bytes);
        let known = match family {
            1 if !rest.is_empty() => {
                // A path ends in NUL. A name that starts with one does not.
                let end = match rest.first() {
                    Some(0) => None,
                    _ => rest.iter().position(|byte| *byte == 0),
                };
                let path = rest.get(..end.unwrap_or(rest.len()))?.to_vec();
                Some(Self::Unix { path })
            }
            2 if bytes.len() >= 16 => part::<4>(rest, 2).zip(port).map(|(address, port)| {
                let address = address.into();
                Self::Inet { address, port }
            }),
            10 if bytes.len() >= 24 => part::<16>(rest, 6).zip(port).map(|(address, port)| {
                let address = address.into();
                Self::Inet6 { address, port }
            }),
            _ => None,
        };
        Some(known.unwrap_or_else(|| Self::Other {
            family,
            bytes: rest.to_vec(),
        }))
    }
}

/// @brief What a program asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum NetworkRequest {
    /// @brief `socket`.
    Socket {
        /// @brief The family: 1 is `AF_UNIX`, 2 `AF_INET` and 10 `AF_INET6`.
        family: u32,
        /// @brief The type without its flags: 1 is `SOCK_STREAM`, 2
        /// `SOCK_DGRAM` and 3 `SOCK_RAW`.
        kind: u32,
        /// @brief The protocol, zero for the one of the type.
        protocol: u32,
    },
    /// @brief `connect`.
    Connect {
        /// @brief Where to.
        to: SocketAddress,
    },
    /// @brief `sendto` with a destination.
    Send {
        /// @brief Where to.
        to: SocketAddress,
        /// @brief How many bytes.
        size: u64,
    },
}

/// @brief The requests of a program.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NetworkRequests {
    /// @brief The first ones, at most [`NetworkRequests::KEPT`].
    first: Vec<(Call, NetworkRequest)>,
    /// @brief How many there were.
    total: u64,
}

impl NetworkRequests {
    /// @brief How many are kept. Each one has at most 128 bytes of an address.
    pub const KEPT: usize = 256;

    /// @brief Gives the first requests.
    ///
    /// @return At most [`NetworkRequests::KEPT`], in order, with the system call
    /// that made each one.
    #[must_use]
    pub fn first(&self) -> &[(Call, NetworkRequest)] {
        &self.first
    }

    /// @brief Counts the requests.
    ///
    /// @return All of them, also those that were not kept.
    #[must_use]
    pub const fn total(&self) -> u64 {
        self.total
    }

    /// @brief Adds a request.
    ///
    /// @param call The system call.
    ///
    /// @param request What it asked for.
    pub(crate) fn push(&mut self, call: Call, request: NetworkRequest) {
        self.total = self.total.saturating_add(1);
        if self.first.len() < Self::KEPT {
            self.first.push((call, request));
        }
    }
}
