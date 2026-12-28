/*
 * @file limits.rs
 * @brief The resource limits of a process.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The resource limits of a process.

/// @brief `RLIM_INFINITY`.
const INFINITE: u64 = u64::MAX;

/// @brief The number of resources.
const COUNT: usize = 16;

/// @brief The soft and the hard limit of each resource, in the order of their
/// numbers. They are those of a usual system.
///
/// They are what the program reads and writes, and limit nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ResourceLimits([[u64; 2]; COUNT]);

impl Default for ResourceLimits {
    /// @brief The usual limits.
    ///
    /// @return The limits.
    fn default() -> Self {
        Self([
            // RLIMIT_CPU, RLIMIT_FSIZE and RLIMIT_DATA
            [INFINITE; 2],
            [INFINITE; 2],
            [INFINITE; 2],
            // RLIMIT_STACK
            [8 << 20, INFINITE],
            // RLIMIT_CORE and RLIMIT_RSS
            [0, INFINITE],
            [INFINITE; 2],
            // RLIMIT_NPROC
            [31_000; 2],
            // RLIMIT_NOFILE
            [1024, 524_288],
            // RLIMIT_MEMLOCK
            [8 << 20; 2],
            // RLIMIT_AS and RLIMIT_LOCKS
            [INFINITE; 2],
            [INFINITE; 2],
            // RLIMIT_SIGPENDING and RLIMIT_MSGQUEUE
            [31_000; 2],
            [819_200; 2],
            // RLIMIT_NICE and RLIMIT_RTPRIO
            [0; 2],
            [0; 2],
            // RLIMIT_RTTIME
            [INFINITE; 2],
        ])
    }
}

impl ResourceLimits {
    /// @brief Finds a limit.
    ///
    /// @param resource The argument of the system call. The kernel takes its
    /// lower half.
    ///
    /// @return The soft and the hard limit, or `None` if there is no such
    /// resource.
    pub fn get(&mut self, resource: u64) -> Option<&mut [u64; 2]> {
        let index = usize::try_from(resource & 0xffff_ffff).ok()?;
        self.0.get_mut(index)
    }
}
