/*
 * @file proc.rs
 * @brief The files of `/proc` that are made when they are opened.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

//! @brief The files of `/proc` that are made when they are opened.
//!
//! There are two:
//!
//! * `/proc/self/status`, with the lines that say who the process is and who
//!   traces it (`proc_pid_status` in `fs/proc/array.c`). The ones about its
//!   memory, its signals and its processors are not there.
//! * `/proc/self/auxv`, the auxiliary vector as the kernel made it
//!   (`proc_pid_auxv` in `fs/proc/base.c`). What the process writes over the one
//!   in its stack does not change it.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::binfmt::USER;
use crate::process::Process;
use crate::syscalls::{PARENT_PID, PID};

/// @brief The most bytes of the name of a process, without the NUL
/// (`TASK_COMM_LEN`).
const LONGEST_NAME: usize = 15;

/// @brief Makes a file.
///
/// @param path An absolute path, without `.`, `..` and repeated slashes.
///
/// @param process The process that opens it.
///
/// @return Its contents, or `None` if it is none of these.
pub(crate) fn contents(path: &[u8], process: &Process) -> Option<Vec<u8>> {
    let own = format!("/proc/{PID}/");
    let name = path.strip_prefix(b"/proc/self/");
    match name.or_else(|| path.strip_prefix(own.as_bytes()))? {
        b"status" => Some(status(process)),
        b"auxv" => Some(process.vector.clone()),
        _ => None,
    }
}

/// @brief Writes the name of a process as the kernel does.
///
/// @param path The path of its program.
///
/// @return The start of the last part, with the line breaks and the backslashes
/// escaped.
fn name(path: &[u8]) -> Vec<u8> {
    let name = path.rsplit(|byte| *byte == b'/').next().unwrap_or_default();
    let mut escaped = Vec::new();
    for byte in name.iter().take(LONGEST_NAME) {
        match byte {
            b'\n' => escaped.extend(b"\\n"),
            b'\\' => escaped.extend(b"\\\\"),
            byte => escaped.push(*byte),
        }
    }
    escaped
}

/// @brief Writes `/proc/self/status`.
///
/// @param process The process.
///
/// @return The file.
fn status(process: &Process) -> Vec<u8> {
    let tracer = if process.traced { PARENT_PID } else { 0 };
    let mut text = Vec::from(b"Name:\t");
    text.extend(name(process.files.program_path()));
    let rest: String = format!(
        "\nUmask:\t0022\nState:\tR (running)\nTgid:\t{PID}\nNgid:\t0\nPid:\t{PID}\n\
         PPid:\t{PARENT_PID}\nTracerPid:\t{tracer}\n\
         Uid:\t{USER}\t{USER}\t{USER}\t{USER}\nGid:\t{USER}\t{USER}\t{USER}\t{USER}\n\
         FDSize:\t64\nGroups:\t{USER} \nNStgid:\t{PID}\nNSpid:\t{PID}\nNSpgid:\t{PID}\n\
         NSsid:\t{PARENT_PID}\nKthread:\t0\nThreads:\t1\n"
    );
    text.extend(rest.into_bytes());
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_written_as_the_kernel_does() {
        assert_eq!(
            name(b"/bin/a_very_long_name_of_a_program"),
            b"a_very_long_nam"
        );
        assert_eq!(name(b"/bin/a\nb\\c"), b"a\\nb\\\\c");
        assert_eq!(name(b""), b"");
    }
}
