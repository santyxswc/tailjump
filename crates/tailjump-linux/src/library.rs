/*
 * @file library.rs
 * @brief Starts the initialization of a shared library.
 * @author Santiago Caicedo
 * @date 2026-12-29
 * @since 1.1.0
 * @copyright Apache-2.0
 */

//! @brief Starts the initialization of a shared library.
//!
//! The kernel does not start a library. A dynamic linker maps it into a process
//! that already runs, and calls the function that `DT_INIT` names. This is the
//! smallest part of that which such a function can notice:
//!
//! * The segments are where the kernel would map them, and the pages between
//!   them are taken and have no access. A linker keeps the whole range of a
//!   library, so that nothing else is put in the middle.
//! * The first three arguments are those that glibc gives: the number of
//!   arguments of the program, the arguments and the environment. musl gives
//!   none.
//! * The return address is in a page without access that stands for the dynamic
//!   linker. Going there is how the initialization ends.
//!
//! The rest of the linker is not here. The other libraries are not loaded, the
//! relocations are not applied, and the pages of `PT_GNU_RELRO` can still be
//! written. The program that wanted the library is not there either: the
//! auxiliary vector says that its headers and its entry point are at address
//! zero, and there is no `/proc/self/exe`.

use alloc::vec::Vec;
use core::ops::Range;

use tailjump_core::inst::Gpr;
use tailjump_core::mem::{
    AddressSpace, Backing, MapError, Overlap, PAGE_SIZE, PageRange, Permissions,
};
use tailjump_elf::{Dynamic, parse};

use crate::binfmt::{Image, LoadError, StackError, load, map_stack};
use crate::exec::{ExecError, Program, Started, start};
use crate::raw::no_headers;

/// @brief A library whose initialization has not executed its first instruction.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct StartedLibrary {
    /// @brief The registers, the memory and the process. The entry point of the
    /// image is the address of the initialization.
    pub started: Started,
    /// @brief The address where the initialization returns. Nothing can be read
    /// or executed there.
    pub linker: u64,
}

/// @brief Maps a library and prepares the call to its initialization.
///
/// @param program The library. The path is where it is, and the arguments and the
/// environment are those of the program that loads it.
///
/// @return The registers, the memory and the process, before the first
/// instruction, and where the function returns.
///
/// @retval `Err(ExecError::NoInitialization)` It has no `DT_INIT`.
///
/// @retval `Err(ExecError)` It cannot be loaded.
///
/// ```
/// use tailjump_core::inst::Gpr;
/// use tailjump_core::mem::Limits;
/// use tailjump_elf::{Header, Segment, parse};
/// use tailjump_linux::binfmt::{Launch, Layout};
/// use tailjump_linux::exec::Program;
/// use tailjump_linux::library::exec_library;
///
/// // A library of one segment, with DT_INIT and `ret`.
/// let header = Header { e_type: Header::ET_DYN, e_phnum: 2, ..Header::default() };
/// let all = Segment { p_type: 1, p_flags: 5, p_filesz: 209, p_memsz: 209, ..Segment::default() };
/// let table = Segment { p_type: 2, p_vaddr: 176, p_filesz: 32, ..all };
/// let words: [u64; 4] = [12, 208, 0, 0];
/// let mut file = [&header.to_bytes()[..], &all.to_bytes(), &table.to_bytes()].concat();
/// file.extend(words.iter().flat_map(|word| word.to_le_bytes()));
/// file.push(0xc3);
///
/// let library = exec_library(&Program {
///     file: &file,
///     elf: &parse(&file)?,
///     launch: Launch {
///         path: b"/usr/lib/library.so",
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
/// let started = &library.started;
/// assert_eq!(started.cpu.rip(), started.image.load_bias + 208);
/// assert_eq!(started.cpu.gpr(Gpr::Rdi), 1);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn exec_library(program: &Program<'_>) -> Result<StartedLibrary, ExecError> {
    let layout = &program.layout;
    let dynamic = Dynamic::read(program.file, program.elf);
    let init = dynamic.and_then(|dynamic| dynamic.value(Dynamic::INIT));
    let init = init.ok_or(ExecError::NoInitialization)?;
    let bounds = layout.bounds().ok_or(LoadError::NoFreeRange { size: 0 })?;
    let mut space = AddressSpace::new(bounds, program.limits);
    map_stack(&mut space, layout)?;
    let mut image = load(program.file, program.elf, &mut space, layout)?;
    let entry = init.wrapping_add(image.load_bias);
    if entry >= layout.task_size() {
        return Err(LoadError::EntryOutside { entry }.into());
    }
    keep_holes(&mut space, &image)?;
    let no_room = LoadError::NoFreeRange { size: PAGE_SIZE };
    let linker = layout.find_range(&space, PAGE_SIZE, false).ok_or(no_room)?;
    reserve(&mut space, linker..linker.saturating_add(PAGE_SIZE))?;

    // What the auxiliary vector describes is the program, which is not here.
    let program_headers = image.program_headers;
    (image.entry, image.program_headers) = (0, 0);
    let headers = no_headers(0);
    let elf = parse(&headers).map_err(|_| LoadError::NoFreeRange { size: 0 })?;
    let nobody = Program {
        elf: &elf,
        ..*program
    };
    let mut started = start(&nobody, space, image)?;
    (started.image.entry, started.image.program_headers) = (entry, program_headers);
    started.process.files = started.process.files.for_library();

    let count = started.cpu.gpr(Gpr::Rsp);
    let arguments = count.wrapping_add(8);
    let number = u64::try_from(program.launch.arguments.len()).unwrap_or(u64::MAX);
    let environment = number.wrapping_add(1).wrapping_mul(8);
    let stack = count.wrapping_sub(8);
    let written = started.space.write(stack, &linker.to_le_bytes());
    written.map_err(StackError::from)?;
    started.cpu.set_rip(entry);
    started.cpu.set_gpr(Gpr::Rsp, stack);
    started.cpu.set_gpr(Gpr::Rdi, number);
    started.cpu.set_gpr(Gpr::Rsi, arguments);
    let environment = arguments.wrapping_add(environment);
    started.cpu.set_gpr(Gpr::Rdx, environment);
    Ok(StartedLibrary { started, linker })
}

/// @brief Takes the pages between the segments of a library.
///
/// @param\[in,out\] space The memory, with the library.
///
/// @param image Where the library is.
///
/// @return Nothing.
///
/// @retval `Err(LoadError)` The memory does not admit more mappings.
fn keep_holes(space: &mut AddressSpace, image: &Image) -> Result<(), LoadError> {
    let ranges = || image.parts.iter().map(|part| part.mapping.range);
    let Some(mut free) = ranges().map(|range| range.start()).min() else {
        return Ok(());
    };
    let end = ranges().map(|range| range.end()).max().unwrap_or(free);
    let taken = space.mappings().map(|mapping| mapping.range);
    let taken = taken.filter(|range| range.start() >= free && range.end() <= end);
    let taken: Vec<_> = taken.collect();
    for range in taken {
        if range.start() > free {
            reserve(space, free..range.start())?;
        }
        free = range.end();
    }
    Ok(())
}

/// @brief Takes pages, without access to them.
///
/// @param\[in,out\] space The memory.
///
/// @param pages The first address, and the one after the last.
///
/// @return Nothing.
///
/// @retval `Err(LoadError)` They are not free, or the memory does not admit more
/// mappings.
fn reserve(space: &mut AddressSpace, pages: Range<u64>) -> Result<(), LoadError> {
    let size = pages.end.saturating_sub(pages.start);
    let no_room = LoadError::NoFreeRange { size };
    let range = PageRange::new(pages.start, size).map_err(|_| no_room.clone())?;
    let nothing = (Permissions::NONE, Backing::Anonymous);
    space
        .map(range, nothing.0, nothing.1, Overlap::Refuse)
        .map_err(|error| match error {
            MapError::Limit(limit) => LoadError::Limit(limit),
            _ => no_room,
        })?;
    Ok(())
}
