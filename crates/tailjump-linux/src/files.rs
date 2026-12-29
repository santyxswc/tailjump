/*
 * @file files.rs
 * @brief The files that a process can open.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief The files that a process can open.
//!
//! There is no way from here to the files of the host. A path that the program
//! gives is only compared with those that the emulator knows, one provider
//! after the other: the program itself, and then the files that the analyst
//! gave. What no provider has does not exist, and is recorded.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use tailjump_core::mem::ObjectId;

use crate::errno::Errno;

/// @brief `PATH_MAX`: the largest path, with its NUL.
pub(crate) const PATH_MAX: usize = 4096;

/// @brief `NAME_MAX`: the largest part of a path.
const NAME_MAX: usize = 255;

/// @brief What a path leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// @brief The object with the bytes of the file.
    pub object: ObjectId,
    /// @brief If the path is a symbolic link, what it says.
    pub link: Option<Vec<u8>>,
    /// @brief Whether it is the program that is running, which cannot be
    /// written.
    pub running: bool,
}

/// @brief A source of files.
pub trait Provider {
    /// @brief Looks for a file.
    ///
    /// @param path An absolute path without `.`, `..` and repeated slashes. It
    /// can have any other byte.
    ///
    /// @return The file, or `None` if this provider does not have it.
    fn find(&self, path: &[u8]) -> Option<Node>;
}

/// @brief The file under analysis: its path, and `/proc/self/exe` if it is a
/// program.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Program {
    /// @brief The absolute path that the program sees.
    path: Vec<u8>,
    /// @brief Its bytes.
    object: ObjectId,
    /// @brief Whether it is a library that a program loaded.
    library: bool,
}

impl Provider for Option<Program> {
    /// @brief Finds the program.
    ///
    /// @param path The path.
    ///
    /// @return The program, if the path is one of the two.
    fn find(&self, path: &[u8]) -> Option<Node> {
        let program = self.as_ref()?;
        let link = path == b"/proc/self/exe" || path == b"/proc/thread-self/exe";
        let link = link && !program.library;
        (link || path == program.path).then(|| Node {
            object: program.object,
            link: link.then(|| program.path.clone()),
            running: !program.library,
        })
    }
}

/// @brief The files that the analyst gave, by path.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Given(BTreeMap<Vec<u8>, ObjectId>);

impl Provider for Given {
    /// @brief Finds a file.
    ///
    /// @param path The path.
    ///
    /// @return The file, if it was given.
    fn find(&self, path: &[u8]) -> Option<Node> {
        self.0.get(path).map(|object| Node {
            object: *object,
            link: None,
            running: false,
        })
    }
}

/// @brief Something that is there instead of the dynamic linker, for a program
/// that only wants to start it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct StandIn(Option<ObjectId>);

/// @brief Tells whether a path is of a dynamic linker for x86-64.
///
/// @param path The path.
///
/// @return Whether its name is one: `ld-linux-x86-64.so.2` of glibc,
/// `ld-musl-x86_64.so.1`, `ld64-uClibc.so.1` and the like, in any directory, or
/// `linker64` of Android.
fn is_dynamic_linker(path: &[u8]) -> bool {
    let name = path.rsplit(|byte| *byte == b'/').next().unwrap_or_default();
    let library = name.windows(3).any(|part| part == b".so");
    name == b"linker64" || library && (name.starts_with(b"ld-") || name.starts_with(b"ld64"))
}

impl Provider for StandIn {
    /// @brief Finds the dynamic linker.
    ///
    /// @param path The path.
    ///
    /// @return What there is instead, if there is something.
    fn find(&self, path: &[u8]) -> Option<Node> {
        let object = self.0.filter(|_| is_dynamic_linker(path))?;
        Some(Node {
            object,
            link: None,
            running: false,
        })
    }
}

/// @brief The paths that the program asked for and do not exist.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MissingFiles {
    /// @brief The first ones, at most [`MissingFiles::KEPT`].
    first: Vec<Vec<u8>>,
    /// @brief How many there were.
    total: u64,
}

impl MissingFiles {
    /// @brief How many are kept. Each one has less than 4096 bytes.
    pub const KEPT: usize = 256;

    /// @brief Gives the first paths.
    ///
    /// @return At most [`MissingFiles::KEPT`], in order and as the program wrote
    /// them. The bytes are hostile.
    #[must_use]
    pub fn first(&self) -> &[Vec<u8>] {
        &self.first
    }

    /// @brief Counts the requests.
    ///
    /// @return All of them, also those that were not kept.
    #[must_use]
    pub const fn total(&self) -> u64 {
        self.total
    }
}

/// @brief All the files of a process.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Files {
    /// @brief The program.
    program: Option<Program>,
    /// @brief What the analyst gave.
    given: Given,
    /// @brief What there is instead of a dynamic linker.
    stand_in: StandIn,
    /// @brief What was asked for in vain.
    missing: MissingFiles,
}

/// @brief Makes a path absolute, without looking at any file.
///
/// Linux follows each part, so `a/..` fails there if `a` does not exist. Here
/// it does not.
///
/// @param directory The parts of the directory where a relative path starts.
///
/// @param path The path.
///
/// @return The absolute path, without a slash at the end.
///
/// @retval `Err(Errno)` It is empty, or a part of it is too long.
fn absolute(directory: &[u8], path: &[u8]) -> Result<Vec<u8>, Errno> {
    if path.is_empty() {
        return Err(Errno::Enoent);
    }
    let start = if path.starts_with(b"/") {
        &[]
    } else {
        directory
    };
    let split = |path| <[u8]>::split(path, |byte| *byte == b'/');
    let mut parts: Vec<&[u8]> = Vec::new();
    for part in split(start).chain(split(path)) {
        match part {
            b"" | b"." => {}
            b".." => {
                parts.pop();
            }
            part if part.len() > NAME_MAX => return Err(Errno::Enametoolong),
            part => parts.push(part),
        }
    }
    let mut result = Vec::new();
    for part in parts {
        result.push(b'/');
        result.extend_from_slice(part);
    }
    if result.is_empty() {
        result.push(b'/');
    }
    Ok(result)
}

impl Files {
    /// @brief The files of a process that has only its program.
    ///
    /// @param path Path of the program. It is what `/proc/self/exe` says. The
    /// directory of the program is also where relative paths start.
    ///
    /// @param object The object with the file. Somebody has to hold it.
    ///
    /// @return The files.
    #[must_use]
    pub fn new(path: &[u8], object: ObjectId) -> Self {
        let path = absolute(b"", path).unwrap_or_else(|_| path.to_vec());
        Self {
            program: Some(Program {
                path,
                object,
                library: false,
            }),
            ..Self::default()
        }
    }

    /// @brief Says that the file is not the program that is running, but a
    /// library of it. Its path still leads to it, and `/proc/self/exe` leads
    /// nowhere.
    ///
    /// @return The files.
    pub(crate) fn for_library(mut self) -> Self {
        if let Some(program) = &mut self.program {
            program.library = true;
        }
        self
    }

    /// @brief Adds a file that the program can read and cannot write.
    ///
    /// @param path Its path. One that is not absolute starts in the directory
    /// of the program.
    ///
    /// @param object The object with its bytes. Somebody has to hold it.
    ///
    /// @return The files.
    ///
    /// @retval `Err(Errno)` The path is empty, or a part of it is too long.
    pub fn with(mut self, path: &[u8], object: ObjectId) -> Result<Self, Errno> {
        let path = absolute(self.directory(), path)?;
        self.given.0.insert(path, object);
        Ok(self)
    }

    /// @brief Puts a file where a program looks for its dynamic linker. A file
    /// that was given with the same path goes before it.
    ///
    /// @param object The object with its bytes. Somebody has to hold it.
    ///
    /// @return The files.
    #[must_use]
    pub const fn with_stand_in(mut self, object: ObjectId) -> Self {
        self.stand_in = StandIn(Some(object));
        self
    }

    /// @brief Tells what an object is to the program.
    ///
    /// @param object The object.
    ///
    /// @return `Some(false)` if it is a file that the analyst gave, `Some(true)`
    /// if it is what there is instead of a dynamic linker, and `None` if it is
    /// anything else, such as the program.
    #[must_use]
    pub fn is_stand_in(&self, object: ObjectId) -> Option<bool> {
        if self.given.0.values().any(|it| *it == object) {
            return Some(false);
        }
        (self.stand_in.0 == Some(object)).then_some(true)
    }

    /// @brief Gives what the program asked for and does not exist.
    ///
    /// @return The paths.
    #[must_use]
    pub const fn missing(&self) -> &MissingFiles {
        &self.missing
    }

    /// @brief Tells whether an object is one of these files.
    ///
    /// @param object The object.
    ///
    /// @return Whether it is. The program can read them and not write them.
    pub(crate) fn has(&self, object: ObjectId) -> bool {
        let program = self.program.as_ref().map(|it| it.object);
        program == Some(object) || self.is_stand_in(object).is_some()
    }

    /// @brief Gives the path of the program.
    ///
    /// @return The path, or nothing if there is no program.
    pub(crate) fn program_path(&self) -> &[u8] {
        self.program.as_ref().map_or(&[], |it| &it.path)
    }

    /// @brief Makes a path of the program absolute, if no file is there.
    ///
    /// @param path What the program gave, without the NUL.
    ///
    /// @return The absolute path, or `None` if it leads to one of these files, is
    /// wrong or can only be a directory.
    pub(crate) fn vacant(&self, path: &[u8]) -> Option<Vec<u8>> {
        let clean = absolute(self.directory(), path).ok()?;
        let directory = path.ends_with(b"/") || path.ends_with(b"/.");
        (!directory && self.find(&clean).is_none()).then_some(clean)
    }

    /// @brief Gives the directory where relative paths start.
    ///
    /// @return That of the program, without a slash at the end.
    fn directory(&self) -> &[u8] {
        let path = self.program_path();
        let name = path.iter().rposition(|byte| *byte == b'/');
        path.get(..name.unwrap_or_default()).unwrap_or_default()
    }

    /// @brief Asks each provider for a file.
    ///
    /// @param path An absolute path.
    ///
    /// @return What the first one that has it says.
    fn find(&self, path: &[u8]) -> Option<Node> {
        let chain: [&dyn Provider; 3] = [&self.program, &self.given, &self.stand_in];
        chain.iter().find_map(|provider| provider.find(path))
    }

    /// @brief Finds a file for the program.
    ///
    /// @param path What the program gave, without the NUL.
    ///
    /// @return The file.
    ///
    /// @retval `Err(Errno)` It does not exist, and it was recorded, or the path
    /// is wrong.
    pub(crate) fn look_up(&mut self, path: &[u8]) -> Result<Node, Errno> {
        let clean = absolute(self.directory(), path)?;
        if let Some(node) = self.find(&clean) {
            let directory = path.ends_with(b"/") || path.ends_with(b"/.");
            return if directory {
                Err(Errno::Enotdir)
            } else {
                Ok(node)
            };
        }
        let slashes = clean.iter().enumerate().filter(|(_, byte)| **byte == b'/');
        for (end, _) in slashes {
            if clean.get(..end).is_some_and(|it| self.find(it).is_some()) {
                return Err(Errno::Enotdir);
            }
        }
        self.missing.total = self.missing.total.saturating_add(1);
        if self.missing.first.len() < MissingFiles::KEPT {
            self.missing.first.push(path.to_vec());
        }
        Err(Errno::Enoent)
    }
}
