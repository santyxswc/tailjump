/*
 * @file names.rs
 * @brief The names of the constants of Linux that arguments have.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The names of the constants of Linux that arguments have.
//!
//! The values are those of the headers of Linux v6.18 for x86-64
//! (`include/uapi`).

use alloc::format;
use alloc::string::String;

use super::join;

/// @brief The names of the values of an argument.
#[derive(Debug)]
pub struct Names {
    /// @brief The bits that are a number and not flags.
    number: u32,
    /// @brief The names of that number. What has none is written in decimal if
    /// the argument has no flags.
    values: &'static [(u32, &'static str)],
    /// @brief The names of the other bits. Those with several bits go before the
    /// ones that have a part of them.
    flags: &'static [(u32, &'static str)],
}

impl Names {
    /// @brief The names of an argument that is one of several values.
    ///
    /// @param values The names.
    ///
    /// @return The names.
    const fn one_of(values: &'static [(u32, &'static str)]) -> Self {
        Self {
            number: u32::MAX,
            values,
            flags: &[],
        }
    }

    /// @brief The names of an argument that only has flags.
    ///
    /// @param flags The names.
    ///
    /// @return The names.
    const fn flags(flags: &'static [(u32, &'static str)]) -> Self {
        Self {
            number: 0,
            values: &[],
            flags,
        }
    }

    /// @brief Writes a value.
    ///
    /// @param value The value.
    ///
    /// @return Its names with a bar in between.
    pub fn write(&self, value: u32) -> String {
        let mut text = String::new();
        let number = value & self.number;
        let name = self.values.iter().find(|(known, _)| *known == number);
        match name {
            Some((_, name)) => join(&mut text, name),
            None if self.number == u32::MAX => return format!("{}", value.cast_signed()),
            None if number != 0 => join(&mut text, format_args!("{number:#x}")),
            None => {}
        }
        let mut rest = value & !self.number;
        for (bits, name) in self.flags {
            if rest & bits == *bits {
                join(&mut text, name);
                rest &= !bits;
            }
        }
        if rest != 0 {
            join(&mut text, format_args!("{rest:#x}"));
        }
        if text.is_empty() {
            text.push('0');
        }
        text
    }
}

/// @brief The flags of `open`.
pub static OPEN: Names = Names {
    number: 3,
    values: &[(0, "O_RDONLY"), (1, "O_WRONLY"), (2, "O_RDWR")],
    flags: &[
        (0o100, "O_CREAT"),
        (0o200, "O_EXCL"),
        (0o400, "O_NOCTTY"),
        (0o1000, "O_TRUNC"),
        (0o2000, "O_APPEND"),
        (0o4000, "O_NONBLOCK"),
        (0o401_0000, "O_SYNC"),
        (0o1_0000, "O_DSYNC"),
        (0o2_0000, "O_ASYNC"),
        (0o4_0000, "O_DIRECT"),
        (0o10_0000, "O_LARGEFILE"),
        (0o2020_0000, "O_TMPFILE"),
        (0o20_0000, "O_DIRECTORY"),
        (0o40_0000, "O_NOFOLLOW"),
        (0o100_0000, "O_NOATIME"),
        (0o200_0000, "O_CLOEXEC"),
        (0o1000_0000, "O_PATH"),
    ],
};

/// @brief The descriptor of a directory.
pub static DIRECTORY: Names = Names::one_of(&[(0xffff_ff9c, "AT_FDCWD")]);

/// @brief The flags of the calls whose name ends in `at`.
pub static AT: Names = Names::flags(&[
    (0x100, "AT_SYMLINK_NOFOLLOW"),
    (0x200, "AT_REMOVEDIR"),
    (0x400, "AT_SYMLINK_FOLLOW"),
    (0x800, "AT_NO_AUTOMOUNT"),
    (0x1000, "AT_EMPTY_PATH"),
]);

/// @brief The origin of `lseek`.
pub static SEEK: Names = Names::one_of(&[
    (0, "SEEK_SET"),
    (1, "SEEK_CUR"),
    (2, "SEEK_END"),
    (3, "SEEK_DATA"),
    (4, "SEEK_HOLE"),
]);

/// @brief The permissions of memory.
pub static PROTECTION: Names = Names {
    number: 7,
    values: &[
        (0, "PROT_NONE"),
        (1, "PROT_READ"),
        (2, "PROT_WRITE"),
        (3, "PROT_READ|PROT_WRITE"),
        (4, "PROT_EXEC"),
        (5, "PROT_READ|PROT_EXEC"),
        (6, "PROT_WRITE|PROT_EXEC"),
        (7, "PROT_READ|PROT_WRITE|PROT_EXEC"),
    ],
    flags: &[
        (0x0100_0000, "PROT_GROWSDOWN"),
        (0x0200_0000, "PROT_GROWSUP"),
    ],
};

/// @brief The flags of `mmap`.
pub static MAP: Names = Names {
    number: 0xf,
    values: &[
        (1, "MAP_SHARED"),
        (2, "MAP_PRIVATE"),
        (3, "MAP_SHARED_VALIDATE"),
    ],
    flags: &[
        (0x10, "MAP_FIXED"),
        (0x20, "MAP_ANONYMOUS"),
        (0x40, "MAP_32BIT"),
        (0x100, "MAP_GROWSDOWN"),
        (0x800, "MAP_DENYWRITE"),
        (0x1000, "MAP_EXECUTABLE"),
        (0x2000, "MAP_LOCKED"),
        (0x4000, "MAP_NORESERVE"),
        (0x8000, "MAP_POPULATE"),
        (0x1_0000, "MAP_NONBLOCK"),
        (0x2_0000, "MAP_STACK"),
        (0x4_0000, "MAP_HUGETLB"),
        (0x8_0000, "MAP_SYNC"),
        (0x10_0000, "MAP_FIXED_NOREPLACE"),
    ],
};

/// @brief The flags of `mremap`.
pub static REMAP: Names = Names::flags(&[
    (1, "MREMAP_MAYMOVE"),
    (2, "MREMAP_FIXED"),
    (4, "MREMAP_DONTUNMAP"),
]);

/// @brief The flags of `msync`.
pub static SYNC: Names = Names::flags(&[(1, "MS_ASYNC"), (2, "MS_INVALIDATE"), (4, "MS_SYNC")]);

/// @brief The flags of `memfd_create`.
pub static MEMFD: Names = Names::flags(&[
    (1, "MFD_CLOEXEC"),
    (2, "MFD_ALLOW_SEALING"),
    (4, "MFD_HUGETLB"),
    (8, "MFD_NOEXEC_SEAL"),
    (0x10, "MFD_EXEC"),
]);

/// @brief The families of sockets.
pub static FAMILY: Names = Names::one_of(&[
    (0, "AF_UNSPEC"),
    (1, "AF_UNIX"),
    (2, "AF_INET"),
    (10, "AF_INET6"),
    (16, "AF_NETLINK"),
    (17, "AF_PACKET"),
    (38, "AF_ALG"),
    (40, "AF_VSOCK"),
]);

/// @brief The types of sockets, with their flags.
pub static SOCKET: Names = Names {
    number: 0xf,
    values: &[
        (1, "SOCK_STREAM"),
        (2, "SOCK_DGRAM"),
        (3, "SOCK_RAW"),
        (4, "SOCK_RDM"),
        (5, "SOCK_SEQPACKET"),
        (6, "SOCK_DCCP"),
        (10, "SOCK_PACKET"),
    ],
    flags: &[(0o4000, "SOCK_NONBLOCK"), (0o200_0000, "SOCK_CLOEXEC")],
};

/// @brief The flags of a message.
pub static MESSAGE: Names = Names::flags(&[
    (1, "MSG_OOB"),
    (2, "MSG_PEEK"),
    (4, "MSG_DONTROUTE"),
    (0x20, "MSG_TRUNC"),
    (0x40, "MSG_DONTWAIT"),
    (0x100, "MSG_WAITALL"),
    (0x4000, "MSG_NOSIGNAL"),
    (0x8000, "MSG_MORE"),
    (0x2000_0000, "MSG_FASTOPEN"),
]);

/// @brief The parts of a connection that `shutdown` closes.
pub static SHUTDOWN: Names = Names::one_of(&[(0, "SHUT_RD"), (1, "SHUT_WR"), (2, "SHUT_RDWR")]);

/// @brief What `access` asks for.
pub static ACCESS: Names = Names {
    number: 7,
    values: &[
        (0, "F_OK"),
        (1, "X_OK"),
        (2, "W_OK"),
        (3, "W_OK|X_OK"),
        (4, "R_OK"),
        (5, "R_OK|X_OK"),
        (6, "R_OK|W_OK"),
        (7, "R_OK|W_OK|X_OK"),
    ],
    flags: &[],
};

/// @brief The commands of `fcntl`.
pub static CONTROL: Names = Names::one_of(&[
    (0, "F_DUPFD"),
    (1, "F_GETFD"),
    (2, "F_SETFD"),
    (3, "F_GETFL"),
    (4, "F_SETFL"),
    (5, "F_GETLK"),
    (6, "F_SETLK"),
    (7, "F_SETLKW"),
    (1030, "F_DUPFD_CLOEXEC"),
    (1033, "F_ADD_SEALS"),
    (1034, "F_GET_SEALS"),
]);

/// @brief The operations of `arch_prctl`.
pub static ARCHITECTURE: Names = Names::one_of(&[
    (0x1001, "ARCH_SET_GS"),
    (0x1002, "ARCH_SET_FS"),
    (0x1003, "ARCH_GET_FS"),
    (0x1004, "ARCH_GET_GS"),
]);

/// @brief The operations of `prctl` that programs that hide use.
pub static PROCESS: Names = Names::one_of(&[
    (1, "PR_SET_PDEATHSIG"),
    (3, "PR_GET_DUMPABLE"),
    (4, "PR_SET_DUMPABLE"),
    (15, "PR_SET_NAME"),
    (16, "PR_GET_NAME"),
    (22, "PR_SET_SECCOMP"),
    (35, "PR_SET_MM"),
    (38, "PR_SET_NO_NEW_PRIVS"),
    (0x5961_6d61, "PR_SET_PTRACER"),
]);

/// @brief The first requests of `ptrace`, and those to attach.
pub static TRACE: Names = Names::one_of(&[
    (0, "PTRACE_TRACEME"),
    (1, "PTRACE_PEEKTEXT"),
    (2, "PTRACE_PEEKDATA"),
    (3, "PTRACE_PEEKUSER"),
    (4, "PTRACE_POKETEXT"),
    (5, "PTRACE_POKEDATA"),
    (6, "PTRACE_POKEUSER"),
    (7, "PTRACE_CONT"),
    (8, "PTRACE_KILL"),
    (9, "PTRACE_SINGLESTEP"),
    (12, "PTRACE_GETREGS"),
    (13, "PTRACE_SETREGS"),
    (16, "PTRACE_ATTACH"),
    (17, "PTRACE_DETACH"),
    (24, "PTRACE_SYSCALL"),
    (0x4206, "PTRACE_SEIZE"),
]);

/// @brief The signals.
pub static SIGNAL: Names = Names::one_of(&[
    (1, "SIGHUP"),
    (2, "SIGINT"),
    (3, "SIGQUIT"),
    (4, "SIGILL"),
    (5, "SIGTRAP"),
    (6, "SIGABRT"),
    (7, "SIGBUS"),
    (8, "SIGFPE"),
    (9, "SIGKILL"),
    (10, "SIGUSR1"),
    (11, "SIGSEGV"),
    (12, "SIGUSR2"),
    (13, "SIGPIPE"),
    (14, "SIGALRM"),
    (15, "SIGTERM"),
    (16, "SIGSTKFLT"),
    (17, "SIGCHLD"),
    (18, "SIGCONT"),
    (19, "SIGSTOP"),
    (20, "SIGTSTP"),
    (21, "SIGTTIN"),
    (22, "SIGTTOU"),
    (23, "SIGURG"),
    (24, "SIGXCPU"),
    (25, "SIGXFSZ"),
    (26, "SIGVTALRM"),
    (27, "SIGPROF"),
    (28, "SIGWINCH"),
    (29, "SIGIO"),
    (30, "SIGPWR"),
    (31, "SIGSYS"),
]);

/// @brief The clocks.
pub static CLOCK: Names = Names::one_of(&[
    (0, "CLOCK_REALTIME"),
    (1, "CLOCK_MONOTONIC"),
    (2, "CLOCK_PROCESS_CPUTIME_ID"),
    (3, "CLOCK_THREAD_CPUTIME_ID"),
    (4, "CLOCK_MONOTONIC_RAW"),
    (5, "CLOCK_REALTIME_COARSE"),
    (6, "CLOCK_MONOTONIC_COARSE"),
    (7, "CLOCK_BOOTTIME"),
]);

/// @brief The flags of `clock_nanosleep`.
pub static TIMER: Names = Names::flags(&[(1, "TIMER_ABSTIME")]);

/// @brief What `rt_sigprocmask` does.
pub static MASK: Names = Names::one_of(&[(0, "SIG_BLOCK"), (1, "SIG_UNBLOCK"), (2, "SIG_SETMASK")]);

/// @brief The limits of a process.
pub static RESOURCE: Names = Names::one_of(&[
    (0, "RLIMIT_CPU"),
    (1, "RLIMIT_FSIZE"),
    (2, "RLIMIT_DATA"),
    (3, "RLIMIT_STACK"),
    (4, "RLIMIT_CORE"),
    (5, "RLIMIT_RSS"),
    (6, "RLIMIT_NPROC"),
    (7, "RLIMIT_NOFILE"),
    (8, "RLIMIT_MEMLOCK"),
    (9, "RLIMIT_AS"),
    (10, "RLIMIT_LOCKS"),
    (11, "RLIMIT_SIGPENDING"),
    (12, "RLIMIT_MSGQUEUE"),
    (13, "RLIMIT_NICE"),
    (14, "RLIMIT_RTPRIO"),
    (15, "RLIMIT_RTTIME"),
]);

/// @brief The flags of `getrandom`.
pub static RANDOM: Names = Names::flags(&[
    (1, "GRND_NONBLOCK"),
    (2, "GRND_RANDOM"),
    (4, "GRND_INSECURE"),
]);
