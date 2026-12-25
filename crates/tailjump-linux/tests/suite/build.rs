/*
 * @file build.rs
 * @brief Builds ELF files and loads them.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Builds ELF files and loads them.

use tailjump_core::mem::{AddressSpace, Limits, Mapping};
use tailjump_elf::{Header, Segment, SegmentKind, parse};
use tailjump_linux::binfmt::{Image, Layout, LoadError, load};

/// @brief Address at which the test programs are linked.
pub const BASE: u64 = 0x40_0000;
/// @brief Size of the files, not a multiple of the page size.
pub const SIZE: usize = 0x5080;
/// @brief Interpreter path of the files that have one.
pub const INTERPRETER: &[u8] = b"/lib/ld.so";
/// @brief Offset of that path.
const PATH: usize = 0xe00;

/// @brief `PF_X`.
pub const X: u32 = 1;
/// @brief `PF_W`.
pub const W: u32 = 2;
/// @brief `PF_R`.
pub const R: u32 = 4;
/// @brief Readable and writable.
pub const RW: u32 = R | W;
/// @brief Readable and executable.
pub const RX: u32 = R | X;

/// @brief Limits that no test file exceeds.
pub const LIMITS: Limits = Limits {
    pages: 256,
    mapping_size: u64::MAX,
    mappings: 256,
    object_size: 1 << 20,
    objects: 4,
};

/// @brief A `PT_LOAD` aligned to a page.
///
/// @param flags `p_flags`.
///
/// @param offset `p_offset`.
///
/// @param address `p_vaddr`.
///
/// @param sizes `p_filesz` and `p_memsz`.
///
/// @return The program header.
pub fn segment(flags: u32, offset: u64, address: u64, sizes: (u64, u64)) -> Segment {
    Segment {
        p_type: SegmentKind::Load.to_raw(),
        p_flags: flags,
        p_offset: offset,
        p_vaddr: address,
        p_paddr: address,
        p_filesz: sizes.0,
        p_memsz: sizes.1,
        p_align: 0x1000,
    }
}

/// @brief A `PT_GNU_STACK`.
///
/// @param flags `p_flags`.
///
/// @return The program header.
pub fn stack(flags: u32) -> Segment {
    Segment {
        p_type: SegmentKind::GnuStack.to_raw(),
        p_flags: flags,
        ..Segment::default()
    }
}

/// @brief Encodes a file without a zero byte after its headers. The entry point
/// is 0x200 bytes after the start of the first program header's segment.
///
/// @param kind `e_type`.
///
/// @param interpreter Whether it has a `PT_INTERP`.
///
/// @param segments The other program headers.
///
/// @return The file.
pub fn file(kind: u16, interpreter: bool, segments: &[Segment]) -> Vec<u8> {
    let mut segments = segments.to_vec();
    if interpreter {
        let size = INTERPRETER.len() as u64 + 1;
        segments.push(Segment {
            p_type: SegmentKind::Interp.to_raw(),
            p_offset: PATH as u64,
            p_filesz: size,
            p_memsz: size,
            ..Segment::default()
        });
    }
    let header = Header {
        e_type: kind,
        e_entry: segments[0].p_vaddr.wrapping_add(0x200),
        e_phnum: u16::try_from(segments.len()).expect("few segments"),
        ..Header::default()
    };
    let mut bytes = header.to_bytes().to_vec();
    bytes.extend(segments.iter().flat_map(Segment::to_bytes));
    let filler = |at: usize| u8::try_from((at ^ (at >> 8)) & 0xff).expect("a byte") | 1;
    bytes.extend((bytes.len()..SIZE).map(filler));
    if interpreter {
        bytes[PATH..PATH + INTERPRETER.len()].copy_from_slice(INTERPRETER);
        bytes[PATH + INTERPRETER.len()] = 0;
    }
    bytes
}

/// @brief A file with fixed addresses.
///
/// @param segments The program headers.
///
/// @return The file.
pub fn fixed(segments: &[Segment]) -> Vec<u8> {
    file(Header::ET_EXEC, false, segments)
}

/// @brief An empty address space.
///
/// @param layout The layout whose bounds it has.
///
/// @return The address space.
pub fn space(layout: &Layout) -> AddressSpace {
    AddressSpace::new(layout.bounds().expect("usable addresses"), LIMITS)
}

/// @brief Loads a file that must parse into an empty address space.
///
/// @param file The file.
///
/// @param layout The layout.
///
/// @return The memory and the image.
///
/// @retval `Err` The loader fails.
pub fn load_with(file: &[u8], layout: &Layout) -> Result<(AddressSpace, Image), LoadError> {
    let elf = parse(file).expect("the file should be accepted");
    let mut space = space(layout);
    let image = load(file, &elf, &mut space, layout)?;
    Ok((space, image))
}

/// @brief Loads a file that must load, with the default layout.
///
/// @param file The file.
///
/// @return The memory and the image.
pub fn loaded(file: &[u8]) -> (AddressSpace, Image) {
    load_with(file, &Layout::default()).expect("the file should load")
}

/// @brief Writes mappings as text: start, end, permissions, and offset in the
/// file unless they are anonymous.
///
/// @param space The memory.
///
/// @return A line for each mapping.
pub fn maps(space: &AddressSpace) -> Vec<String> {
    let line = |mapping: &Mapping| {
        let range = mapping.range;
        let place = format!(
            "{:x}-{:x} {}",
            range.start(),
            range.end(),
            mapping.permissions
        );
        match mapping.backing.object() {
            Some((_, offset)) => format!("{place} {offset:x}"),
            None => place,
        }
    };
    space.mappings().map(line).collect()
}

/// @brief Reads memory whatever its permissions are.
///
/// @param space The memory.
///
/// @param address First address.
///
/// @param size Number of bytes.
///
/// @return The bytes.
pub fn bytes(space: &AddressSpace, address: u64, size: usize) -> Vec<u8> {
    let mut buffer = vec![0; size];
    space.peek(address, &mut buffer).expect("mapped memory");
    buffer
}
