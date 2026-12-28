/*
 * @file table.rs
 * @brief The arguments of the system calls.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The arguments of the system calls.
//!
//! The names are those of the second section of the manual of Linux.

use super::Kind::{
    Data, Int, Mode, Named, Offset, Path, Pieces, Pointer, Size, Socket, Strings, Time,
};
use super::{Kind, names};

/// @brief The name of a call, and the name and the kind of each argument.
type Entry = (&'static str, &'static [(&'static str, Kind)]);

/// @brief The calls whose arguments are described.
pub static ARGUMENTS: &[Entry] = &[
    // Files.
    ("read", &[("fd", Int), ("buf", Pointer), ("count", Size)]),
    ("write", &[("fd", Int), ("buf", Data(2)), ("count", Size)]),
    (
        "open",
        &[
            ("pathname", Path),
            ("flags", Named(&names::OPEN)),
            ("mode", Mode),
        ],
    ),
    ("close", &[("fd", Int)]),
    ("stat", &[("pathname", Path), ("statbuf", Pointer)]),
    ("fstat", &[("fd", Int), ("statbuf", Pointer)]),
    ("lstat", &[("pathname", Path), ("statbuf", Pointer)]),
    (
        "lseek",
        &[
            ("fd", Int),
            ("offset", Offset),
            ("whence", Named(&names::SEEK)),
        ],
    ),
    ("ioctl", &[("fd", Int), ("op", Pointer), ("argp", Pointer)]),
    (
        "pread64",
        &[
            ("fd", Int),
            ("buf", Pointer),
            ("count", Size),
            ("offset", Offset),
        ],
    ),
    (
        "pwrite64",
        &[
            ("fd", Int),
            ("buf", Data(2)),
            ("count", Size),
            ("offset", Offset),
        ],
    ),
    ("readv", &[("fd", Int), ("iov", Pointer), ("iovcnt", Int)]),
    (
        "writev",
        &[("fd", Int), ("iov", Pieces(2)), ("iovcnt", Int)],
    ),
    (
        "access",
        &[("pathname", Path), ("mode", Named(&names::ACCESS))],
    ),
    ("pipe", &[("pipefd", Pointer)]),
    (
        "pipe2",
        &[("pipefd", Pointer), ("flags", Named(&names::OPEN))],
    ),
    ("dup", &[("oldfd", Int)]),
    ("dup2", &[("oldfd", Int), ("newfd", Int)]),
    (
        "dup3",
        &[
            ("oldfd", Int),
            ("newfd", Int),
            ("flags", Named(&names::OPEN)),
        ],
    ),
    (
        "fcntl",
        &[
            ("fd", Int),
            ("op", Named(&names::CONTROL)),
            ("arg", Pointer),
        ],
    ),
    ("truncate", &[("path", Path), ("length", Offset)]),
    ("ftruncate", &[("fd", Int), ("length", Offset)]),
    ("getcwd", &[("buf", Pointer), ("size", Size)]),
    ("chdir", &[("path", Path)]),
    ("rename", &[("oldpath", Path), ("newpath", Path)]),
    ("mkdir", &[("pathname", Path), ("mode", Mode)]),
    ("rmdir", &[("pathname", Path)]),
    ("creat", &[("pathname", Path), ("mode", Mode)]),
    ("link", &[("oldpath", Path), ("newpath", Path)]),
    ("unlink", &[("pathname", Path)]),
    ("symlink", &[("target", Path), ("linkpath", Path)]),
    (
        "readlink",
        &[("pathname", Path), ("buf", Pointer), ("bufsiz", Int)],
    ),
    ("chmod", &[("pathname", Path), ("mode", Mode)]),
    ("fchmod", &[("fd", Int), ("mode", Mode)]),
    (
        "chown",
        &[("pathname", Path), ("owner", Int), ("group", Int)],
    ),
    (
        "mount",
        &[
            ("source", Path),
            ("target", Path),
            ("filesystemtype", Path),
            ("mountflags", Pointer),
            ("data", Pointer),
        ],
    ),
    ("umount2", &[("target", Path), ("flags", Int)]),
    (
        "getdents64",
        &[("fd", Int), ("dirp", Pointer), ("count", Int)],
    ),
    (
        "openat",
        &[
            ("dirfd", Named(&names::DIRECTORY)),
            ("pathname", Path),
            ("flags", Named(&names::OPEN)),
            ("mode", Mode),
        ],
    ),
    (
        "mkdirat",
        &[
            ("dirfd", Named(&names::DIRECTORY)),
            ("pathname", Path),
            ("mode", Mode),
        ],
    ),
    (
        "newfstatat",
        &[
            ("dirfd", Named(&names::DIRECTORY)),
            ("pathname", Path),
            ("statbuf", Pointer),
            ("flags", Named(&names::AT)),
        ],
    ),
    (
        "unlinkat",
        &[
            ("dirfd", Named(&names::DIRECTORY)),
            ("pathname", Path),
            ("flags", Named(&names::AT)),
        ],
    ),
    (
        "renameat",
        &[
            ("olddirfd", Named(&names::DIRECTORY)),
            ("oldpath", Path),
            ("newdirfd", Named(&names::DIRECTORY)),
            ("newpath", Path),
        ],
    ),
    (
        "renameat2",
        &[
            ("olddirfd", Named(&names::DIRECTORY)),
            ("oldpath", Path),
            ("newdirfd", Named(&names::DIRECTORY)),
            ("newpath", Path),
            ("flags", Int),
        ],
    ),
    (
        "readlinkat",
        &[
            ("dirfd", Named(&names::DIRECTORY)),
            ("pathname", Path),
            ("buf", Pointer),
            ("bufsiz", Int),
        ],
    ),
    (
        "fchmodat",
        &[
            ("dirfd", Named(&names::DIRECTORY)),
            ("pathname", Path),
            ("mode", Mode),
        ],
    ),
    (
        "faccessat",
        &[
            ("dirfd", Named(&names::DIRECTORY)),
            ("pathname", Path),
            ("mode", Named(&names::ACCESS)),
        ],
    ),
    (
        "statx",
        &[
            ("dirfd", Named(&names::DIRECTORY)),
            ("pathname", Path),
            ("flags", Named(&names::AT)),
            ("mask", Pointer),
            ("statxbuf", Pointer),
        ],
    ),
    (
        "memfd_create",
        &[("name", Path), ("flags", Named(&names::MEMFD))],
    ),
    // Memory.
    (
        "mmap",
        &[
            ("addr", Pointer),
            ("length", Size),
            ("prot", Named(&names::PROTECTION)),
            ("flags", Named(&names::MAP)),
            ("fd", Int),
            ("offset", Offset),
        ],
    ),
    (
        "mprotect",
        &[
            ("addr", Pointer),
            ("size", Size),
            ("prot", Named(&names::PROTECTION)),
        ],
    ),
    ("munmap", &[("addr", Pointer), ("length", Size)]),
    ("brk", &[("addr", Pointer)]),
    (
        "mremap",
        &[
            ("old_address", Pointer),
            ("old_size", Size),
            ("new_size", Size),
            ("flags", Named(&names::REMAP)),
            ("new_address", Pointer),
        ],
    ),
    (
        "msync",
        &[
            ("addr", Pointer),
            ("length", Size),
            ("flags", Named(&names::SYNC)),
        ],
    ),
    (
        "madvise",
        &[("addr", Pointer), ("size", Size), ("advice", Int)],
    ),
    // The network.
    (
        "socket",
        &[
            ("domain", Named(&names::FAMILY)),
            ("type", Named(&names::SOCKET)),
            ("protocol", Int),
        ],
    ),
    (
        "connect",
        &[("sockfd", Int), ("addr", Socket(2)), ("addrlen", Int)],
    ),
    (
        "accept",
        &[("sockfd", Int), ("addr", Pointer), ("addrlen", Pointer)],
    ),
    (
        "accept4",
        &[
            ("sockfd", Int),
            ("addr", Pointer),
            ("addrlen", Pointer),
            ("flags", Named(&names::SOCKET)),
        ],
    ),
    (
        "sendto",
        &[
            ("sockfd", Int),
            ("buf", Data(2)),
            ("size", Size),
            ("flags", Named(&names::MESSAGE)),
            ("dest_addr", Socket(5)),
            ("addrlen", Int),
        ],
    ),
    (
        "recvfrom",
        &[
            ("sockfd", Int),
            ("buf", Pointer),
            ("size", Size),
            ("flags", Named(&names::MESSAGE)),
            ("src_addr", Pointer),
            ("addrlen", Pointer),
        ],
    ),
    (
        "sendmsg",
        &[
            ("sockfd", Int),
            ("msg", Pointer),
            ("flags", Named(&names::MESSAGE)),
        ],
    ),
    (
        "recvmsg",
        &[
            ("sockfd", Int),
            ("msg", Pointer),
            ("flags", Named(&names::MESSAGE)),
        ],
    ),
    (
        "shutdown",
        &[("sockfd", Int), ("how", Named(&names::SHUTDOWN))],
    ),
    (
        "bind",
        &[("sockfd", Int), ("addr", Socket(2)), ("addrlen", Int)],
    ),
    ("listen", &[("sockfd", Int), ("backlog", Int)]),
    (
        "getsockname",
        &[("sockfd", Int), ("addr", Pointer), ("addrlen", Pointer)],
    ),
    (
        "getpeername",
        &[("sockfd", Int), ("addr", Pointer), ("addrlen", Pointer)],
    ),
    (
        "socketpair",
        &[
            ("domain", Named(&names::FAMILY)),
            ("type", Named(&names::SOCKET)),
            ("protocol", Int),
            ("sv", Pointer),
        ],
    ),
    (
        "setsockopt",
        &[
            ("sockfd", Int),
            ("level", Int),
            ("optname", Int),
            ("optval", Pointer),
            ("optlen", Int),
        ],
    ),
    (
        "getsockopt",
        &[
            ("sockfd", Int),
            ("level", Int),
            ("optname", Int),
            ("optval", Pointer),
            ("optlen", Pointer),
        ],
    ),
    // Processes.
    ("fork", &[]),
    ("vfork", &[]),
    (
        "clone",
        &[
            ("flags", Pointer),
            ("stack", Pointer),
            ("parent_tid", Pointer),
            ("child_tid", Pointer),
            ("tls", Pointer),
        ],
    ),
    (
        "execve",
        &[("pathname", Path), ("argv", Strings), ("envp", Strings)],
    ),
    (
        "execveat",
        &[
            ("dirfd", Named(&names::DIRECTORY)),
            ("pathname", Path),
            ("argv", Strings),
            ("envp", Strings),
            ("flags", Named(&names::AT)),
        ],
    ),
    ("exit", &[("status", Int)]),
    ("exit_group", &[("status", Int)]),
    (
        "wait4",
        &[
            ("pid", Int),
            ("wstatus", Pointer),
            ("options", Int),
            ("rusage", Pointer),
        ],
    ),
    ("kill", &[("pid", Int), ("sig", Named(&names::SIGNAL))]),
    (
        "tgkill",
        &[("tgid", Int), ("tid", Int), ("sig", Named(&names::SIGNAL))],
    ),
    (
        "rt_sigaction",
        &[
            ("signum", Named(&names::SIGNAL)),
            ("act", Pointer),
            ("oldact", Pointer),
            ("sigsetsize", Size),
        ],
    ),
    (
        "rt_sigprocmask",
        &[
            ("how", Named(&names::MASK)),
            ("set", Pointer),
            ("oldset", Pointer),
            ("sigsetsize", Size),
        ],
    ),
    (
        "ptrace",
        &[
            ("op", Named(&names::TRACE)),
            ("pid", Int),
            ("addr", Pointer),
            ("data", Pointer),
        ],
    ),
    (
        "prctl",
        &[
            ("op", Named(&names::PROCESS)),
            ("arg2", Pointer),
            ("arg3", Pointer),
            ("arg4", Pointer),
            ("arg5", Pointer),
        ],
    ),
    (
        "arch_prctl",
        &[("op", Named(&names::ARCHITECTURE)), ("addr", Pointer)],
    ),
    ("getpid", &[]),
    ("getppid", &[]),
    ("gettid", &[]),
    ("getuid", &[]),
    ("getgid", &[]),
    ("geteuid", &[]),
    ("getegid", &[]),
    ("setuid", &[("uid", Int)]),
    ("setgid", &[("gid", Int)]),
    ("setsid", &[]),
    ("sched_yield", &[]),
    ("set_tid_address", &[("tidptr", Pointer)]),
    ("set_robust_list", &[("head", Pointer), ("size", Size)]),
    (
        "rseq",
        &[
            ("rseq", Pointer),
            ("rseq_len", Int),
            ("flags", Int),
            ("sig", Pointer),
        ],
    ),
    (
        "prlimit64",
        &[
            ("pid", Int),
            ("resource", Named(&names::RESOURCE)),
            ("new_limit", Pointer),
            ("old_limit", Pointer),
        ],
    ),
    (
        "getrlimit",
        &[("resource", Named(&names::RESOURCE)), ("rlim", Pointer)],
    ),
    // The machine.
    ("uname", &[("buf", Pointer)]),
    ("sysinfo", &[("info", Pointer)]),
    ("time", &[("tloc", Pointer)]),
    ("gettimeofday", &[("tv", Pointer), ("tz", Pointer)]),
    (
        "clock_gettime",
        &[("clockid", Named(&names::CLOCK)), ("tp", Pointer)],
    ),
    ("nanosleep", &[("duration", Time), ("rem", Pointer)]),
    (
        "clock_nanosleep",
        &[
            ("clockid", Named(&names::CLOCK)),
            ("flags", Named(&names::TIMER)),
            ("t", Time),
            ("remain", Pointer),
        ],
    ),
    (
        "getrandom",
        &[
            ("buf", Pointer),
            ("size", Size),
            ("flags", Named(&names::RANDOM)),
        ],
    ),
];

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;

    use super::ARGUMENTS;
    use crate::syscalls::{TABLE, name};

    #[test]
    fn every_description_is_of_a_call_of_linux_and_is_the_only_one() {
        let linux: BTreeSet<_> = (0..1000).filter_map(name).collect();
        let mut seen = BTreeSet::new();
        for (call, arguments) in ARGUMENTS {
            assert!(linux.contains(call), "{call}");
            assert!(seen.insert(call), "{call} is twice");
            assert!(arguments.len() <= 6, "{call}");
        }
    }

    #[test]
    fn every_call_that_is_answered_has_a_description() {
        for call in TABLE {
            let name = name(call.number).unwrap_or_default();
            assert!(ARGUMENTS.iter().any(|(known, _)| *known == name), "{name}");
        }
    }
}
