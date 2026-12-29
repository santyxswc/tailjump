/*
 * @file library.rs
 * @brief Starts libraries as a dynamic linker does.
 * @author Santiago Caicedo
 * @date 2026-12-29
 * @since 1.1.0
 * @copyright Apache-2.0
 */

//! @brief Starts libraries as a dynamic linker does.

use tailjump_core::inst::Gpr;
use tailjump_core::mem::{Access, AddressSpace, Limit, Limits};
use tailjump_elf::{Header, Segment, SegmentKind, parse};
use tailjump_linux::binfmt::{Launch, Layout, LoadError, StackError};
use tailjump_linux::exec::{ExecError, Program};
use tailjump_linux::library::{StartedLibrary, exec_library};

use crate::build::{LIMITS, R, RW, RX, maps, segment};
use crate::linux::{Linux, OPEN, READ};

/// @brief Where the initialization is in the library.
const INIT: u64 = 0x2010;

/// @brief A library with a hole of two pages between its segments.
///
/// @param tag The tag of its only entry before `DT_NULL`.
///
/// @param init The value of that entry.
///
/// @return The file.
fn library(tag: u64, init: u64) -> Vec<u8> {
    let segments = [
        segment(R, 0, 0, (0x200, 0x200)),
        segment(RX, 0x1000, 0x2000, (0x20, 0x20)),
        segment(RW, 0x2000, 0x5000, (0x10, 0x1800)),
        Segment {
            p_type: SegmentKind::Dynamic.to_raw(),
            p_vaddr: 0x180,
            ..Segment::default()
        },
    ];
    let header = Header {
        e_type: Header::ET_DYN,
        e_phnum: 4,
        ..Header::default()
    };
    let mut file = header.to_bytes().to_vec();
    file.extend(segments.iter().flat_map(Segment::to_bytes));
    file.resize(0x180, 0);
    for word in [tag, init, 0, 0] {
        file.extend(word.to_le_bytes());
    }
    file.resize(0x2010, 0);
    file
}

/// @brief Describes the library to whoever starts it.
///
/// @param file The file.
///
/// @param limits What its memory can take.
///
/// @return The started library.
///
/// @retval `Err(ExecError)` It does not start.
fn start(file: &[u8], limits: Limits) -> Result<StartedLibrary, ExecError> {
    exec_library(&Program {
        file,
        elf: &parse(file).expect("the file should be accepted"),
        launch: Launch {
            path: b"/usr/lib/it.so",
            arguments: &[b"program".to_vec(), b"-v".to_vec()],
            environment: &[b"A=b".to_vec()],
            random: [7; 16],
        },
        files: &[],
        layout: Layout::default(),
        limits,
        output_limit: 1024,
    })
}

/// @brief Reads words.
///
/// @param space The memory.
///
/// @param address Address of the first one.
///
/// @return The words.
fn words<const N: usize>(space: &AddressSpace, address: u64) -> [u64; N] {
    std::array::from_fn(|index| {
        let mut bytes = [0; 8];
        let at = address + 8 * index as u64;
        space.peek(at, &mut bytes).expect("mapped memory");
        u64::from_le_bytes(bytes)
    })
}

#[test]
fn the_initialization_is_called_with_the_arguments_of_the_program() {
    let StartedLibrary {
        started, linker, ..
    } = start(&library(12, INIT), LIMITS).expect("it starts");
    let (cpu, space, base) = (&started.cpu, &started.space, started.image.load_bias);
    assert_eq!(cpu.rip(), base + INIT);
    assert_eq!(started.image.entry, cpu.rip());
    let stack = cpu.gpr(Gpr::Rsp);
    assert_eq!(stack % 16, 8);
    let [back, count, first, second, end, variable, last] = words(space, stack);
    assert_eq!((back, count, end, last), (linker, 2, 0, 0));
    assert_eq!(cpu.gpr(Gpr::Rdi), count);
    assert_eq!(cpu.gpr(Gpr::Rsi), stack + 16);
    assert_eq!(cpu.gpr(Gpr::Rdx), stack + 40);
    let mut text = [0; 8];
    space.peek(first, &mut text).expect("mapped memory");
    assert_eq!(&text, b"program\0");
    assert!(first < second && second < variable);
    // Nobody can do anything where it returns.
    for access in [Access::Read, Access::Write, Access::Execute] {
        assert!(space.check(linker, 1, access).is_err());
    }
    // The program is not here, and the vector does not say that it is.
    let vector: [u64; 46] = words(space, stack + 56);
    let (entries, _) = vector.as_chunks::<2>();
    let value = |kind| {
        entries
            .iter()
            .find(|entry| entry[0] == kind)
            .map(|it| it[1])
    };
    // AT_PHDR, AT_BASE, AT_ENTRY and AT_PAGESZ
    assert_eq!([3, 7, 9, 6].map(value), [0, 0, 0, 4096].map(Some));
}

#[test]
fn the_whole_range_of_the_library_is_taken() {
    let library = start(&library(12, INIT), LIMITS).expect("it starts");
    let base = library.started.image.load_bias;
    let inside = maps(&library.started.space).into_iter().filter(|line| {
        let start = line.split('-').next().expect("an address");
        let start = u64::from_str_radix(start, 16).expect("a number");
        (base..base + 0x7000).contains(&start)
    });
    let expected = [
        (0, 0x1000, "r-- 0"),
        (0x1000, 0x2000, "---"),
        (0x2000, 0x3000, "r-x 1000"),
        (0x3000, 0x5000, "---"),
        (0x5000, 0x6000, "rw- 2000"),
        (0x6000, 0x7000, "rw-"),
    ];
    let expected =
        expected.map(|(from, to, rest)| format!("{:x}-{:x} {rest}", base + from, base + to));
    assert_eq!(inside.collect::<Vec<_>>(), expected);
}

#[test]
fn a_library_without_a_place_to_start_does_not_start() {
    let error = |file: &[u8]| start(file, LIMITS).expect_err("it does not start");
    // DT_FINI is not enough.
    let missing = error(&library(13, INIT));
    assert_eq!(missing, ExecError::NoInitialization);
    assert!(missing.to_string().contains("DT_INIT"));
    let far = error(&library(12, 1 << 47));
    assert!(matches!(
        far,
        ExecError::Load(LoadError::EntryOutside { .. })
    ));
    // Each hole is a mapping.
    let mut few = LIMITS;
    few.mappings = 5;
    let error = start(&library(12, INIT), few).expect_err("it does not start");
    assert_eq!(error, ExecError::Load(LoadError::Limit(Limit::Mappings)));
}

#[test]
fn the_library_is_not_the_program_that_runs() {
    let library = start(&library(12, INIT), LIMITS).expect("it starts");
    let mut linux = Linux::of(library.started);
    let vector = linux.cpu.gpr(Gpr::Rsp) + 56;
    let path = linux.text(b"/usr/lib/it.so");
    let program = linux.text(b"/proc/self/exe");
    let auxiliary = linux.text(b"/proc/self/auxv");
    let buffer = linux.text(&[0; 512]);
    linux.check(&[
        (OPEN, &[path, 0], 3),
        // Another program could write it, so it is not "text file busy".
        (OPEN, &[path, 1], -13),
        (OPEN, &[program, 0], -2),
        (OPEN, &[auxiliary, 0], 4),
        (READ, &[4, buffer, 512], 368),
    ]);
    assert_eq!(linux.bytes(buffer, 368), linux.bytes(vector, 368));
}

#[test]
fn whatever_the_limit_is_the_error_is_the_limit() {
    let file = library(12, INIT);
    for limit in [Limit::Mappings, Limit::Pages, Limit::MappingSize] {
        let mut failures = 0_u64;
        loop {
            let mut limits = LIMITS;
            match limit {
                Limit::Mappings => limits.mappings = usize::try_from(failures).expect("small"),
                Limit::Pages => limits.pages = usize::try_from(failures).expect("small"),
                _ => limits.mapping_size = failures << 12,
            }
            match start(&file, limits) {
                Ok(_) => break,
                Err(
                    ExecError::Load(LoadError::Limit(found))
                    | ExecError::Stack(StackError::Limit(found)),
                ) => assert_eq!(found, limit),
                Err(other) => panic!("{limit:?} {failures}: {other:?}"),
            }
            failures += 1;
        }
        // The library alone has six parts, with its holes.
        assert!(failures > 1, "{limit:?} {failures}");
        if limit == Limit::Mappings {
            assert!(failures > 6, "{failures}");
        }
    }
}

#[test]
fn a_library_needs_addresses_that_exist() {
    let file = library(12, INIT);
    let start = |layout: Layout| {
        let program = Program {
            file: &file,
            elf: &parse(&file).expect("the file should be accepted"),
            launch: Launch {
                path: b"/usr/lib/it.so",
                arguments: &[],
                environment: &[],
                random: [7; 16],
            },
            files: &[],
            layout,
            limits: LIMITS,
            output_limit: 1024,
        };
        exec_library(&program).map(|library| library.linker)
    };
    // There is nothing between the first address and the last one.
    for minimum_address in [Layout::default().task_size(), u64::MAX] {
        let layout = Layout {
            minimum_address,
            ..Layout::default()
        };
        let error = start(layout).expect_err("there is no room");
        assert_eq!(error, ExecError::Load(LoadError::NoFreeRange { size: 0 }));
    }
    // Without arguments the initialization gets the lists all the same.
    assert!(start(Layout::default()).is_ok());
}
