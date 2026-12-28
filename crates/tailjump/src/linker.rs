/*
 * @file linker.rs
 * @brief Recognizes the start of a dynamic linker, and makes one that does
 *        nothing.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

//! @brief Recognizes the start of a dynamic linker, and makes one that does
//! nothing.
//!
//! The stub of a packed dynamic program does what Linux does: it maps the
//! program, maps the dynamic linker that the program asks for, and jumps to the
//! second one. That jump is the end of the packer. Nothing after it is needed to
//! rebuild the program, so any valid file is enough for it to happen.

use std::sync::LazyLock;

use tailjump_core::cpu::Cpu;
use tailjump_core::mem::{AddressSpace, ObjectId, PAGE_SIZE};
use tailjump_elf::{Header, Part, Segment, SegmentKind, write};
use tailjump_linux::files::Files;

/// @brief Offset of the code of the stand-in, after its two headers.
const CODE: u64 = 0x78;

/// @brief Size of the stand-in. A stub reads the headers with one call, of 1024
/// bytes in UPX 5.0.0 and of 4096 in 5.3.1, and gives up if it gets fewer.
const SIZE: u64 = 2 * PAGE_SIZE;

/// @brief What the stand-in does if somebody executes it: it ends the process
/// with code 127, as a shell does when there is no program. The analysis ends
/// before.
const INSTRUCTIONS: [u8; 12] = [
    0xbf, 0x7f, 0, 0, 0, // mov edi, 127
    0xb8, 0xe7, 0, 0, 0, // mov eax, 231, exit_group
    0x0f, 0x05, // syscall
];

/// @brief The file that is there instead of a dynamic linker: a shared object of
/// one segment, with the headers that a packer reads.
///
/// It links nothing. A program that looks at it can tell that it is not a real
/// one.
static STAND_IN: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let header = Header {
        e_type: 3,
        e_entry: CODE,
        e_phnum: 1,
        ..Header::default()
    };
    let segment = Segment {
        p_type: 1,
        p_flags: 5,
        p_filesz: SIZE,
        p_memsz: SIZE,
        p_align: PAGE_SIZE,
        ..Segment::default()
    };
    let code = Part {
        offset: CODE,
        bytes: &INSTRUCTIONS,
    };
    let last = Part {
        offset: SIZE - 1,
        bytes: &[0],
    };
    // It is always the same input, and a test looks at the result.
    write(&header, &[segment], &[code, last], SIZE).unwrap_or_default()
});

/// @brief Puts the stand-in where a program looks for its dynamic linker.
///
/// @param space The memory, which holds the file.
///
/// @param files The files of the program.
///
/// @return The files. They are the same ones if there is no memory for another.
pub(crate) fn with_stand_in(space: &mut AddressSpace, files: Files) -> Files {
    match space.create_object(&STAND_IN) {
        Ok(object) => files.with_stand_in(object),
        Err(_) => files,
    }
}

/// @brief A dynamic linker that is about to start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Linker {
    /// @brief Whether it is the stand-in, and not a file of the analyst.
    pub stand_in: bool,
    /// @brief What was added to the addresses of its file. It wraps.
    pub base: u64,
}

/// @brief Tells whether execution is at the entry point of a file that the
/// program did not write.
///
/// What counts is the file and not its copy in memory, which the program could
/// have changed.
///
/// @param files The files of the program.
///
/// @param cpu The registers.
///
/// @param space The memory.
///
/// @return The dynamic linker, or `None` if RIP is anywhere else, if the file is
/// of the program, or if what is there is not what the file has.
pub(crate) fn starting(files: &Files, cpu: &Cpu, space: &AddressSpace) -> Option<Linker> {
    let address = cpu.rip();
    let mapping = space.mapping_at(address)?;
    let (object, start) = mapping.backing.object()?;
    let stand_in = files.is_stand_in(object)?;
    let offset = start.checked_add(address.checked_sub(mapping.range.start())?)?;

    let entry = entry_point(space, object)?;
    if entry.1 != offset {
        return None;
    }
    // The program can write in its own copy of a page.
    let rest = PAGE_SIZE.saturating_sub(address % PAGE_SIZE);
    let mut original = vec![0; usize::try_from(rest).ok()?];
    let length = space.read_object(object, offset, &mut original).ok()?;
    original.truncate(length);
    let mut present = vec![0; length];
    space.peek(address, &mut present).ok()?;
    (original == present).then(|| Linker {
        stand_in,
        base: address.wrapping_sub(entry.0),
    })
}

/// @brief Finds where a file starts.
///
/// @param space The memory, which holds the file.
///
/// @param object The file.
///
/// @return The address in its header and the offset of that address, or `None`
/// if it is not an ELF file that starts in one of its loaded segments.
fn entry_point(space: &AddressSpace, object: ObjectId) -> Option<(u64, u64)> {
    let mut bytes = [0; Header::SIZE];
    read_exact(space, object, 0, &mut bytes)?;
    let header = Header::from_bytes(&bytes);
    if header.magic() != Header::MAGIC || header.e_phentsize != Segment::ENTRY_SIZE {
        return None;
    }
    (0..u64::from(header.e_phnum)).find_map(|index| {
        let mut bytes = [0; Segment::SIZE];
        let place = index.checked_mul(Segment::ENTRY_SIZE.into())?;
        let place = header.e_phoff.checked_add(place)?;
        read_exact(space, object, place, &mut bytes)?;
        let segment = Segment::from_bytes(&bytes);
        let distance = header.e_entry.checked_sub(segment.p_vaddr)?;
        let inside = segment.kind() == SegmentKind::Load && distance < segment.p_filesz;
        let offset = segment.p_offset.checked_add(distance)?;
        inside.then_some((header.e_entry, offset))
    })
}

/// @brief Reads a part of a file that has to be there.
///
/// @param space The memory, which holds the file.
///
/// @param object The file.
///
/// @param offset Where the part is.
///
/// @param\[out\] bytes Receives it.
///
/// @return `None` if the file ends before.
fn read_exact(space: &AddressSpace, object: ObjectId, offset: u64, bytes: &mut [u8]) -> Option<()> {
    let read = space.read_object(object, offset, bytes).ok()?;
    (read == bytes.len()).then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stand_in_is_a_shared_object_that_linux_would_start() {
        let elf = tailjump_elf::parse(&STAND_IN);
        let shape = elf.map(|elf| (elf.header().e_entry, elf.segments().len()));
        assert_eq!(shape, Ok((CODE, 1)));
        assert_eq!(STAND_IN.len(), 8192);
        assert_eq!(STAND_IN.get(0x78..0x84), Some(&INSTRUCTIONS[..]));
    }
}
