/*
 * @file linux.rs
 * @brief Landlock, seccomp and files without a name.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 0.7.0
 * @copyright Apache-2.0
 */

//! @brief Landlock, seccomp and files without a name.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::Path;

use landlock::{
    ABI, Access, AccessFs, AccessNet, LandlockStatus, PathBeneath, RestrictionStatus, Ruleset,
    RulesetAttr, RulesetCreatedAttr, RulesetError, RulesetStatus, Scope,
};
use rustix::fs::{AtFlags, CWD, Mode, OFlags};

use crate::{Landlock, Unavailable, calls};

/// @brief The newest rules of Landlock that are asked for. An older kernel
/// applies those that it knows.
const NEWEST: ABI = ABI::V10;

/// @brief A new file that only its owner can read, that nobody can execute, and
/// that has no name yet.
///
/// If it is dropped, or the process ends, nothing is left of it. It is made
/// with `O_TMPFILE`, which most file systems of Linux have and those of a
/// network do not.
#[derive(Debug)]
pub struct UnnamedFile {
    /// @brief The file.
    file: File,
    /// @brief The directory where its name will be. It is the same one until the
    /// end, even if somebody moves it.
    directory: OwnedFd,
    /// @brief Its name there.
    name: OsString,
}

impl UnnamedFile {
    /// @brief Makes the file, before the process is confined.
    ///
    /// @param path The name that it will have.
    ///
    /// @return The file, empty.
    ///
    /// @retval `Err(io::Error)` The directory does not exist, cannot be written,
    /// or is in a file system that has no such files.
    pub fn create(path: &Path) -> io::Result<Self> {
        let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        let parent = path.parent().map_or(OsStr::new(""), Path::as_os_str);
        let parent = if parent.is_empty() {
            OsStr::new(".")
        } else {
            parent
        };
        let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let directory = rustix::fs::open(parent, flags, Mode::empty())?;
        let flags = OFlags::TMPFILE | OFlags::WRONLY | OFlags::CLOEXEC;
        let mode = Mode::RUSR | Mode::WUSR;
        let file = rustix::fs::openat(&directory, ".", flags, mode)?;
        let file = Self {
            file: file.into(),
            directory,
            name: name.to_owned(),
        };
        // It gets its name through this path. Without /proc that would fail
        // after the analysis, which can take a minute.
        std::fs::symlink_metadata(file.descriptor())?;
        Ok(file)
    }

    /// @brief Gives the path of the open file in `/proc`.
    ///
    /// @return The path.
    fn descriptor(&self) -> String {
        format!("/proc/self/fd/{}", self.file.as_raw_fd())
    }

    /// @brief Writes it to the disk and gives it its name.
    ///
    /// It never replaces something. That includes a symbolic link, also one that
    /// leads nowhere.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(io::Error)` There is something with that name, or the file
    /// cannot be written. Nothing is left of it.
    pub fn publish(self) -> io::Result<()> {
        self.file.sync_all()?;
        let from = self.descriptor();
        // The flag is about the path in /proc, which is a link to the file.
        let flags = AtFlags::SYMLINK_FOLLOW;
        rustix::fs::linkat(CWD, from, &self.directory, &self.name, flags)?;
        Ok(())
    }
}

impl Write for UnnamedFile {
    /// @brief Writes some bytes.
    ///
    /// @param buf The bytes.
    ///
    /// @return How many were written.
    ///
    /// @retval `Err(io::Error)` The disk failed or is full.
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.file.write(buf)
    }

    /// @brief Does nothing, because there is no buffer.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(io::Error)` Never.
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// @brief Says which kernel this is.
///
/// @return Its release, such as `6.8.0-45-generic`.
#[must_use]
pub fn kernel_release() -> Option<String> {
    let name = rustix::system::uname();
    Some(name.release().to_string_lossy().into_owned())
}

/// @brief Says whether the process can never gain privileges, for example with
/// a program that is setuid. [`restrict_files`] and [`restrict_calls`] ask for
/// it before anything else.
///
/// It cannot be asked once the system calls are restricted.
///
/// @return Whether it cannot.
#[must_use]
pub fn no_new_privs() -> bool {
    rustix::thread::no_new_privs().unwrap_or(false)
}

/// @brief Restricts the calling thread with Landlock.
///
/// @param files The files that can still get their name.
///
/// @return What the kernel does.
///
/// @retval `Err(Unavailable)` It does nothing.
pub fn restrict_files<'a>(
    files: impl IntoIterator<Item = &'a UnnamedFile>,
) -> Result<Landlock, Unavailable> {
    let status = apply(files).map_err(|error| Unavailable::Landlock(error.to_string()))?;
    let reason = match (status.landlock, status.ruleset) {
        (_, RulesetStatus::NotEnforced) if !status.no_new_privs => {
            "the process can still gain privileges"
        }
        (LandlockStatus::NotEnabled, _) => "it is disabled in this kernel",
        (LandlockStatus::NotImplemented, _) => {
            "this kernel does not have it, or something forbids its use"
        }
        (_, RulesetStatus::NotEnforced) => "the kernel did not apply the rules",
        (
            LandlockStatus::Available {
                effective_abi,
                kernel_abi,
            },
            _,
        ) => {
            let applied = version(effective_abi);
            let abi = kernel_abi.and_then(|abi| abi.try_into().ok());
            return Ok(Landlock {
                abi: abi.unwrap_or(applied),
                applied,
            });
        }
    };
    Err(Unavailable::Landlock(reason.to_owned()))
}

/// @brief Applies the rules.
///
/// Everything that Landlock knows is forbidden, but for adding a file to the
/// directories of the files.
///
/// @param files The files.
///
/// @return What the kernel says.
///
/// @retval `Err(RulesetError)` A call failed.
fn apply<'a>(
    files: impl IntoIterator<Item = &'a UnnamedFile>,
) -> Result<RestrictionStatus, RulesetError> {
    let mut rules = Ruleset::default()
        .handle_access(AccessFs::from_all(NEWEST))?
        .handle_access(AccessNet::from_all(NEWEST))?
        .scope(Scope::from_all(NEWEST))?
        .create()?;
    for file in files {
        rules = rules.add_rule(PathBeneath::new(&file.directory, AccessFs::MakeReg))?;
    }
    #[cfg(coverage)]
    if let Some(directory) = calls::coverage_directory() {
        rules = rules.add_rule(PathBeneath::new(directory, AccessFs::from_all(NEWEST)))?;
    }
    rules.restrict_self()
}

/// @brief Gives the number of a version of Landlock.
///
/// @param abi The version.
///
/// @return The number.
#[expect(
    clippy::as_conversions,
    reason = "reads the discriminant of an enum that starts at 0"
)]
const fn version(abi: ABI) -> u32 {
    abi as u32
}

/// @brief Leaves the process with the system calls that it needs to compute and
/// to write what it found. Another one ends it with `SIGSYS`.
///
/// @param publish Whether an [`UnnamedFile`] can still get its name.
///
/// @return Nothing.
///
/// @retval `Err(Unavailable)` The kernel did not take the filter.
pub fn restrict_calls(publish: bool) -> Result<(), Unavailable> {
    let filter = calls::filter(publish, std::process::id())
        .map_err(|error| Unavailable::Seccomp(error.to_string()))?;
    // All the threads get it, or none does and this fails.
    seccompiler::apply_filter_all_threads(&filter)
        .map_err(|error| Unavailable::Seccomp(error.to_string()))
}
