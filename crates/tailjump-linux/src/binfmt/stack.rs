/*
 * @file stack.rs
 * @brief Makes the stack that a program starts with.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Makes the stack that a program starts with.
//!
//! The order of what is in it is that of `create_elf_tables`
//! (`fs/binfmt_elf.c`, v6.18). `cargo xtask syscall-diff` compares it with the
//! one of a real process.

use alloc::vec::Vec;
use core::error::Error;
use core::fmt;

use tailjump_core::cpu::cpuid::FEATURES;
use tailjump_core::mem::{
    AddressSpace, Backing, Limit, MapError, Overlap, PAGE_SIZE, PageRange, Permissions, WriteError,
};
use tailjump_elf::Elf;

use super::image::Image;
use super::layout::Layout;

/// @brief What the kernel maps before the program runs: a page, and the
/// `stack_expand` of `setup_arg_pages`.
const INITIAL_SIZE: u64 = 0x2_1000;

/// @brief The usual limit of the size of a stack (`RLIMIT_STACK`), 8 MiB.
const SIZE_LIMIT: u64 = 8 << 20;

/// @brief `stack_guard_gap`: how far the stack stays from what is below it.
const GUARD: u64 = 256 * PAGE_SIZE;

/// @brief `MAX_ARG_STRLEN`: largest size of an argument, with its NUL.
const LONGEST_ARGUMENT: usize = 32 * 4096;

/// @brief Largest size of all the arguments and their pointers: a quarter of
/// the limit of the stack.
const ARGUMENTS_LIMIT: u64 = SIZE_LIMIT / 4;

/// @brief `AT_PLATFORM`, with its NUL.
const PLATFORM: &[u8] = b"x86_64\0";

/// @brief The user and the group of the process: the first ones that a system
/// gives to a person.
pub(crate) const USER: u32 = 1000;

/// @brief `AT_MINSIGSTKSZ`: the largest frame of a signal. This is the constant
/// `MINSIGSTKSZ`; the kernel adds what the registers of the processor need.
const SIGNAL_STACK: u64 = 2048;

/// @brief `AT_RSEQ_FEATURE_SIZE` and `AT_RSEQ_ALIGN`: the size of the used part
/// of `struct rseq`, and its alignment.
const RSEQ: [u64; 2] = [28, 32];

/// @brief What `execve` receives about a program, and the kernel adds.
#[derive(Debug, Clone, Copy)]
pub struct Launch<'a> {
    /// @brief Path of the program, for `AT_EXECFN`.
    pub path: &'a [u8],
    /// @brief The arguments. The first one is the name of the program.
    pub arguments: &'a [Vec<u8>],
    /// @brief The environment, `NAME=VALUE` in each string. Linux does not look
    /// at what they say.
    pub environment: &'a [Vec<u8>],
    /// @brief The bytes at `AT_RANDOM`. The kernel takes them at random, and a
    /// reproducible run needs them to be always the same.
    pub random: [u8; 16],
}

/// @brief Why the stack was not made.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum StackError {
    /// @brief The arguments are too long (`E2BIG`).
    TooLong,
    /// @brief An argument or a variable has a NUL inside, so it cannot be passed.
    Nul,
    /// @brief A segment of the file took the place of the stack. Linux kills the
    /// process.
    Replaced,
    /// @brief The emulator does not grant the memory.
    Limit(Limit),
}

impl fmt::Display for StackError {
    /// @brief Writes a sentence that explains the error.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => f.write_str("the arguments and the environment are too long (E2BIG)"),
            Self::Nul => {
                f.write_str("an argument or a variable of the environment has a NUL byte inside")
            }
            Self::Replaced => f.write_str("a segment of the file is where the stack goes"),
            Self::Limit(limit) => limit.fmt(f),
        }
    }
}

impl Error for StackError {}

impl From<MapError> for StackError {
    /// @brief Turns what the memory answers to a mapping into the reason.
    ///
    /// @param error The answer.
    ///
    /// @return The reason.
    fn from(error: MapError) -> Self {
        match error {
            MapError::Limit(limit) => Self::Limit(limit),
            _ => Self::Replaced,
        }
    }
}

impl From<WriteError> for StackError {
    /// @brief Turns what the memory answers to a write into the reason.
    ///
    /// @param error The answer.
    ///
    /// @return The reason.
    fn from(error: WriteError) -> Self {
        match error {
            WriteError::Limit(limit) => Self::Limit(limit),
            WriteError::Fault(_) => Self::Replaced,
        }
    }
}

/// @brief The permissions of a stack.
///
/// @param executable Whether the file asks for an executable one.
///
/// @return The permissions.
const fn permissions(executable: bool) -> Permissions {
    let data = Permissions::READ.union(Permissions::WRITE);
    if executable {
        data.union(Permissions::EXECUTE)
    } else {
        data
    }
}

/// @brief A range of whole pages between two addresses.
///
/// @param start The first address.
///
/// @param end The first address after the range.
///
/// @return The range, or `None` if there is nothing between them.
fn between(start: u64, end: u64) -> Option<PageRange> {
    PageRange::new(start, end.checked_sub(start)?).ok()
}

/// @brief Maps the first part of the stack, below the end of the addresses.
///
/// It goes before [`super::load`], as in the kernel, so that a file that needs
/// the same place fails.
///
/// @param space The memory.
///
/// @param layout Where the kernel puts things.
///
/// @return Nothing.
///
/// @retval `Err(StackError)` It was not mapped.
pub fn map_stack(space: &mut AddressSpace, layout: &Layout) -> Result<(), StackError> {
    let start = layout.map_window.saturating_sub(INITIAL_SIZE);
    let range = between(start, layout.map_window).ok_or(StackError::Replaced)?;
    let access = permissions(false);
    space.map(range, access, Backing::Anonymous, Overlap::Refuse)?;
    Ok(())
}

/// @brief Extends the stack to the size that it can have, and writes what a
/// program finds in it.
///
/// Linux extends a stack when the program reaches it. Here it has its largest
/// size from the start, and a program cannot tell: pages that are not touched
/// take no memory. It ends before that if something is in the way. Nothing is
/// mapped in the 1 MiB below it.
///
/// @param space The memory, after [`map_stack`] and [`super::load`].
///
/// @param layout The layout that both received.
///
/// @param elf The headers of the file.
///
/// @param image What [`super::load`] returned.
///
/// @param launch What the program receives.
///
/// @return The value for RSP. The number of arguments is there.
///
/// @retval `Err(StackError)` The program cannot start. The memory can have
/// changed.
pub fn fill_stack(
    space: &mut AddressSpace,
    layout: &Layout,
    elf: &Elf<'_>,
    image: &Image,
    launch: &Launch<'_>,
) -> Result<u64, StackError> {
    check_arguments(launch)?;
    let top = layout.map_window;
    let mapped = top.saturating_sub(INITIAL_SIZE);
    let below = space
        .mappings()
        .map(|mapping| mapping.range.end())
        .take_while(|end| *end <= mapped)
        .last()
        .map_or(0, |end| end.saturating_add(GUARD));
    let start = top.saturating_sub(SIZE_LIMIT).max(below);
    let access = permissions(image.executable_stack);
    if let Some(rest) = between(start, mapped) {
        space.map(rest, access, Backing::Anonymous, Overlap::Refuse)?;
    }
    if image.executable_stack
        && let Some(first) = between(mapped, top)
    {
        space
            .protect(first, access)
            .map_err(|_| StackError::Replaced)?;
    }

    // From the end down: eight zeros, the strings, the name of the platform and
    // the random bytes.
    let mut pointer = top.saturating_sub(8);
    let path = push_string(space, &mut pointer, launch.path)?;
    let environment = push_strings(space, &mut pointer, launch.environment)?;
    let arguments = push_strings(space, &mut pointer, launch.arguments)?;
    let platform = (pointer & !0xf).saturating_sub(7);
    space.write(platform, PLATFORM)?;
    let random = platform.saturating_sub(16);
    space.write(random, &launch.random)?;

    let count = u64::try_from(arguments.len()).unwrap_or(u64::MAX);
    let mut words = Vec::from([count]);
    words.extend(arguments);
    words.push(0);
    words.extend(environment);
    words.push(0);
    let strings = Strings {
        platform,
        random,
        path,
    };
    words.extend(auxiliary_vector(elf, image, &strings));
    let bytes: Vec<u8> = words.into_iter().flat_map(u64::to_le_bytes).collect();
    let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    let start = random.saturating_sub(size) & !0xf;
    space.write(start, &bytes)?;
    Ok(start)
}

/// @brief Checks that the arguments and the environment can be passed.
///
/// @param launch What the program receives.
///
/// @return Nothing.
///
/// @retval `Err(StackError)` They are too long, or have a NUL.
fn check_arguments(launch: &Launch<'_>) -> Result<(), StackError> {
    let strings = launch.arguments.iter().chain(launch.environment);
    let strings = strings.map(Vec::as_slice);
    let mut total: u64 = 0;
    for string in strings.chain([launch.path]) {
        if string.contains(&0) {
            return Err(StackError::Nul);
        }
        if string.len() >= LONGEST_ARGUMENT {
            return Err(StackError::TooLong);
        }
        // The NUL and the pointer.
        let size = u64::try_from(string.len()).unwrap_or(u64::MAX);
        total = total.saturating_add(size).saturating_add(9);
    }
    if total > ARGUMENTS_LIMIT {
        return Err(StackError::TooLong);
    }
    Ok(())
}

/// @brief Writes a string and its NUL below an address.
///
/// @param space The memory.
///
/// @param\[in,out\] pointer The address. It becomes that of the string.
///
/// @param string The string.
///
/// @return The address of the string.
///
/// @retval `Err(StackError)` It cannot be written.
fn push_string(
    space: &mut AddressSpace,
    pointer: &mut u64,
    string: &[u8],
) -> Result<u64, StackError> {
    let size = u64::try_from(string.len()).unwrap_or(u64::MAX);
    *pointer = pointer.saturating_sub(size.saturating_add(1));
    space.write(*pointer, string)?;
    // The memory after it is not always zero: it can be that of a segment.
    space.write(pointer.saturating_add(size), &[0])?;
    Ok(*pointer)
}

/// @brief Writes strings below an address, so that the first one is the lowest.
///
/// @param space The memory.
///
/// @param\[in,out\] pointer The address. It becomes that of the first string.
///
/// @param strings The strings.
///
/// @return The address of each one.
///
/// @retval `Err(StackError)` They cannot be written.
fn push_strings(
    space: &mut AddressSpace,
    pointer: &mut u64,
    strings: &[Vec<u8>],
) -> Result<Vec<u64>, StackError> {
    let mut addresses = Vec::new();
    for string in strings.iter().rev() {
        addresses.push(push_string(space, pointer, string)?);
    }
    addresses.reverse();
    Ok(addresses)
}

/// @brief The addresses of what the auxiliary vector points at.
struct Strings {
    /// @brief The name of the platform.
    platform: u64,
    /// @brief The random bytes.
    random: u64,
    /// @brief The path of the program.
    path: u64,
}

/// @brief The auxiliary vector: pairs of a type and a value, in the order of
/// `create_elf_tables` (`fs/binfmt_elf.c`, v6.18).
///
/// @param elf The headers of the file.
///
/// @param image Where the file is.
///
/// @param strings What is next to it in the stack.
///
/// @return The words, `AT_NULL` included.
fn auxiliary_vector(elf: &Elf<'_>, image: &Image, strings: &Strings) -> Vec<u64> {
    let header = elf.header();
    let [feature_size, alignment] = RSEQ;
    let entries = [
        // AT_SYSINFO_EHDR. There is no vDSO, and the C libraries take a zero
        // for that. The entry is here so that the stack has the same size.
        [33, 0],
        // AT_MINSIGSTKSZ
        [51, SIGNAL_STACK],
        // AT_HWCAP, the register EDX of the leaf 1 of `cpuid`
        [16, FEATURES.into()],
        // AT_PAGESZ
        [6, PAGE_SIZE],
        // AT_CLKTCK
        [17, 100],
        // AT_PHDR, AT_PHENT and AT_PHNUM
        [3, image.program_headers],
        [4, header.e_phentsize.into()],
        [5, header.e_phnum.into()],
        // AT_BASE, the address of the interpreter
        [7, 0],
        // AT_FLAGS
        [8, 0],
        // AT_ENTRY
        [9, image.entry],
        // AT_UID, AT_EUID, AT_GID and AT_EGID
        [11, USER.into()],
        [12, USER.into()],
        [13, USER.into()],
        [14, USER.into()],
        // AT_SECURE
        [23, 0],
        // AT_RANDOM
        [25, strings.random],
        // AT_HWCAP2. Its bits are of processors later than the announced one
        [26, 0],
        // AT_EXECFN
        [31, strings.path],
        // AT_PLATFORM
        [15, strings.platform],
        // AT_RSEQ_FEATURE_SIZE and AT_RSEQ_ALIGN
        [27, feature_size],
        [28, alignment],
        // AT_NULL
        [0, 0],
    ];
    entries.concat()
}
