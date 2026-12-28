/*
 * @file sandbox.rs
 * @brief Confines the process before it looks at a hostile file.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 0.7.0
 * @copyright Apache-2.0
 */

//! @brief Confines the process before it looks at a hostile file.
//!
//! Every command that reads one does the same: it reads the files of the
//! analyst, makes those that it will write, calls [`Sandbox::enter`], and only
//! then looks at what it read.

use clap::Args;
use serde::Serialize;
use tailjump_sandbox::{UnnamedFile, confine};

use crate::exit::Exit;
use crate::output;

/// @brief The option of the commands that read a hostile file.
#[derive(Debug, Clone, Copy, Args)]
pub struct Sandbox {
    /// @brief Whether the process stays as it is.
    #[arg(
        long,
        help = "Do not confine this process with Landlock and seccomp; without this option, a kernel that cannot do it is an error"
    )]
    no_sandbox: bool,
}

/// @brief Which confinement was in force, for the report.
///
/// It is the same in every machine, because a process is confined completely or
/// does not look at the file. `tailjump doctor` says what this machine has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Confinement {
    /// @brief Whether Landlock restricted files, sockets and signals.
    landlock: bool,
    /// @brief Whether seccomp restricted the system calls.
    seccomp: bool,
    /// @brief Whether the process could not gain privileges.
    no_new_privs: bool,
}

impl Confinement {
    /// @brief Explains it in one line.
    ///
    /// @return The explanation.
    pub const fn describe(self) -> &'static str {
        if self.landlock && self.seccomp && self.no_new_privs {
            "Landlock and seccomp"
        } else {
            "NONE, because of --no-sandbox"
        }
    }
}

/// @brief A report with the confinement of the process that made it.
#[derive(Debug, Serialize)]
pub struct Confined<'a, T: Serialize> {
    /// @brief What the library says.
    #[serde(flatten)]
    pub report: &'a T,
    /// @brief The confinement.
    pub confinement: Confinement,
}

impl Sandbox {
    /// @brief Says whether the process will be confined.
    ///
    /// @return Whether it will.
    pub const fn is_wanted(self) -> bool {
        !self.no_sandbox
    }

    /// @brief Confines the process until it ends.
    ///
    /// @param files The files that it can still write.
    ///
    /// @return The confinement that is in force.
    ///
    /// @retval `Err(Exit)` This machine cannot do it, and the analyst did not
    /// say that it does not matter. The error has been reported.
    pub fn enter<'a>(
        self,
        files: impl IntoIterator<Item = &'a UnnamedFile>,
    ) -> Result<Confinement, Exit> {
        if self.is_wanted()
            && let Err(error) = confine(files)
        {
            output::complain(&format!(
                "cannot confine this process, so the file is not analyzed. {error}. See tailjump \
                 doctor, or use --no-sandbox in a machine that can be lost"
            ));
            return Err(Exit::Unconfined);
        }
        Ok(Confinement {
            landlock: self.is_wanted(),
            seccomp: self.is_wanted(),
            no_new_privs: self.is_wanted(),
        })
    }
}
