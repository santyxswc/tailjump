/*
 * @file failures.rs
 * @brief Every way in which a file is not loaded.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Every way in which a file is not loaded.

use tailjump_core::mem::{AddressSpace, Backing, Limit, Limits, Overlap, PageRange, Permissions};
use tailjump_elf::{Header, LoadFailure, Segment, parse};
use tailjump_linux::binfmt::{Launch, Layout, LoadError, StackError, load};
use tailjump_linux::exec::{ExecError, Program, exec};

use crate::build::{
    BASE, INTERPRETER, LIMITS, R, RW, RX, SIZE, bytes, file, fixed, load_with, maps, segment, space,
};

/// @brief Loads a file that must fail with the default layout.
///
/// @param file The file.
///
/// @return The error, whose text is not empty.
fn failure(file: &[u8]) -> LoadError {
    let error = load_with(file, &Layout::default()).expect_err("the file should fail");
    assert_ne!(error.to_string(), "");
    error
}

#[test]
fn failures_of_the_headers_are_kept() {
    let error = failure(&fixed(&[segment(R, 1, BASE, (0x10, 0x10))]));
    let expected = LoadFailure::Misaligned {
        segment: 0,
        offset: 1,
        address: BASE,
    };
    assert_eq!(error.to_string(), expected.to_string());
    assert_eq!(error, LoadError::Failure(expected));
    assert!(error.is_kill());
}

#[test]
fn no_free_range() {
    // The window has room for it only if nothing is there.
    let file = file(Header::ET_DYN, false, &[segment(R, 0, 0, (0x10, 1 << 46))]);
    let elf = parse(&file).unwrap();
    let layout = Layout::default();
    let mut memory = space(&layout);
    for start in [1 << 45, 3 << 45] {
        let page = PageRange::new(start, 0x1000).unwrap();
        memory
            .map(page, Permissions::READ, Backing::Anonymous, Overlap::Refuse)
            .unwrap();
    }
    let before = maps(&memory);
    let error = load(&file, &elf, &mut memory, &layout).unwrap_err();
    assert_eq!(error, LoadError::NoFreeRange { size: 1 << 46 });
    assert!(error.is_kill());
    assert_ne!(error.to_string(), "");
    assert_eq!(maps(&memory), before);
}

#[test]
fn the_first_segment_does_not_replace_the_stack_and_the_others_do() {
    let layout = Layout::default();
    let place = 0x7fff_fffd_e000;
    let stack = PageRange::new(place, 0x2_1000).unwrap();
    let text = segment(RX, 0, BASE, (0x1000, 0x1000));
    let on_stack = segment(RW, 0, place, (0x1000, 0x1000));
    let mut memory = space(&layout);
    memory
        .map(
            stack,
            Permissions::READ,
            Backing::Anonymous,
            Overlap::Refuse,
        )
        .unwrap();
    let mut run = |segments: &[Segment]| {
        let file = fixed(segments);
        load(&file, &parse(&file).unwrap(), &mut memory, &layout).map(|_| maps(&memory).len())
    };
    let error = run(&[on_stack, text]).unwrap_err();
    assert_eq!(
        error,
        LoadError::Occupied {
            segment: 0,
            address: place
        }
    );
    assert_ne!(error.to_string(), "");
    // The text, the segment and what is left of the stack.
    assert_eq!(run(&[text, on_stack]), Ok(3));
}

#[test]
fn a_bias_can_push_a_segment_out() {
    // The first segment is the highest, and goes to the base. The other one
    // would be below address 0.
    let high = segment(R, 0, 0x6000_0000_0000, (0x10, 0x10));
    let low = segment(R, 0, 0, (0x10, 0x10));
    let error = failure(&file(Header::ET_DYN, true, &[low, high]));
    assert!(
        matches!(error, LoadError::Unmappable { segment: 0, .. }),
        "{error:?}"
    );
    assert!(error.is_kill());
    let error = failure(&file(Header::ET_DYN, true, &[high, low]));
    assert!(matches!(error, LoadError::Unmappable { .. }), "{error:?}");
}

#[test]
fn a_bias_can_push_the_entry_out() {
    let mut data = file(Header::ET_DYN, false, &[segment(R, 0, 0, (0x10, 0x10))]);
    data[24..32].copy_from_slice(&0x7000_0000_0000_u64.to_le_bytes());
    let error = failure(&data);
    assert_eq!(
        error,
        LoadError::EntryOutside {
            entry: 0x7fff_f7ff_e000 + 0x7000_0000_0000
        }
    );
    // With an interpreter nobody looks.
    let mut data = file(Header::ET_DYN, true, &[segment(R, 0, 0, (0x10, 0x10))]);
    data[24..32].copy_from_slice(&0x7000_0000_0000_u64.to_le_bytes());
    assert!(load_with(&data, &Layout::default()).is_ok());
}

#[test]
fn limits_are_errors_and_leave_the_memory_as_it_was() {
    let layout = Layout::default();
    let file = fixed(&[
        segment(RX, 0, BASE, (0x1000, 0x1000)),
        segment(RW, 0x2000, BASE + 0x2000, (0x123, 0x2123)),
    ]);
    let elf = parse(&file).unwrap();
    let pages = SIZE.div_ceil(4096);
    for (limits, expected) in [
        (
            Limits {
                object_size: SIZE as u64 - 1,
                ..LIMITS
            },
            Limit::ObjectSize,
        ),
        (
            Limits {
                objects: 0,
                ..LIMITS
            },
            Limit::Objects,
        ),
        (
            Limits {
                pages: pages - 1,
                ..LIMITS
            },
            Limit::Pages,
        ),
        // The file fits, and the copy of the page that is cleared does not.
        (Limits { pages, ..LIMITS }, Limit::Pages),
        (
            Limits {
                mappings: 2,
                ..LIMITS
            },
            Limit::Mappings,
        ),
        (
            Limits {
                mapping_size: 0x1fff,
                ..LIMITS
            },
            Limit::MappingSize,
        ),
    ] {
        let mut memory = AddressSpace::new(layout.bounds().unwrap(), limits);
        let error = load(&file, &elf, &mut memory, &layout).unwrap_err();
        assert_eq!(error, LoadError::Limit(expected));
        assert!(!error.is_kill());
        assert_ne!(error.to_string(), "");
        assert_eq!((memory.mappings().count(), memory.pages_in_use()), (0, 0));
    }
    let limits = Limits {
        pages: pages + 1,
        mappings: 3,
        mapping_size: 0x4000,
        objects: 1,
        object_size: SIZE as u64,
    };
    let mut memory = AddressSpace::new(layout.bounds().unwrap(), limits);
    load(&file, &elf, &mut memory, &layout).unwrap();
    assert_eq!(bytes(&memory, BASE, 4), b"\x7fELF");
}

#[test]
fn a_space_with_other_bounds_is_an_error_and_not_a_panic() {
    let file = fixed(&[segment(R, 0, 1 << 50, (0x10, 0x10))]);
    let elf = parse(&file).unwrap();
    let mut memory = space(&Layout::FOUR_LEVEL);
    let error = load(&file, &elf, &mut memory, &Layout::FIVE_LEVEL).unwrap_err();
    assert_eq!(
        error,
        LoadError::Unmappable {
            segment: 0,
            address: 1 << 50
        }
    );
}

/// @brief Starts a file as a program.
///
/// @param file The file.
///
/// @param layout Where the kernel puts things.
///
/// @param limits What its memory can take.
///
/// @return Nothing.
///
/// @retval `Err(ExecError)` It does not start.
fn exec_with(file: &[u8], layout: Layout, limits: Limits) -> Result<(), ExecError> {
    exec(&Program {
        file,
        elf: &parse(file).expect("the file should be accepted"),
        launch: Launch {
            path: b"/bin/program",
            arguments: &[b"program".to_vec()],
            environment: &[b"A=b".to_vec()],
            random: [0; 16],
        },
        files: &[],
        layout,
        limits,
        output_limit: 0,
    })
    .map(|_| ())
}

#[test]
fn whatever_the_limit_is_a_program_starts_or_says_which_one() {
    let file = fixed(&[segment(RX, 0, BASE, (0x1000, 0x1000))]);
    for limit in [Limit::Mappings, Limit::Pages, Limit::MappingSize] {
        let mut failures = 0_u64;
        loop {
            let mut limits = LIMITS;
            match limit {
                Limit::Mappings => limits.mappings = usize::try_from(failures).expect("small"),
                Limit::Pages => limits.pages = usize::try_from(failures).expect("small"),
                _ => limits.mapping_size = failures << 12,
            }
            let Err(error) = exec_with(&file, Layout::default(), limits) else {
                break;
            };
            let expected = [
                ExecError::Load(LoadError::Limit(limit)),
                ExecError::Stack(StackError::Limit(limit)),
            ];
            assert!(expected.contains(&error), "{limit:?} {failures}: {error:?}");
            assert_eq!(error.to_string(), limit.to_string());
            failures += 1;
        }
        assert!(failures > 1, "{limit:?} {failures}");
    }
}

#[test]
fn a_program_that_has_no_place_does_not_start() {
    let file = fixed(&[segment(RX, 0, BASE, (0x1000, 0x1000))]);
    // No address at all.
    let layout = Layout {
        minimum_address: u64::MAX,
        ..Layout::default()
    };
    let error = exec_with(&file, layout, LIMITS).expect_err("it has no memory");
    assert_eq!(error, ExecError::Load(LoadError::NoFreeRange { size: 0 }));
    // No room for the vDSO, for which the kernel kills the process.
    let size = 1 << 47;
    let layout = Layout {
        vdso_size: size,
        ..Layout::default()
    };
    let error = exec_with(&file, layout, LIMITS).expect_err("it is too large");
    assert_eq!(error, ExecError::Load(LoadError::NoFreeRange { size }));
}

#[test]
fn an_interpreter_is_named_with_its_bytes_escaped() {
    let mut data = file(
        Header::ET_EXEC,
        true,
        &[segment(RX, 0, BASE, (0x1000, 0x1000))],
    );
    let path = data
        .windows(INTERPRETER.len())
        .position(|it| it == INTERPRETER);
    data[path.expect("it has one") + 1] = 0x1b;
    let error = exec_with(&data, Layout::default(), LIMITS).expect_err("it is not here");
    assert_eq!(error, ExecError::Interpreter(b"/\x1bib/ld.so".to_vec()));
    assert!(error.to_string().contains(r"/\x1bib/ld.so"), "{error}");
}
