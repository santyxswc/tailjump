/*
 * @file lib.rs
 * @brief Confines the process of tailjump.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 0.7.0
 * @copyright Apache-2.0
 */

//! @brief Confines the process of tailjump.
//!
//! The emulator has no `unsafe` code, and a sample that finds an error in it
//! should not gain anything anyway. Before the process looks at the file, it
//! gives up what it does not need, and the kernel does not give it back:
//!
//! 1. The files that it will write are made with [`UnnamedFile::create`]. They
//!    have no name until [`UnnamedFile::publish`].
//! 2. [`restrict_files`] uses Landlock. The process can add a file to the
//!    directories of step 1, and nothing else: it cannot read, change or remove
//!    a file, or connect to something.
//! 3. [`restrict_calls`] uses seccomp. A system call that is not in a short list
//!    ends the process.
//!
//! [`confine`] does the last two. Both last until the process ends.
//!
//! It is only for Linux, on x86-64 and arm64. On other systems every function says that
//! there is no confinement.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::unreachable,
    clippy::todo,
    clippy::unimplemented,
    clippy::as_conversions
)]

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod calls;
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
#[path = "linux.rs"]
mod system;
#[cfg(not(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
)))]
#[path = "other.rs"]
mod system;

use std::error::Error;
use std::fmt::{self, Display, Formatter};

pub use system::{UnnamedFile, kernel_release, no_new_privs, restrict_calls, restrict_files};

/// @brief What Landlock does in this kernel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Landlock {
    /// @brief The version of its interface in the kernel, from 1.
    pub abi: u32,
    /// @brief The newest version whose rules are applied, which is not above
    /// `abi`.
    pub applied: u32,
}

impl Landlock {
    /// @brief Says what the rules are about.
    ///
    /// The first version already covers reading, writing, creating, removing and
    /// executing files. Seccomp refuses everything in this list too, whatever
    /// the version is.
    ///
    /// @return A name for each thing that the kernel controls.
    #[must_use]
    pub fn covers(&self) -> Vec<&'static str> {
        [
            (1, "files"),
            (4, "TCP"),
            (5, "devices"),
            (6, "signals and abstract sockets"),
            (9, "named sockets"),
            (10, "UDP"),
        ]
        .into_iter()
        .filter(|(since, _)| *since <= self.applied)
        .map(|(_, name)| name)
        .collect()
    }
}

/// @brief Why the process is not confined.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Unavailable {
    /// @brief There is nothing for this system.
    System,
    /// @brief Landlock does not work. It has the reason.
    Landlock(String),
    /// @brief Seccomp does not work. It has the reason.
    Seccomp(String),
}

impl Display for Unavailable {
    /// @brief Writes the reason in one line.
    ///
    /// @param f Destination.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(fmt::Error)` The destination failed.
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::System => f.write_str("it is only possible in Linux, on x86-64 and arm64"),
            Self::Landlock(reason) => write!(f, "Landlock is not available: {reason}"),
            Self::Seccomp(reason) => write!(f, "seccomp is not available: {reason}"),
        }
    }
}

impl Error for Unavailable {}

/// @brief Confines the process until it ends.
///
/// It has to have one thread, because Landlock only restricts the one that
/// calls it. A process that was not confined completely can be in part, so what
/// is left to do after an error is to end.
///
/// @param files The files that can still get their name.
///
/// @return What Landlock does. Seccomp has no versions.
///
/// @retval `Err(Unavailable)` One of the two is missing.
pub fn confine<'a>(
    files: impl IntoIterator<Item = &'a UnnamedFile>,
) -> Result<Landlock, Unavailable> {
    let files: Vec<_> = files.into_iter().collect();
    let landlock = restrict_files(files.iter().copied())?;
    restrict_calls(!files.is_empty())?;
    Ok(landlock)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_newer_kernel_covers_more() {
        let covers = |applied| {
            let landlock = Landlock { abi: 11, applied };
            landlock.covers().len()
        };
        assert_eq!(
            [0, 1, 3, 4, 5, 6, 8, 9, 10].map(covers),
            [0, 1, 1, 2, 3, 4, 4, 5, 6]
        );
    }

    #[test]
    fn the_reasons_are_different() {
        let reasons = [
            Unavailable::System,
            Unavailable::Landlock("a".to_owned()),
            Unavailable::Seccomp("a".to_owned()),
        ];
        let texts: std::collections::BTreeSet<_> =
            reasons.iter().map(ToString::to_string).collect();
        assert_eq!(texts.len(), 3);
    }
}
