/*
 * @file library.rs
 * @brief Libraries that cannot be rebuilt, and those that barely can.
 * @author Santiago Caicedo
 * @date 2026-12-29
 * @since 1.1.1
 * @copyright Apache-2.0
 */

//! @brief Libraries that cannot be rebuilt, and those that barely can.
//!
//! The dumps are made by hand, so that each one has a single thing that is not
//! as the packers of the samples leave it.

use tailjump_core::cpu::Cpu;
use tailjump_core::inst::Gpr;
use tailjump_core::mem::{PAGE_SIZE, PageRange, Permissions};
use tailjump_elf::{Dynamic, Header, Segment, SegmentKind, parse};
use tailjump_unpack::{Dump, Piece, Rebuilder, Region};
use tailjump_unpack_elf::{LoadedLibrary, RebuildError, RebuildLibrary};

/// @brief What was added to the addresses of the file.
const BIAS: u64 = 0x1000_0000;

/// @brief Where the packer starts in the file.
const STUB: u64 = 0x2000;

/// @brief Where the original initialization is.
const INIT: u64 = 0x1000;

/// @brief Where the dynamic section is.
const DYNAMIC: u64 = 0x180;

/// @brief The page of the stack.
const STACK: u64 = 0x7000_0000;

/// @brief What the memory has when the original initialization is called.
#[derive(Clone)]
struct Memory {
    /// @brief The ELF header in the stack.
    header: Header,
    /// @brief The program headers in the stack.
    segments: Vec<Segment>,
    /// @brief The ELF header at the start of the library, which is of the packed
    /// file, and its program headers.
    packed: (Header, Vec<Segment>),
    /// @brief The dynamic section.
    dynamic: [u64; 6],
    /// @brief Where the initialization was called.
    called: u64,
}

/// @brief A program header without an offset of its own.
///
/// @param kind Its type.
///
/// @param flags Its permissions.
///
/// @param address Its address and its offset.
///
/// @param size Its size.
///
/// @return The program header.
fn segment(kind: SegmentKind, flags: u32, address: u64, size: u64) -> Segment {
    Segment {
        p_type: kind.to_raw(),
        p_flags: flags,
        p_offset: address,
        p_vaddr: address,
        p_filesz: size,
        p_memsz: size,
        p_align: PAGE_SIZE,
        ..Segment::default()
    }
}

/// @brief The header of a library.
///
/// @param entry Its entry point, which nobody uses.
///
/// @param count How many program headers it has.
///
/// @return The header.
fn header(entry: u64, count: u16) -> Header {
    Header {
        e_type: Header::ET_DYN,
        e_entry: entry,
        e_phnum: count,
        ..Header::default()
    }
}

impl Memory {
    /// @brief The memory that a packer that does everything right leaves.
    ///
    /// @return It.
    fn honest() -> Self {
        let dynamic = segment(SegmentKind::Dynamic, 4, DYNAMIC, 48);
        let original = vec![
            segment(SegmentKind::Load, 4, 0, 0x200),
            segment(SegmentKind::Load, 5, INIT, 0x10),
            dynamic,
        ];
        let packed = vec![segment(SegmentKind::Load, 7, 0, 0x3000), dynamic];
        Self {
            header: header(0, 3),
            segments: original,
            packed: (header(STUB, 2), packed),
            // DT_NEEDED, DT_INIT and DT_NULL.
            dynamic: [1, 1, Dynamic::INIT, STUB, 0, 0],
            called: BIAS + INIT,
        }
    }

    /// @brief Makes the dump.
    ///
    /// @return The dump, with the library and the stack.
    fn dump(&self) -> Dump {
        let page = usize::try_from(PAGE_SIZE).expect("small");
        let mut library = vec![0xc3; 3 * page];
        let mut stack = vec![0; page];
        let headers = |header: &Header, segments: &[Segment]| {
            let table = segments.iter().flat_map(Segment::to_bytes);
            header
                .to_bytes()
                .into_iter()
                .chain(table)
                .collect::<Vec<_>>()
        };
        let put = |bytes: &mut [u8], at: usize, new: &[u8]| {
            bytes[at..at + new.len()].copy_from_slice(new);
        };
        put(&mut library, 0, &headers(&self.packed.0, &self.packed.1));
        let dynamic = self.dynamic.map(u64::to_le_bytes).concat();
        put(&mut library, 0x180, &dynamic);
        put(&mut stack, 0x100, &headers(&self.header, &self.segments));
        let region = |start: u64, bytes: Vec<u8>, permissions| Region {
            range: PageRange::new(start, bytes.len() as u64).expect("whole pages"),
            permissions,
            pieces: vec![Piece {
                address: start,
                bytes,
            }],
        };
        let data = Permissions::READ | Permissions::WRITE;
        let mut cpu = Cpu::new();
        cpu.set_rip(self.called);
        cpu.set_gpr(Gpr::Rsp, STACK);
        Dump {
            cpu,
            start: BIAS + STUB,
            regions: vec![
                region(BIAS, library, data | Permissions::EXECUTE),
                region(STACK, stack, data),
            ],
            trampoline: None,
        }
    }

    /// @brief Rebuilds the library.
    ///
    /// @return The file.
    ///
    /// @retval `Err(RebuildError)` It cannot be done.
    fn rebuild(&self) -> Result<Vec<u8>, RebuildError> {
        rebuild(&self.dump())
    }
}

/// @brief Rebuilds the library of a dump.
///
/// @param dump The dump.
///
/// @return The file.
///
/// @retval `Err(RebuildError)` It cannot be done.
fn rebuild(dump: &Dump) -> Result<Vec<u8>, RebuildError> {
    let library = LoadedLibrary::new(BIAS, BIAS + STUB, STACK + PAGE_SIZE - 0x100);
    RebuildLibrary::new(library, 1 << 20).rebuild(dump)
}

/// @brief The value of `DT_INIT` of a file.
///
/// @param file The file.
///
/// @return The value.
fn init(file: &[u8]) -> Option<u64> {
    let elf = parse(file).expect("it is one");
    Dynamic::read(file, &elf)?.value(Dynamic::INIT)
}

#[test]
fn the_initialization_leads_to_where_it_was_called() {
    let mut memory = Memory::honest();
    let file = memory.rebuild().expect("it has all");
    assert_eq!(init(&file), Some(INIT));
    assert_eq!(parse(&file).expect("valid").segments(), memory.segments);

    // The packer can have corrected it in memory already.
    memory.dynamic[3] = INIT;
    assert_eq!(memory.rebuild(), Ok(file));

    // Any other value means that something is not as it seems.
    for value in [0, INIT + 1, STUB + 1, u64::MAX] {
        memory.dynamic[3] = value;
        assert_eq!(memory.rebuild(), Err(RebuildError::Initialization));
    }
    // And so does a section without one: DT_FINI, or an end before it.
    for tag in [13, 0] {
        memory.dynamic[2] = tag;
        assert_eq!(memory.rebuild(), Err(RebuildError::Initialization));
    }
    let text = RebuildError::Initialization.to_string();
    assert!(text.contains("DT_INIT"), "{text}");
}

#[test]
fn a_dynamic_section_has_to_exist_and_to_be_in_memory() {
    // Neither of the two headers has one, so they agree.
    let mut memory = Memory::honest();
    memory.segments[2] = Segment::default();
    memory.packed.1[1] = Segment::default();
    assert_eq!(memory.rebuild(), Err(RebuildError::Initialization));

    for (address, size) in [(0x8000, 48), (0x2ff0, 48), (DYNAMIC, u64::MAX)] {
        let mut memory = Memory::honest();
        let dynamic = segment(SegmentKind::Dynamic, 4, address, size);
        memory.segments[2] = dynamic;
        memory.packed.1[1] = dynamic;
        let result = memory.rebuild();
        assert_eq!(result, Err(RebuildError::Initialization), "{address:#x}");
    }
}

#[test]
fn the_headers_have_to_be_others_of_this_library() {
    /// @brief Changes the memory.
    type Change = fn(&mut Memory);
    let changes: [(&str, Change); 7] = [
        ("those of the packed file", |memory| {
            (memory.header, memory.segments) = memory.packed.clone();
        }),
        ("a program with fixed addresses", |memory| {
            memory.header.e_type = Header::ET_EXEC;
        }),
        ("a dynamic section in another place", |memory| {
            memory.segments[2].p_vaddr += 8;
        }),
        ("no dynamic section", |memory| {
            memory.segments[2] = Segment::default();
        }),
        ("code that cannot be executed", |memory| {
            memory.segments[1].p_flags = 4;
        }),
        ("code that ends before", |memory| memory.called += 0x10),
        ("code that starts after", |memory| memory.called -= 1),
    ];
    for (name, change) in changes {
        let mut memory = Memory::honest();
        change(&mut memory);
        assert_eq!(memory.rebuild(), Err(RebuildError::NoHeader), "{name}");
    }
    // The last byte of the code is of the library.
    let mut memory = Memory::honest();
    memory.called += 0xf;
    let file = memory.rebuild().expect("it has all");
    assert_eq!(init(&file), Some(INIT + 0xf));

    // One with the same ELF header and other program headers is another one.
    let mut memory = Memory::honest();
    memory.packed = (memory.header, memory.segments.clone());
    memory.packed.1[1].p_flags = 7;
    assert!(memory.rebuild().is_ok());
}

#[test]
fn what_the_headers_say_has_to_be_in_memory() {
    let mut memory = Memory::honest();
    memory.segments[1].p_filesz = 0x2001;
    memory.segments[1].p_memsz = 0x2001;
    let missing = RebuildError::NotMapped { segment: 1 };
    assert_eq!(memory.rebuild(), Err(missing));

    // The stack of the packer ends where that of its caller starts, and the
    // headers are not looked for there.
    let mut dump = Memory::honest().dump();
    dump.cpu.set_gpr(Gpr::Rsp, STACK + 0x108);
    assert_eq!(rebuild(&dump), Err(RebuildError::NoHeader));
}
