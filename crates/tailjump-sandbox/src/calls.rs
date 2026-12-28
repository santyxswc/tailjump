/*
 * @file calls.rs
 * @brief The system calls that a confined process can make.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 0.7.0
 * @copyright Apache-2.0
 */

//! @brief The system calls that a confined process can make.

use seccompiler::{
    BackendError, BpfProgram, SeccompAction, SeccompCmpArgLen as Length, SeccompCmpOp as Compare,
    SeccompCondition, SeccompFilter, SeccompRule, TargetArch,
};

/// @brief The calls that are allowed with any argument.
///
/// None of them takes a path or makes something new outside of the process. The
/// first group was seen when every sample was analyzed. The second was not, and
/// has the calls that the libraries make in a case that is rare.
/// `docs/adr/0033-confine-the-process-before-the-analysis.md` has the
/// measurement.
const ALWAYS: [i64; 18] = [
    // The report, the trace and the rebuilt program.
    libc::SYS_write,
    libc::SYS_fsync,
    libc::SYS_close,
    // The allocators of glibc and of musl, with `mmap` below.
    libc::SYS_brk,
    libc::SYS_mremap,
    libc::SYS_munmap,
    libc::SYS_exit_group,
    // From here they were not seen. Several pieces in one write.
    libc::SYS_writev,
    // The allocators, when they give memory back.
    libc::SYS_madvise,
    // The keys of the hash maps of the standard library.
    libc::SYS_getrandom,
    // The time limit, where the kernel has no clock in the vDSO.
    libc::SYS_clock_gettime,
    // The locks of the standard library. A panic makes it.
    libc::SYS_futex,
    // A panic or an overflow of the stack ends with a message and `SIGABRT`,
    // and the stack of the handler is given back when a thread ends.
    libc::SYS_sigaltstack,
    libc::SYS_rt_sigprocmask,
    libc::SYS_rt_sigaction,
    libc::SYS_rt_sigreturn,
    libc::SYS_getpid,
    libc::SYS_gettid,
];

/// @brief What an instrumented build needs to write its profile when it ends.
/// It is never in a program that is published.
#[cfg(coverage)]
const COVERAGE: &[i64] = &[
    libc::SYS_mmap,
    libc::SYS_msync,
    libc::SYS_openat,
    #[cfg(target_arch = "x86_64")]
    libc::SYS_open,
    libc::SYS_read,
    libc::SYS_lseek,
    libc::SYS_fstat,
    libc::SYS_newfstatat,
    #[cfg(target_arch = "x86_64")]
    libc::SYS_stat,
    libc::SYS_fcntl,
    libc::SYS_ftruncate,
    #[cfg(target_arch = "x86_64")]
    libc::SYS_mkdir,
    libc::SYS_mkdirat,
    libc::SYS_uname,
    libc::SYS_prctl,
];

/// @brief The table of system calls of this processor. A call through another
/// one, such as that of 32 bits, ends the process.
const ARCHITECTURE: TargetArch = if cfg!(target_arch = "aarch64") {
    TargetArch::aarch64
} else {
    TargetArch::x86_64
};

/// @brief Gives the bits of a constant of C.
///
/// @param value The constant.
///
/// @return Its 32 bits.
fn bits(value: i32) -> u64 {
    value.cast_unsigned().into()
}

/// @brief Makes a rule about the arguments of a call.
///
/// @param conditions The number of each argument, how it is compared and with
/// what. All of them have to be true.
///
/// @return The rule.
///
/// @retval `Err(BackendError)` It is not valid.
fn rule(conditions: &[(u8, Compare, i32)]) -> Result<SeccompRule, BackendError> {
    let conditions = conditions.iter().map(|(argument, compare, value)| {
        SeccompCondition::new(*argument, Length::Dword, compare.clone(), bits(*value))
    });
    SeccompRule::new(conditions.collect::<Result<_, _>>()?)
}

/// @brief Makes the filter.
///
/// @param publish Whether a file without a name can get one.
///
/// @param process The number of this process, which is also that of its only
/// thread.
///
/// @return The program for the kernel.
///
/// @retval `Err(BackendError)` It is not valid.
pub fn filter(publish: bool, process: u32) -> Result<BpfProgram, BackendError> {
    let without = |bit| Compare::MaskedEq(bits(bit));
    let process = process.cast_signed();
    let mut rules = vec![
        // Memory that is not of a file and that nobody can execute.
        (
            libc::SYS_mmap,
            vec![rule(&[
                (2, without(libc::PROT_EXEC), 0),
                (3, without(libc::MAP_ANONYMOUS), libc::MAP_ANONYMOUS),
            ])?],
        ),
        (
            libc::SYS_mprotect,
            vec![rule(&[(2, without(libc::PROT_EXEC), 0)])?],
        ),
        // The two ways to end itself with `SIGABRT`: that of glibc and that of
        // musl.
        (
            libc::SYS_tgkill,
            vec![rule(&[
                (0, Compare::Eq, process),
                (2, Compare::Eq, libc::SIGABRT),
            ])?],
        ),
        (
            libc::SYS_tkill,
            vec![rule(&[
                (0, Compare::Eq, process),
                (1, Compare::Eq, libc::SIGABRT),
            ])?],
        ),
    ];
    if cfg!(debug_assertions) {
        // The standard library looks at whether a file is open before it closes
        // it, only in a build of this kind.
        rules.push((
            libc::SYS_fcntl,
            vec![rule(&[(1, Compare::Eq, libc::F_GETFD)])?],
        ));
    }
    if publish {
        // The name of an `UnnamedFile`. Landlock says in which directories.
        rules.push((
            libc::SYS_linkat,
            vec![rule(&[(4, Compare::Eq, libc::AT_SYMLINK_FOLLOW)])?],
        ));
    }
    // A call without rules is allowed with any argument.
    rules.extend(ALWAYS.map(|number| (number, Vec::new())));
    #[cfg(coverage)]
    rules.extend(COVERAGE.iter().map(|number| (*number, Vec::new())));
    SeccompFilter::new(
        rules.into_iter().collect(),
        SeccompAction::KillProcess,
        SeccompAction::Allow,
        ARCHITECTURE,
    )?
    .try_into()
}

/// @brief Opens the directory where an instrumented build writes its profile.
///
/// @return The directory, if there is one.
#[cfg(coverage)]
pub fn coverage_directory() -> Option<landlock::PathFd> {
    let file = std::env::var_os("LLVM_PROFILE_FILE")?;
    landlock::PathFd::new(std::path::Path::new(&file).parent()?).ok()
}

#[cfg(all(test, not(coverage)))]
#[expect(
    clippy::arithmetic_side_effects,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "a test can fail in this way"
)]
mod tests {
    use super::*;

    /// @brief What the filter returns to allow a call.
    const ALLOW: u32 = 0x7fff_0000;

    /// @brief What it returns to end the process.
    const KILL: u32 = 0x8000_0000;

    /// @brief `AUDIT_ARCH_AARCH64` or `AUDIT_ARCH_X86_64`.
    const NATIVE: u32 = if cfg!(target_arch = "aarch64") {
        0xc000_00b7
    } else {
        0xc000_003e
    };

    /// @brief The number of the process in these tests.
    const PROCESS: u32 = 4321;

    /// @brief Runs a filter as the kernel does.
    ///
    /// @param filter The filter.
    ///
    /// @param architecture The architecture of the call.
    ///
    /// @param number Its number.
    ///
    /// @param arguments Its arguments.
    ///
    /// @return What the filter says.
    fn answer(filter: &BpfProgram, architecture: u32, number: u32, arguments: [u64; 6]) -> u32 {
        let mut data = [number.to_le_bytes(), architecture.to_le_bytes()].concat();
        // The address of the instruction, which no rule looks at.
        data.extend([0; 8]);
        data.extend(arguments.iter().flat_map(|argument| argument.to_le_bytes()));
        let word = |at: u32| {
            let at = usize::try_from(at).expect("it is small");
            let bytes = data[at..at + 4].try_into().expect("four bytes");
            u32::from_le_bytes(bytes)
        };
        let (mut accumulator, mut next) = (0, 0);
        loop {
            let instruction = &filter[next];
            let value = instruction.k;
            let jump = |taken: bool| {
                usize::from(if taken {
                    instruction.jt
                } else {
                    instruction.jf
                })
            };
            next += 1;
            match instruction.code {
                0x05 => next += usize::try_from(value).expect("it is small"),
                0x06 => return value,
                0x15 => next += jump(accumulator == value),
                0x20 => accumulator = word(value),
                0x25 => next += jump(accumulator > value),
                0x35 => next += jump(accumulator >= value),
                0x54 => accumulator &= value,
                code => panic!("the filter has another instruction: {code:#x}"),
            }
        }
    }

    /// @brief Asks the filter about a call of this architecture.
    ///
    /// @param publish Whether there are files without a name.
    ///
    /// @param number Its number.
    ///
    /// @param arguments Its arguments.
    ///
    /// @return Whether it is allowed. If not, the process ends.
    fn allowed(publish: bool, number: i64, arguments: [u64; 6]) -> bool {
        let filter = filter(publish, PROCESS).expect("it is valid");
        let number = u32::try_from(number).expect("a number of a call");
        match answer(&filter, NATIVE, number, arguments) {
            ALLOW => true,
            KILL => false,
            other => panic!("another answer: {other:#x}"),
        }
    }

    #[test]
    fn only_the_calls_of_the_list_are_allowed_with_any_argument() {
        let filter = filter(true, PROCESS).expect("it is valid");
        for arguments in [[0; 6], [u64::MAX; 6]] {
            let allowed = (0..2000)
                .filter(|number| answer(&filter, NATIVE, *number, arguments) == ALLOW)
                .map(i64::from);
            let mut expected = ALWAYS.to_vec();
            if arguments == [0; 6] {
                // Changing memory to no access at all.
                expected.push(libc::SYS_mprotect);
            }
            expected.sort_unstable();
            assert_eq!(allowed.collect::<Vec<_>>(), expected);
        }
    }

    #[test]
    fn what_reaches_the_machine_is_not_in_the_list() {
        for number in [
            #[cfg(target_arch = "x86_64")]
            libc::SYS_open,
            libc::SYS_openat,
            libc::SYS_openat2,
            #[cfg(target_arch = "x86_64")]
            libc::SYS_creat,
            libc::SYS_read,
            #[cfg(target_arch = "x86_64")]
            libc::SYS_unlink,
            libc::SYS_unlinkat,
            #[cfg(target_arch = "x86_64")]
            libc::SYS_rename,
            libc::SYS_renameat2,
            #[cfg(target_arch = "x86_64")]
            libc::SYS_link,
            #[cfg(target_arch = "x86_64")]
            libc::SYS_symlink,
            #[cfg(target_arch = "x86_64")]
            libc::SYS_chmod,
            libc::SYS_fchmod,
            libc::SYS_socket,
            libc::SYS_connect,
            libc::SYS_execve,
            libc::SYS_execveat,
            #[cfg(target_arch = "x86_64")]
            libc::SYS_fork,
            #[cfg(target_arch = "x86_64")]
            libc::SYS_vfork,
            libc::SYS_clone,
            libc::SYS_clone3,
            libc::SYS_ptrace,
            libc::SYS_process_vm_writev,
            libc::SYS_kill,
            libc::SYS_memfd_create,
            libc::SYS_io_uring_setup,
            libc::SYS_bpf,
            libc::SYS_ioctl,
            libc::SYS_prctl,
            libc::SYS_seccomp,
        ] {
            assert!(!ALWAYS.contains(&number), "{number}");
            assert!(!allowed(true, number, [0; 6]), "{number}");
        }
    }

    #[test]
    fn no_memory_can_be_executed_or_come_from_a_file() {
        let map = |protection, flags| {
            let arguments = [0, 4096, protection, flags, u64::MAX, 0];
            allowed(true, libc::SYS_mmap, arguments)
        };
        let anonymous = bits(libc::MAP_ANONYMOUS | libc::MAP_PRIVATE);
        assert!(map(3, anonymous) && map(0, anonymous));
        for protection in 4..8 {
            assert!(!map(protection, anonymous));
            assert!(!allowed(
                true,
                libc::SYS_mprotect,
                [0, 4096, protection, 0, 0, 0]
            ));
        }
        assert!(!map(3, bits(libc::MAP_PRIVATE)));
        assert!(!map(1, bits(libc::MAP_SHARED)));
        assert!(allowed(true, libc::SYS_mprotect, [0, 4096, 3, 0, 0, 0]));
    }

    #[test]
    fn a_signal_can_only_abort_this_process() {
        let (process, abort) = (PROCESS.into(), bits(libc::SIGABRT));
        let send = |target, signal| {
            let of_group = allowed(true, libc::SYS_tgkill, [target, target, signal, 0, 0, 0]);
            let of_thread = allowed(true, libc::SYS_tkill, [target, signal, 0, 0, 0, 0]);
            assert_eq!(of_group, of_thread);
            of_group
        };
        assert!(send(process, abort));
        assert!(!send(process, bits(libc::SIGKILL)));
        assert!(!send(1, abort));
        assert!(!send(u64::MAX, abort));
    }

    #[test]
    fn a_name_is_only_given_if_there_is_a_file() {
        let link = |publish, flags| allowed(publish, libc::SYS_linkat, [0, 0, 0, 0, flags, 0]);
        assert!(link(true, bits(libc::AT_SYMLINK_FOLLOW)));
        assert!(!link(true, 0));
        assert!(!link(true, bits(libc::AT_EMPTY_PATH)));
        assert!(!link(false, bits(libc::AT_SYMLINK_FOLLOW)));
    }

    #[test]
    fn the_other_tables_of_calls_are_closed() {
        let filter = filter(true, PROCESS).expect("it is valid");
        // The 32-bit table, where 4 is write and 5 is open, and that of x32.
        for number in 0..512 {
            assert_eq!(answer(&filter, 0x4000_0003, number, [0; 6]), KILL);
            assert_eq!(answer(&filter, NATIVE, number | 1 << 30, [0; 6]), KILL);
        }
    }
}
