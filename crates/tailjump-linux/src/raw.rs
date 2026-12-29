/*
 * @file raw.rs
 * @brief Starts code that is in no executable file.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief Starts code that is in no executable file.
//!
//! Shellcode is written to run inside a process that somebody else started. It
//! gets here what a program gets from `execve`, except for what comes from an ELF
//! file: the code at an address, in memory that it can read, write and execute,
//! a stack with the arguments and the environment, and the general registers at
//! zero. The auxiliary vector says that the program headers are at address zero.
//!
//! What is particular of the process that the shellcode expects, such as a
//! descriptor that is already open or a register that has its address, is not
//! there.

use alloc::vec;
use alloc::vec::Vec;
use core::error::Error;
use core::fmt;

use tailjump_core::mem::{
    AddressSpace, Backing, Limits, Mapping, Overlap, PAGE_SIZE, PageRange, Permissions,
};
use tailjump_elf::{Header, Segment, parse};

use crate::binfmt::{Extent, Image, Launch, Layout, LoadError, Part, map_stack};
use crate::exec::{ExecError, Program, Started, start};

/// @brief Code to start, and what it receives. The fields that are not explained
/// are those of [`Program`].
#[derive(Debug, Clone, Copy)]
pub struct Raw<'a> {
    /// @brief The code.
    pub code: &'a [u8],
    /// @brief Address of its first byte, which is the start of a page.
    pub base: u64,
    /// @brief Distance from there to the first instruction.
    pub entry: u64,
    /// @brief The path, the arguments and the environment.
    pub launch: Launch<'a>,
    /// @brief The files that it can open.
    pub files: &'a [(Vec<u8>, Vec<u8>)],
    /// @brief The rules for the addresses.
    pub layout: Layout,
    /// @brief The limits of the memory.
    pub limits: Limits,
    /// @brief The most bytes that it can write to its outputs.
    pub output_limit: usize,
}

/// @brief Why code was not started.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RawError {
    /// @brief There is no code.
    Empty,
    /// @brief The address is not the start of a page.
    Unaligned {
        /// @brief The address.
        base: u64,
    },
    /// @brief The first instruction is after the end of the code.
    EntryOutside {
        /// @brief The distance that was given.
        entry: u64,
    },
    /// @brief The code does not fit there: something else is there, or no
    /// program can use those addresses.
    Occupied {
        /// @brief The address.
        base: u64,
    },
    /// @brief It is for the same reason as with a file.
    Exec(ExecError),
}

impl fmt::Display for RawError {
    /// @brief Writes a sentence that explains the error.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("it has no code"),
            Self::Unaligned { base } => {
                write!(f, "the address {base:#x} is not a multiple of {PAGE_SIZE}")
            }
            Self::EntryOutside { entry } => write!(
                f,
                "the first instruction is at {entry:#x}, after the end of the code"
            ),
            Self::Occupied { base } => write!(f, "the code does not fit at {base:#x}"),
            Self::Exec(error) => error.fmt(f),
        }
    }
}

impl Error for RawError {}

impl<T: Into<ExecError>> From<T> for RawError {
    /// @brief Wraps an error that a file can have too.
    ///
    /// @param error The error.
    ///
    /// @return The reason.
    fn from(error: T) -> Self {
        Self::Exec(error.into())
    }
}

/// @brief Puts code in memory, ready to run.
///
/// @param raw The code.
///
/// @return The processor, the memory and the process.
///
/// @retval `Err(RawError)` It cannot start.
///
/// ```
/// use tailjump_core::mem::Limits;
/// use tailjump_linux::binfmt::{Launch, Layout};
/// use tailjump_linux::raw::{Raw, exec_raw};
///
/// let started = exec_raw(&Raw {
///     code: b"\x90\xc3",
///     base: 0x40_0000,
///     entry: 1,
///     launch: Launch {
///         path: b"/home/user/program",
///         arguments: &[b"program".to_vec()],
///         environment: &[],
///         random: [0; 16],
///     },
///     files: &[],
///     layout: Layout::default(),
///     limits: Limits {
///         pages: 100,
///         mapping_size: u64::MAX,
///         mappings: 100,
///         object_size: u64::MAX,
///         objects: 10,
///     },
///     output_limit: 1024,
/// })?;
/// assert_eq!(started.cpu.rip(), 0x40_0001);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn exec_raw(raw: &Raw<'_>) -> Result<Started, RawError> {
    let layout = raw.layout;
    let bounds = layout.bounds().ok_or(LoadError::NoFreeRange { size: 0 })?;
    let mut space = AddressSpace::new(bounds, raw.limits);
    map_stack(&mut space, &layout)?;
    let image = map_code(&mut space, raw.code, raw.base, raw.entry)?;
    let headers = no_headers(image.entry);
    let elf = parse(&headers).map_err(|_| LoadError::NoFreeRange { size: 0 })?;
    Ok(start(
        &Program {
            file: raw.code,
            elf: &elf,
            launch: raw.launch,
            files: raw.files,
            layout,
            limits: raw.limits,
            output_limit: raw.output_limit,
        },
        space,
        image,
    )?)
}

/// @brief Makes the headers of a program that has none. Only the auxiliary
/// vector looks at them.
///
/// @param entry The entry point.
///
/// @return A file header, and an empty program header.
pub(crate) fn no_headers(entry: u64) -> Vec<u8> {
    let header = Header {
        e_entry: entry,
        e_phnum: 1,
        ..Header::default()
    };
    [&header.to_bytes()[..], &Segment::default().to_bytes()].concat()
}

/// @brief Maps code that can be read, written and executed.
///
/// @param\[in,out\] space The memory.
///
/// @param code The code.
///
/// @param base Address of its first byte.
///
/// @param entry Distance from there to the first instruction.
///
/// @return Where it is. The segment and the program headers do not exist, and
/// are zero.
///
/// @retval `Err(RawError)` It cannot be there.
pub fn map_code(
    space: &mut AddressSpace,
    code: &[u8],
    base: u64,
    entry: u64,
) -> Result<Image, RawError> {
    let size = u64::try_from(code.len()).unwrap_or(u64::MAX);
    if size == 0 {
        return Err(RawError::Empty);
    }
    if !base.is_multiple_of(PAGE_SIZE) {
        return Err(RawError::Unaligned { base });
    }
    if entry >= size {
        return Err(RawError::EntryOutside { entry });
    }
    let occupied = RawError::Occupied { base };
    let range = PageRange::covering(base, size).map_err(|_| occupied.clone())?;
    let file = space.create_object(code).map_err(ExecError::from)?;
    let permissions = Permissions::READ | Permissions::WRITE | Permissions::EXECUTE;
    let backing = Backing::Private {
        object: file,
        offset: 0,
    };
    space
        .map(range, permissions, backing, Overlap::Refuse)
        .map_err(|_| occupied)?;
    let extent = Extent {
        start: base,
        end: base.saturating_add(size),
    };
    let mapping = Mapping {
        range,
        permissions,
        backing,
    };
    Ok(Image {
        file,
        load_bias: 0,
        entry: base.saturating_add(entry),
        program_headers: 0,
        code: extent,
        data: extent,
        program_break: range.end(),
        executable_stack: true,
        interpreter: None,
        parts: vec![Part {
            segment: 0,
            mapping,
        }],
    })
}
