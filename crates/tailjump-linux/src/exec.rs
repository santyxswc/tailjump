/*
 * @file exec.rs
 * @brief Starts a program, as execve does.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Starts a program, as execve does.
//!
//! ```
//! use tailjump_core::inst::Gpr;
//! use tailjump_core::mem::Limits;
//! use tailjump_elf::{Header, Segment, parse};
//! use tailjump_linux::binfmt::{Launch, Layout};
//! use tailjump_linux::exec::{Program, exec};
//!
//! let header = Header { e_entry: 0x40_0078, e_phnum: 1, ..Header::default() };
//! let code = Segment {
//!     p_type: 1, p_flags: 5, p_vaddr: 0x40_0000, p_filesz: 121, p_memsz: 121,
//!     ..Segment::default()
//! };
//! let file = [&header.to_bytes()[..], &code.to_bytes(), &[0xc3]].concat();
//!
//! let limits = Limits {
//!     pages: 100,
//!     mapping_size: u64::MAX,
//!     mappings: 100,
//!     object_size: u64::MAX,
//!     objects: 10,
//! };
//! let started = exec(&Program {
//!     file: &file,
//!     elf: &parse(&file)?,
//!     launch: Launch {
//!         path: b"/home/user/program",
//!         arguments: &[b"program".to_vec()],
//!         environment: &[],
//!         random: [0; 16],
//!     },
//!     files: &[(b"/etc/hostname".to_vec(), b"host\n".to_vec())],
//!     layout: Layout::default(),
//!     limits,
//!     output_limit: 1024,
//! })?;
//! assert_eq!(started.cpu.rip(), 0x40_0078);
//! assert_eq!(started.cpu.gpr(Gpr::Rsp) % 16, 0);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use alloc::vec::Vec;
use core::error::Error;
use core::fmt;

use tailjump_core::cpu::Cpu;
use tailjump_core::inst::Gpr;
use tailjump_core::mem::{
    AddressSpace, Backing, Limit, Limits, MapError, ObjectError, ObjectId, Overlap, PageRange,
    Permissions,
};
use tailjump_elf::Elf;

use crate::binfmt::{Image, Launch, Layout, LoadError, StackError, fill_stack, load, map_stack};
use crate::clock::START;
use crate::files::Files;
use crate::process::Process;

/// @brief A program and all that decides how it starts.
#[derive(Debug, Clone, Copy)]
pub struct Program<'a> {
    /// @brief Contents of the whole file.
    pub file: &'a [u8],
    /// @brief Its headers.
    pub elf: &'a Elf<'a>,
    /// @brief What it receives. The path is also the one that it sees in
    /// `/proc/self/exe`.
    pub launch: Launch<'a>,
    /// @brief Path and contents of the other files that it can open.
    pub files: &'a [(Vec<u8>, Vec<u8>)],
    /// @brief Where the kernel puts things.
    pub layout: Layout,
    /// @brief What its memory can take from the host. Each file is an object,
    /// and takes the pages that it fills.
    pub limits: Limits,
    /// @brief The most bytes that it can write to its outputs.
    pub output_limit: usize,
}

/// @brief A program that has not executed its first instruction.
#[derive(Debug, Clone)]
pub struct Started {
    /// @brief The registers.
    pub cpu: Cpu,
    /// @brief The memory.
    pub space: AddressSpace,
    /// @brief The process.
    pub process: Process,
    /// @brief Where the file is.
    pub image: Image,
}

/// @brief Why a program did not start.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ExecError {
    /// @brief The file was not mapped.
    Load(LoadError),
    /// @brief The stack was not made.
    Stack(StackError),
    /// @brief It starts in an interpreter, which is not loaded here. This is its
    /// path, and the bytes are hostile.
    Interpreter(Vec<u8>),
    /// @brief The emulator does not grant what the other files take.
    Limit(Limit),
    /// @brief The path of one of the other files is not valid. This is its
    /// index.
    Path(usize),
    /// @brief It has to start as a library, and has no `DT_INIT`.
    NoInitialization,
}

impl fmt::Display for ExecError {
    /// @brief Writes a sentence that explains the error.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Load(error) => error.fmt(f),
            Self::Stack(error) => error.fmt(f),
            Self::Interpreter(path) => write!(
                f,
                "it is dynamically linked, and its interpreter {} is not loaded",
                path.escape_ascii()
            ),
            Self::Limit(limit) => limit.fmt(f),
            Self::Path(index) => write!(f, "the path of the file {index} is not valid"),
            Self::NoInitialization => {
                f.write_str("it has no DT_INIT, which is where a library starts")
            }
        }
    }
}

impl Error for ExecError {}

impl From<ObjectError> for ExecError {
    /// @brief Wraps an error about an object that was not made.
    ///
    /// @param error The error.
    ///
    /// @return The reason.
    fn from(error: ObjectError) -> Self {
        match error {
            ObjectError::Limit(limit) => Self::Limit(limit),
            // Creating one gives no other error.
            _ => Self::Limit(Limit::Objects),
        }
    }
}

impl From<LoadError> for ExecError {
    /// @brief Wraps an error of the loader.
    ///
    /// @param error The error.
    ///
    /// @return The reason.
    fn from(error: LoadError) -> Self {
        Self::Load(error)
    }
}

impl From<StackError> for ExecError {
    /// @brief Wraps an error about the stack.
    ///
    /// @param error The error.
    ///
    /// @return The reason.
    fn from(error: StackError) -> Self {
        Self::Stack(error)
    }
}

/// @brief Creates the objects of the files that a program can open.
///
/// @param space The memory, which holds the objects.
///
/// @param program The program.
///
/// @param object The object of the program itself.
///
/// @return The files.
///
/// @retval `Err(ExecError)` There is no room for them, or a path is wrong.
fn files(
    space: &mut AddressSpace,
    program: &Program<'_>,
    object: ObjectId,
) -> Result<Files, ExecError> {
    let mut files = Files::new(program.launch.path, object);
    for (index, (path, content)) in program.files.iter().enumerate() {
        let object = space.create_object(content)?;
        files = files
            .with(path, object)
            .map_err(|_| ExecError::Path(index))?;
    }
    Ok(files)
}

/// @brief Starts a program.
///
/// @param program The program.
///
/// @return The registers, the memory and the process, before the first
/// instruction.
///
/// @retval `Err(ExecError)` It does not start.
pub fn exec(program: &Program<'_>) -> Result<Started, ExecError> {
    let layout = &program.layout;
    let bounds = layout.bounds().ok_or(LoadError::NoFreeRange { size: 0 })?;
    let mut space = AddressSpace::new(bounds, program.limits);
    map_stack(&mut space, layout)?;
    let image = load(program.file, program.elf, &mut space, layout)?;
    if let Some(path) = &image.interpreter {
        return Err(ExecError::Interpreter(path.clone()));
    }
    start(program, space, image)
}

/// @brief Makes the rest of a process whose image is in memory.
///
/// @param program The program.
///
/// @param space The memory, with the image and the first part of the stack.
///
/// @param image Where the image is.
///
/// @return The processor, the memory and the process.
///
/// @retval `Err(ExecError)` It cannot start.
pub(crate) fn start(
    program: &Program<'_>,
    mut space: AddressSpace,
    image: Image,
) -> Result<Started, ExecError> {
    let layout = &program.layout;
    // If there is no place for the vDSO, the kernel kills the process.
    if layout.vdso_size > 0 {
        let size = layout.vdso_size;
        let place = layout.find_range(&space, size, false);
        let range = place.and_then(|start| PageRange::new(start, size).ok());
        let range = range.ok_or(LoadError::NoFreeRange { size })?;
        let nothing = (Permissions::NONE, Backing::Anonymous);
        space
            .map(range, nothing.0, nothing.1, Overlap::Refuse)
            .map_err(|error| match error {
                MapError::Limit(limit) => LoadError::Limit(limit),
                _ => LoadError::NoFreeRange { size },
            })?;
    }
    let stack = fill_stack(&mut space, layout, program.elf, &image, &program.launch)?;
    let files = files(&mut space, program, image.file)?;
    let vector = saved_vector(&space, stack, &program.launch);

    let mut cpu = Cpu::new();
    cpu.set_rip(image.entry);
    cpu.set_gpr(Gpr::Rsp, stack);
    cpu.set_time_stamp(START);
    let process = Process::new(program.output_limit)
        .with_addresses(*layout, image.program_break)
        .with_files(files)
        .with_vector(vector)
        .with_start(START);
    Ok(Started {
        cpu,
        space,
        process,
        image,
    })
}

/// @brief Copies the auxiliary vector, which the kernel keeps for
/// `/proc/self/auxv` (`mm->saved_auxv`).
///
/// @param space The memory.
///
/// @param stack Where the number of arguments is.
///
/// @param launch What the program receives.
///
/// @return The bytes, `AT_NULL` included.
fn saved_vector(space: &AddressSpace, stack: u64, launch: &Launch<'_>) -> Vec<u8> {
    let strings = launch.arguments.len();
    let strings = strings.saturating_add(launch.environment.len());
    // The number of arguments, and the two zeros that end the lists.
    let words = u64::try_from(strings).unwrap_or(u64::MAX).saturating_add(3);
    let start = stack.saturating_add(words.saturating_mul(8));
    let mut vector = Vec::new();
    for entry in (start..).step_by(16) {
        let mut bytes = [0; 16];
        if space.peek(entry, &mut bytes).is_err() {
            break;
        }
        vector.extend(bytes);
        if bytes.starts_with(&[0; 8]) {
            break;
        }
    }
    vector
}
