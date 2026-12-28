/*
 * @file socket.rs
 * @brief The system calls socket, connect and sendto.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The system calls socket, connect and sendto.
//!
//! They answer as a machine whose network interfaces are all down but the one
//! that leads to itself, where nobody listens: a socket can be made, and nothing
//! can be reached from it. What the program asks for goes
//! to [`Process::network`](crate::process::Process::network).

use alloc::vec;
use alloc::vec::Vec;

use super::{Answer, Context, Failure, SystemCall, user};
use crate::descriptors::{Descriptor, Socket};
use crate::errno::Errno;
use crate::network::{NetworkRequest, SocketAddress};

/// @brief The entry of `socket`.
pub const SOCKET: SystemCall = SystemCall {
    number: 41,
    support: "local sockets, TCP and UDP, which reach nothing",
    run: socket,
};

/// @brief The entry of `connect`.
pub const CONNECT: SystemCall = SystemCall {
    number: 42,
    support: "nothing can be reached; TCP to 127.0.0.0/8 is refused, as where nobody listens",
    run: connect,
};

/// @brief The entry of `sendto`.
pub const SEND: SystemCall = SystemCall {
    number: 44,
    support: "nothing can be reached",
    run: sendto,
};

/// @brief `AF_UNIX`.
const UNIX: u32 = 1;

/// @brief `AF_INET`.
const INET: u32 = 2;

/// @brief `AF_INET6`.
const INET6: u32 = 10;

/// @brief `SOCK_NONBLOCK` and `SOCK_CLOEXEC`.
const FLAGS: u32 = 0x8_0800;

/// @brief The bits of the type itself.
const TYPE: u32 = 0xf;

/// @brief Size of a `struct sockaddr_storage`, the largest address.
const LARGEST_ADDRESS: u32 = 128;

/// @brief Takes the part of an argument that is an `int`.
///
/// @param argument The argument.
///
/// @return Its lower half.
fn int(argument: u64) -> u32 {
    let [a, b, c, d, ..] = argument.to_le_bytes();
    u32::from_le_bytes([a, b, c, d])
}

/// @brief `socket(family, type, protocol)`.
///
/// @param context What a system call receives.
///
/// @param arguments The family, the type with its flags, and the protocol.
///
/// @return The descriptor, or why there is none.
fn socket(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [family, kind, protocol, ..] = arguments.map(int);
    if kind & !(FLAGS | TYPE) != 0 {
        return Err(Errno::Einval.into());
    }
    let kind = kind & TYPE;
    let request = NetworkRequest::Socket {
        family,
        kind,
        protocol,
    };
    context.process.network.push(context.effects.call, request);
    let stream = make(family, kind, protocol)?;
    let socket = Descriptor::Socket(Socket { family, stream });
    Ok(context.process.descriptors.open(socket)?)
}

/// @brief Decides whether there is such a socket.
///
/// @param family The family.
///
/// @param kind The type.
///
/// @param protocol The protocol.
///
/// @return Whether it has to be connected.
///
/// @retval `Err(Errno)` There is not.
fn make(family: u32, kind: u32, protocol: u32) -> Result<bool, Errno> {
    // SOCK_STREAM, SOCK_DGRAM, SOCK_RAW and SOCK_SEQPACKET; and IPPROTO_TCP,
    // IPPROTO_UDP and IPPROTO_ICMP
    match (family, kind, protocol) {
        (UNIX, _, 2..) => Err(Errno::Eprotonosupport),
        (UNIX, 1 | 5, _) | (INET | INET6, 1, 0 | 6) => Ok(true),
        (UNIX, 2 | 3, _) | (INET | INET6, 2, 0 | 17) => Ok(false),
        (INET, 2, 1) => Err(Errno::Eacces),
        (INET | INET6, 3, 1..) => Err(Errno::Eperm),
        (INET | INET6, 1..=3, _) => Err(Errno::Eprotonosupport),
        (UNIX | INET | INET6, _, _) => Err(Errno::Esocktnosupport),
        _ => Err(Errno::Eafnosupport),
    }
}

/// @brief Finds a socket.
///
/// @param context What a system call receives.
///
/// @param number The descriptor.
///
/// @return The socket.
///
/// @retval `Err(Errno)` It is not open, or is something else.
fn find(context: &mut Context<'_>, number: u64) -> Result<Socket, Errno> {
    match context.process.descriptors.get(number)? {
        Descriptor::Socket(socket) => Ok(*socket),
        _ => Err(Errno::Enotsock),
    }
}

/// @brief Reads an address (`move_addr_to_kernel`).
///
/// @param context What a system call receives.
///
/// @param address Where it is.
///
/// @param size Its size.
///
/// @return The bytes.
///
/// @retval `Err(Failure)` It cannot be read, or its size is not valid.
fn read_address(context: &Context<'_>, address: u64, size: u64) -> Result<Vec<u8>, Failure> {
    let size = int(size);
    if size > LARGEST_ADDRESS {
        return Err(Errno::Einval.into());
    }
    let mut bytes = vec![0; usize::try_from(size).unwrap_or_default()];
    let read = context.space.read(address, &mut bytes);
    read.map_err(|_| Errno::Efault)?;
    Ok(bytes)
}

/// @brief Decides why an address cannot be reached.
///
/// @param socket The socket.
///
/// @param bytes The address.
///
/// @return The error.
fn unreachable_because(socket: Socket, bytes: &[u8]) -> Errno {
    let family = bytes.first_chunk().map(|it| u16::from_le_bytes(*it));
    let family = family.map(u32::from);
    let least = match socket.family {
        UNIX => 3,
        INET => 16,
        _ => 24,
    };
    match family {
        _ if bytes.len() < least => Errno::Einval,
        Some(UNIX) if socket.family == UNIX && bytes.len() <= 110 => match bytes.get(2) {
            // A name without a file.
            Some(0) => Errno::Econnrefused,
            _ => Errno::Enoent,
        },
        _ if socket.family == UNIX => Errno::Einval,
        // An IPv4 address of this machine: 127.0.0.0/8 and 0.0.0.0.
        Some(INET)
            if socket.stream
                && matches!(bytes.get(4..8), Some([127, ..] | [0, 0, 0, 0]))
                && socket.family == INET =>
        {
            Errno::Econnrefused
        }
        Some(family) if family == socket.family => Errno::Enetunreach,
        _ => Errno::Eafnosupport,
    }
}

/// @brief `connect(fd, uservaddr, addrlen)`.
///
/// @param context What a system call receives.
///
/// @param arguments The descriptor, the address of the address and its size.
///
/// @return Why it is not connected, or zero if the address is of no family,
/// which disconnects.
fn connect(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [number, address, size, ..] = *arguments;
    let socket = find(context, number)?;
    let bytes = read_address(context, address, size)?;
    if let Some(to) = SocketAddress::parse(&bytes) {
        let request = NetworkRequest::Connect { to };
        context.process.network.push(context.effects.call, request);
    }
    if socket.family != UNIX && bytes.starts_with(&[0, 0]) {
        return Ok(0);
    }
    Err(unreachable_because(socket, &bytes).into())
}

/// @brief `sendto(fd, buff, len, flags, addr, addr_len)`.
///
/// @param context What a system call receives.
///
/// @param arguments The descriptor, the address of the bytes, how many there
/// are, the flags, the address of the destination and its size.
///
/// @return Why nothing was sent.
fn sendto(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [number, buffer, count, _, address, size] = *arguments;
    user::in_bounds(context.space, buffer, count)?;
    let socket = find(context, number)?;
    if address == 0 {
        return Err(socket.no_destination().into());
    }
    let bytes = read_address(context, address, size)?;
    if let Some(to) = SocketAddress::parse(&bytes) {
        let request = NetworkRequest::Send { to, size: count };
        context.process.network.push(context.effects.call, request);
    }
    Err(if socket.stream {
        socket.no_destination()
    } else {
        unreachable_because(socket, &bytes)
    }
    .into())
}
