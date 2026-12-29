/*
 * @file native.rs
 * @brief Runs the programs on this processor.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

//! @brief Runs the programs on this processor, the original ones and those that
//! were rebuilt.

use std::fs;
use std::path::Path;
use std::process::Command;

use tailjump_elf::{SegmentKind, parse};

use crate::kernel_diff::runner::WorkDir;

/// @brief Where the programs are executed.
#[derive(Clone, Copy)]
pub struct Native<'a> {
    /// @brief Where they are written.
    pub work: &'a WorkDir,
    /// @brief The dynamic linkers of the samples, for the ones that this system
    /// does not have.
    pub linkers: &'a Path,
}

/// @brief Finds the dynamic linker that a program asks for.
///
/// @param file The program.
///
/// @return Its path, or `None` if it asks for none.
fn interpreter(file: &[u8]) -> Option<String> {
    let elf = parse(file).ok()?;
    let mut segments = elf.segments().iter();
    let segment = segments.find(|segment| segment.kind() == SegmentKind::Interp)?;
    let start = usize::try_from(segment.p_offset).ok()?;
    let size = usize::try_from(segment.p_filesz).ok()?;
    let path = file.get(start..start.checked_add(size)?)?;
    let path = path.strip_suffix(b"\0")?;
    Some(std::str::from_utf8(path).ok()?.to_owned())
}

/// @brief The program of `samples/build.sh` that loads a library and calls its
/// function, and the dynamic linker that it needs. Both are with the linkers.
const LOAD: [&str; 2] = ["ld-musl-x86_64.so.1", "load"];

impl Native<'_> {
    /// @brief Loads a library with its dynamic linker, which calls its
    /// initialization, and calls the function that it has.
    ///
    /// @param file The library.
    ///
    /// @return As [`execute`](Self::execute).
    ///
    /// @retval `Err(String)` It cannot be executed.
    pub fn load(&self, file: &[u8]) -> Result<(Option<i32>, Vec<u8>), String> {
        let path = self.work.path().join("library");
        self.work.write_executable("library", file)?;
        let [linker, load] = LOAD.map(|name| self.linkers.join(name));
        let output = Command::new(linker)
            .args([&load, &path])
            .env_clear()
            .output();
        fs::remove_file(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        let output = output.map_err(|error| error.to_string())?;
        Ok((output.status.code(), output.stdout))
    }

    /// @brief Runs a rebuilt file and the original.
    ///
    /// @param made The rebuilt file.
    ///
    /// @param original The original.
    ///
    /// @param library Whether they are libraries.
    ///
    /// @return Whether both do the same.
    ///
    /// @retval `Err(String)` The original does not work.
    pub fn same(&self, made: &[u8], original: &[u8], library: bool) -> Result<bool, String> {
        let run = |file| {
            if library {
                self.load(file)
            } else {
                self.execute(file)
            }
        };
        let expected = run(original)?;
        if expected.0 != Some(0) {
            return Err("the original does not work".to_owned());
        }
        Ok(run(made).is_ok_and(|found| found == expected))
    }

    /// @brief Runs a program.
    ///
    /// A dynamic one whose linker is not in this system is given to the linker of
    /// the samples, which loads it and starts it as the kernel would.
    ///
    /// @param file The program.
    ///
    /// @return Its exit code, `None` if a signal ended it, and its output.
    ///
    /// @retval `Err(String)` It cannot be executed.
    pub fn execute(&self, file: &[u8]) -> Result<(Option<i32>, Vec<u8>), String> {
        // Both have the same name, because a program can print it.
        let path = self.work.path().join("program");
        let mut command = match interpreter(file) {
            Some(linker) if !Path::new(&linker).exists() => {
                let name = Path::new(&linker).file_name();
                let mut command = Command::new(self.linkers.join(name.ok_or("no linker")?));
                command.arg(&path);
                command
            }
            _ => Command::new(&path),
        };
        self.work.write_executable("program", file)?;
        // Only the programs of UPX take the argument into account.
        let output = command.arg("--version").env_clear().output();
        fs::remove_file(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        let output = output.map_err(|error| error.to_string())?;
        Ok((output.status.code(), output.stdout))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tailjump_elf::{Header, Segment};

    #[test]
    fn the_linker_of_a_program_is_read() {
        let program = |p_type, path: &[u8]| {
            let header = Header {
                e_phnum: 1,
                ..Header::default()
            };
            let segment = Segment {
                p_type,
                p_offset: 120,
                p_filesz: path.len() as u64,
                p_memsz: path.len() as u64,
                ..Segment::default()
            };
            [&header.to_bytes()[..], &segment.to_bytes(), path].concat()
        };
        let found = interpreter(&program(3, b"/lib/ld.so\0"));
        assert_eq!(found.as_deref(), Some("/lib/ld.so"));
        assert_eq!(interpreter(&program(3, b"/lib/ld.so")), None);
        assert_eq!(interpreter(&program(1, b"/lib/ld.so\0")), None);
        assert_eq!(interpreter(b""), None);
    }
}
