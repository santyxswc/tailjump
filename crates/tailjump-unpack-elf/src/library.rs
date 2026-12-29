/*
 * @file library.rs
 * @brief Evidence that a shared library is initialized, and its file.
 * @author Santiago Caicedo
 * @date 2026-12-29
 * @since 1.1.0
 * @copyright Apache-2.0
 */

//! @brief Evidence that a shared library is initialized, and its file.
//!
//! A packed library starts in the function that its `DT_INIT` names, which a
//! dynamic linker calls. Its original start is another function that the packer
//! calls in the same way when the library is complete in memory.

use alloc::boxed::Box;
use alloc::vec::Vec;

use tailjump_core::cpu::Cpu;
use tailjump_core::inst::Gpr;
use tailjump_elf::{Dynamic, FileType, Header, SegmentFlags, SegmentKind};
use tailjump_unpack::evidence::{
    Group, OVERTAKEN, OepStrategy, Scene, Sealed, Signal, Trace, WriterGone,
};
use tailjump_unpack::{Candidate, Dump, Rebuilder};

use crate::image::Image;
use crate::memory::Memory;
use crate::rebuild::{RebuildError, segments, write_image};
use crate::stack::StartStack;

/// @brief The registers have the arguments of an initialization.
pub const LIBRARY_CALL: Signal = Signal {
    name: "library_call",
    group: Group::Start,
    weight: 2,
    meaning: "the registers have the arguments, the environment and their number, as a dynamic linker gives them to a library",
};

/// @brief The packer has the original headers, and they have the address.
///
/// They do not say that the library starts there, only that the address is of
/// it. So it is about the memory, and confirms nothing without
/// [`LIBRARY_CALL`].
pub const LIBRARY_HEADER: Signal = Signal {
    name: "library_header",
    group: Group::Memory,
    weight: 3,
    meaning: "the packer has in its stack other headers of this library, and they say that this is code of it",
};

/// @brief Most bytes of the stack where the headers are looked for, from the
/// call up. In the files of UPX they are at less than 256.
const MOST_STACK: u64 = 1 << 16;

/// @brief Most places that are read as headers. The sample decides how many
/// look like that, and each one costs time.
const MOST_HEADERS: usize = 16;

/// @brief A library that was loaded, before its first instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct LoadedLibrary {
    /// @brief What was added to every address of the file.
    pub bias: u64,
    /// @brief The address of the function that `DT_INIT` of the file names.
    pub init: u64,
    /// @brief The value of RSP when that function is called. The packer uses the
    /// stack below it.
    pub stack: u64,
}

/// @brief What was found in the stack of the packer.
enum Found {
    /// @brief No headers of the library.
    Nothing,
    /// @brief The headers.
    One(Image),
    /// @brief Several, and they are different, or too many to look at.
    Several,
}

impl LoadedLibrary {
    /// @brief Describes a library that was loaded.
    ///
    /// @param bias What was added to every address of the file.
    ///
    /// @param init The address of the function that `DT_INIT` of the file names.
    ///
    /// @param stack The value of RSP when that function is called.
    ///
    /// @return The library.
    #[must_use]
    pub const fn new(bias: u64, init: u64, stack: u64) -> Self {
        Self { bias, init, stack }
    }

    /// @brief Looks for the original headers of the library.
    ///
    /// The ones at the start of the library are those of the packed file, and
    /// whoever unpacks it does not need to correct them: nobody reads them
    /// again. It needs the original ones to know where each part goes.
    ///
    /// @param memory The memory.
    ///
    /// @param cpu The registers when the original initialization is called.
    ///
    /// @return The headers in the stack that are of a library with its dynamic
    /// section in the same place, with executable code where RIP is, and that
    /// are not those of the packed file.
    fn headers(&self, memory: &impl Memory, cpu: &Cpu) -> Found {
        let magic = u32::from_le_bytes(Header::MAGIC);
        let packed = Image::read(memory, self.bias);
        // The call left RSP at a multiple of 8, or the ABI was not followed.
        let bottom = cpu.gpr(Gpr::Rsp);
        let top = self.stack.min(bottom.saturating_add(MOST_STACK));
        let places = (bottom..top).step_by(8).filter(|address| {
            let word = memory.word(*address).unwrap_or_default();
            word & u64::from(u32::MAX) == u64::from(magic)
        });
        let mut found = Found::Nothing;
        for (index, address) in places.enumerate() {
            if index == MOST_HEADERS {
                return Found::Several;
            }
            let Some(mut image) = Image::read(memory, address) else {
                continue;
            };
            image.bias = self.bias;
            let same = packed.as_ref().is_some_and(|packed| {
                packed.header == image.header && packed.segments == image.segments
            });
            let dynamic = packed.as_ref().and_then(dynamic_address);
            if same
                || image.header.file_type() != FileType::Dynamic
                || dynamic_address(&image) != dynamic
                || !has_code(&image, cpu.rip())
            {
                continue;
            }
            match &found {
                Found::Nothing => found = Found::One(image),
                Found::One(other) if *other == image => {}
                _ => return Found::Several,
            }
        }
        found
    }

    /// @brief Tells whether the registers are those of a call to an
    /// initialization.
    ///
    /// @param memory The memory.
    ///
    /// @param cpu The registers.
    ///
    /// @return Whether RDI, RSI and RDX have the number of arguments, their
    /// addresses and those of the environment, in the stack of a program that
    /// started.
    fn is_called(memory: &impl Memory, cpu: &Cpu) -> bool {
        let (count, arguments) = (cpu.gpr(Gpr::Rdi), cpu.gpr(Gpr::Rsi));
        let start = arguments.wrapping_sub(8);
        let environment = count.checked_add(1).and_then(|count| count.checked_mul(8));
        let environment = environment.and_then(|size| arguments.checked_add(size));
        environment == Some(cpu.gpr(Gpr::Rdx))
            && StartStack::read(memory, start).is_some_and(|stack| stack.arguments == count)
    }
}

/// @brief Gives the address of the dynamic section in the file.
///
/// @param image The headers.
///
/// @return The address, or `None` if there is none.
fn dynamic_address(image: &Image) -> Option<u64> {
    let mut segments = image.segments.iter();
    let segment = segments.rfind(|segment| segment.kind() == SegmentKind::Dynamic)?;
    Some(segment.p_vaddr)
}

/// @brief Tells whether an address is in executable code of a library.
///
/// @param image The headers.
///
/// @param address The address in memory.
///
/// @return `true` if it is in the contents of a loaded segment that is
/// executable.
fn has_code(image: &Image, address: u64) -> bool {
    let address = address.wrapping_sub(image.bias);
    image.segments.iter().any(|segment| {
        segment.kind() == SegmentKind::Load
            && segment.flags().contains(SegmentFlags::EXECUTE)
            && address
                .checked_sub(segment.p_vaddr)
                .is_some_and(|distance| distance < segment.p_filesz)
    })
}

/// @brief Finds [`LIBRARY_CALL`], [`LIBRARY_HEADER`] and [`OVERTAKEN`].
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct Initialization {
    /// @brief The library.
    pub library: LoadedLibrary,
}

impl Initialization {
    /// @brief Most instructions between the last candidate and the end of the
    /// run for it to be only the way out. UPX uses four.
    const WAY_OUT: u64 = 16;

    /// @brief Looks for the initialization of a library.
    ///
    /// @param library The library.
    ///
    /// @return The strategy.
    #[must_use]
    pub const fn new(library: LoadedLibrary) -> Self {
        Self { library }
    }

    /// @brief Tells whether a later candidate is only how the packer leaves.
    ///
    /// The code that unmaps the packer cannot be in the packer. UPX puts it in
    /// memory before it calls the initialization, after the end of the code of
    /// the library, and goes there when the initialization returned.
    ///
    /// @param candidate The candidate that could be the start.
    ///
    /// @param later The later one.
    ///
    /// @param trace The run.
    ///
    /// @return `true` if execution was back in older code before, the code of
    /// the later one was there when execution arrived at the first one, it does
    /// not have the arguments of an initialization, and the run ended by itself a
    /// few instructions after it.
    fn is_way_out(candidate: &Candidate, later: &Candidate, trace: &Trace<'_>) -> bool {
        candidate.returned
            && later.written.is_some_and(|written| written < candidate.id)
            && !later.has(Group::Start)
            && trace.complete
            && trace.executed.saturating_sub(later.executed) <= Self::WAY_OUT
    }
}

impl OepStrategy for Initialization {
    /// @brief Looks at the registers and at the stack of the packer.
    ///
    /// @param scene The library.
    ///
    /// @param\[out\] found Receives the signals.
    fn on_arrival(&self, scene: &Scene<'_>, found: &mut Vec<Signal>) {
        if scene.candidate.address == scene.start
            || !LoadedLibrary::is_called(scene.space, scene.cpu)
        {
            return;
        }
        found.push(LIBRARY_CALL);
        if matches!(self.library.headers(scene.space, scene.cpu), Found::One(_)) {
            found.push(LIBRARY_HEADER);
        }
    }

    /// @brief Looks for a later place that could be the start.
    ///
    /// The original initialization returns to the packer, and the packer to the
    /// linker, so the rules for a program do not see where the last stage is.
    /// These are stricter. After the start of the library nothing new can
    /// appear: no other layer is entered, no code written later is executed, and
    /// nobody else receives the arguments. The only exception is the way out of
    /// the packer (`is_way_out`).
    ///
    /// @param candidate The candidate.
    ///
    /// @param trace The rest of the run.
    ///
    /// @param\[out\] found Receives the signal.
    fn in_hindsight(&self, candidate: &Candidate, trace: &Trace<'_>, found: &mut Vec<Signal>) {
        let overtaken = trace.candidates.iter().any(|later| {
            later.id > candidate.id
                && !Self::is_way_out(candidate, later, trace)
                && (later.enters
                    || later.has(Group::Start)
                    || later.written.is_none_or(|written| written >= candidate.id))
        });
        if overtaken {
            found.push(OVERTAKEN);
        }
    }
}

/// @brief The strategies for a shared library: what happened to the memory, and
/// [`Initialization`].
///
/// Those for a program are not among them, because a library has neither its
/// stack nor its entry point. And
/// [`Transitions`](tailjump_unpack::evidence::Transitions) is not, because it
/// looks for the last place that execution enters for good, and the last one of a
/// library is the way out of the packer. It also has
/// [`PASSED_ON`](tailjump_unpack::evidence::PASSED_ON), which is about a program
/// that never returns. An initialization does, and what is left in the stack
/// after it is what there was before the call.
///
/// @param library The library.
///
/// @return Them.
#[must_use]
pub fn library_strategies(library: LoadedLibrary) -> Vec<Box<dyn OepStrategy>> {
    let strategies: [Box<dyn OepStrategy>; 3] = [
        Box::new(Sealed),
        Box::new(WriterGone),
        Box::new(Initialization::new(library)),
    ];
    Vec::from(strategies)
}

/// @brief Rebuilds a library with the headers that the packer has in its stack.
///
/// Each loaded segment of the file is what was in memory, byte by byte, with two
/// exceptions: the headers at the start are the original ones, and `DT_INIT` is
/// the address where the original initialization was called. The linker reads
/// both before any code of the library runs, so the packer has no reason to
/// correct them in memory.
///
/// There is no file with headers made for it. Whoever loads a library looks for
/// what it needs through them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct RebuildLibrary {
    /// @brief The library.
    pub library: LoadedLibrary,
    /// @brief Largest size of the file.
    pub limit: u64,
}

impl RebuildLibrary {
    /// @brief Rebuilds a library.
    ///
    /// @param library The library.
    ///
    /// @param limit Largest size of the file.
    ///
    /// @return The rebuilder.
    #[must_use]
    pub const fn new(library: LoadedLibrary, limit: u64) -> Self {
        Self { library, limit }
    }

    /// @brief Finds the bytes of the value of `DT_INIT` if they have to change.
    ///
    /// @param dump The dump.
    ///
    /// @param image The original headers.
    ///
    /// @return The address in memory of the value and what it has to be.
    ///
    /// @retval `Err(RebuildError::Initialization)` There is none, or it leads
    /// neither to the packer nor to where the initialization was called.
    fn init(&self, dump: &Dump, image: &Image) -> Result<(u64, u64), RebuildError> {
        let missing = RebuildError::Initialization;
        let mut segments = image.segments.iter();
        let segment = segments
            .rfind(|segment| segment.kind() == SegmentKind::Dynamic)
            .ok_or(missing)?;
        let start = segment.p_vaddr.wrapping_add(image.bias);
        let size = usize::try_from(segment.p_filesz).map_err(|_| missing)?;
        let bytes = Dump::read(dump, start, size).ok_or(missing)?;
        let dynamic = Dynamic::from_bytes(&bytes);
        let position = dynamic.position(Dynamic::INIT).ok_or(missing)?;
        let value = dynamic.value(Dynamic::INIT);
        let seen = dump.cpu.rip().wrapping_sub(image.bias);
        let packed = self.library.init.wrapping_sub(image.bias);
        if value != Some(packed) && value != Some(seen) {
            return Err(missing);
        }
        // The value is after the tag.
        let distance = position
            .checked_mul(Dynamic::ENTRY_SIZE)
            .and_then(|distance| distance.checked_add(8))
            .and_then(|distance| u64::try_from(distance).ok())
            .ok_or(missing)?;
        Ok((start.wrapping_add(distance), seen))
    }
}

/// @brief Writes bytes over others.
///
/// @param\[in,out\] target The bytes that change.
///
/// @param start Position of the first one, in the numbers of `at`.
///
/// @param at Where the new ones go. What is outside of the target is left out.
///
/// @param bytes The new bytes.
fn overlay(target: &mut [u8], start: u64, at: u64, bytes: &[u8]) {
    for (position, byte) in (at..).zip(bytes) {
        let index = position.checked_sub(start);
        let index = index.and_then(|index| usize::try_from(index).ok());
        if let Some(place) = index.and_then(|index| target.get_mut(index)) {
            *place = *byte;
        }
    }
}

impl Rebuilder for RebuildLibrary {
    type Output = Vec<u8>;
    type Error = RebuildError;

    /// @brief Rebuilds the library.
    ///
    /// @param dump The library when its original initialization is called.
    ///
    /// @return The file.
    ///
    /// @retval `Err(RebuildError)` There are no headers, there are several, or
    /// they do not describe the memory.
    fn rebuild(&self, dump: &Dump) -> Result<Vec<u8>, RebuildError> {
        let image = match self.library.headers(dump, &dump.cpu) {
            Found::One(image) => image,
            Found::Nothing => return Err(RebuildError::NoHeader),
            Found::Several => return Err(RebuildError::SeveralHeaders),
        };
        let (place, init) = self.init(dump, &image)?;
        let mut contents = segments(dump, &image, self.limit)?;
        let header = image.header.to_bytes();
        let table: Vec<u8> = image
            .segments
            .iter()
            .flat_map(tailjump_elf::Segment::to_bytes)
            .collect();
        for content in &mut contents {
            overlay(
                &mut content.bytes,
                content.address,
                place,
                &init.to_le_bytes(),
            );
            overlay(&mut content.bytes, content.offset, 0, &header);
            overlay(
                &mut content.bytes,
                content.offset,
                image.header.e_phoff,
                &table,
            );
        }
        write_image(&image, &contents, self.limit)
    }
}
