/*
 * @file stack.rs
 * @brief Tests of the stack that a program starts with.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Tests of the stack that a program starts with.

use tailjump_core::mem::{Access, AddressSpace, Limit, Limits};
use tailjump_elf::parse;
use tailjump_linux::binfmt::{
    Image, Launch, Layout, LoadError, StackError, fill_stack, load, map_stack,
};

use crate::build::{BASE, LIMITS, RW, RX, bytes, fixed, maps, segment, stack};

/// @brief The end of the stack.
const TOP: u64 = 0x7fff_ffff_f000;

/// @brief The random bytes of the tests.
const RANDOM: [u8; 16] = *b"0123456789abcdef";

/// @brief Loads a file with its stack.
///
/// @param file The file.
///
/// @param limits What the memory grants.
///
/// @param path The path of the program.
///
/// @param arguments The arguments.
///
/// @return The memory, the image and the value of RSP.
///
/// @retval `Err(StackError)` The stack was not made.
fn start(
    file: &[u8],
    limits: Limits,
    path: &[u8],
    arguments: &[&[u8]],
) -> Result<(AddressSpace, Image, u64), StackError> {
    start_with(file, limits, path, arguments, &[])
}

/// @brief Loads a file with its stack and an environment.
///
/// @param file The file.
///
/// @param limits What the memory grants.
///
/// @param path The path of the program.
///
/// @param arguments The arguments.
///
/// @param environment The environment.
///
/// @return The memory, the image and the value of RSP.
///
/// @retval `Err(StackError)` The stack was not made.
fn start_with(
    file: &[u8],
    limits: Limits,
    path: &[u8],
    arguments: &[&[u8]],
    environment: &[&[u8]],
) -> Result<(AddressSpace, Image, u64), StackError> {
    let layout = Layout::default();
    let elf = parse(file).expect("the file should be accepted");
    let mut space = AddressSpace::new(layout.bounds().expect("usable addresses"), limits);
    map_stack(&mut space, &layout)?;
    let image = load(file, &elf, &mut space, &layout).expect("the file should load");
    let owned = |strings: &[&[u8]]| strings.iter().map(|it| it.to_vec()).collect::<Vec<_>>();
    let (arguments, environment) = (owned(arguments), owned(environment));
    let launch = Launch {
        path,
        arguments: &arguments,
        environment: &environment,
        random: RANDOM,
    };
    let pointer = fill_stack(&mut space, &layout, &elf, &image, &launch)?;
    Ok((space, image, pointer))
}

/// @brief Reads a word.
///
/// @param space The memory.
///
/// @param address Where it is.
///
/// @return The word.
fn word(space: &AddressSpace, address: u64) -> u64 {
    let mut buffer = [0; 8];
    space.peek(address, &mut buffer).expect("mapped memory");
    u64::from_le_bytes(buffer)
}

/// @brief Reads a string up to its NUL.
///
/// @param space The memory.
///
/// @param address Where it starts.
///
/// @return The string without the NUL.
fn string(space: &AddressSpace, address: u64) -> Vec<u8> {
    (address..TOP)
        .map(|at| bytes(space, at, 1)[0])
        .take_while(|byte| *byte != 0)
        .collect()
}

/// @brief A program of one segment, which has the headers.
///
/// @return The file.
fn simple() -> Vec<u8> {
    fixed(&[segment(RX, 0, BASE, (0x1000, 0x1000))])
}

#[test]
fn a_program_finds_its_arguments_and_its_auxiliary_vector() {
    let arguments: [&[u8]; 3] = [b"name", b"", b"../x\x1b\xff"];
    let environment: [&[u8]; 2] = [b"A=b", b"no equals sign"];
    let (space, image, pointer) =
        start_with(&simple(), LIMITS, b"./path", &arguments, &environment).expect("it starts");
    assert_eq!(pointer % 16, 0);
    assert_eq!(word(&space, pointer), 3);
    let mut at = pointer + 8;
    for argument in arguments {
        assert_eq!(string(&space, word(&space, at)), argument);
        at += 8;
    }
    assert_eq!(word(&space, at), 0);
    at += 8;
    for variable in environment {
        assert_eq!(string(&space, word(&space, at)), variable);
        at += 8;
    }
    assert_eq!(word(&space, at), 0);
    at += 8;
    let mut entries = Vec::new();
    while word(&space, at) != 0 {
        entries.push((word(&space, at), word(&space, at + 8)));
        at += 16;
    }
    assert_eq!(word(&space, at + 8), 0);
    let value = |kind| {
        let entry = entries.iter().find(|(other, _)| *other == kind);
        entry.expect("it is there").1
    };
    let [random, path, platform] = [value(25), value(31), value(15)];
    // The types are those of `linux/auxvec.h`, in the order of the kernel.
    let expected = [
        (33, 0),
        (51, 2048),
        (16, 0x078b_fbff),
        (6, 4096),
        (17, 100),
        (3, BASE + 64),
        (4, 56),
        (5, 1),
        (7, 0),
        (8, 0),
        (9, image.entry),
        (11, 1000),
        (12, 1000),
        (13, 1000),
        (14, 1000),
        (23, 0),
        (25, random),
        (26, 0),
        (31, path),
        (15, platform),
        (27, 28),
        (28, 32),
    ];
    assert_eq!(entries, expected);
    assert_eq!(bytes(&space, random, 16), RANDOM);
    assert_eq!(string(&space, path), b"./path");
    assert_eq!(string(&space, platform), b"x86_64");
    // From the end down: the path, the environment and the arguments, and the
    // name of the platform after them.
    assert_eq!(path, TOP - 8 - 7);
    let first = word(&space, pointer + 8);
    assert_eq!(first, path - 15 - 4 - 7 - 1 - 5);
    assert_eq!(platform, (first & !15) - 7);
    assert_eq!(random, platform - 16);
    // The last eight bytes are zero.
    assert_eq!(word(&space, TOP - 8), 0);
}

#[test]
fn the_same_launch_gives_the_same_stack() {
    let make = || start(&simple(), LIMITS, b"a", &[b"a", b"b"]).expect("it starts");
    let ((one, _, first), (two, _, second)) = (make(), make());
    assert_eq!(first, second);
    let size = usize::try_from(TOP - first).expect("small");
    assert_eq!(bytes(&one, first, size), bytes(&two, second, size));
}

#[test]
fn headers_outside_the_segments_are_not_announced() {
    let elsewhere = segment(RX, 0x1000, BASE, (0x1000, 0x1000));
    // It ends where the headers start.
    let before = segment(RX, 0, BASE, (64, 64));
    for segment in [elsewhere, before] {
        let (space, _, pointer) = start(&fixed(&[segment]), LIMITS, b"", &[]).expect("it starts");
        assert_eq!(word(&space, pointer), 0);
        // AT_PHDR, after the two ends and five entries. The kernel gives a zero.
        assert_eq!(word(&space, pointer + 24 + 5 * 16), 3);
        assert_eq!(word(&space, pointer + 24 + 5 * 16 + 8), 0);
    }
}

#[test]
fn the_stack_is_aligned_with_any_number_and_size_of_arguments() {
    for size in 0..16 {
        let argument = vec![b'a'; size];
        let (space, _, pointer) = start(&simple(), LIMITS, b"a", &[&argument]).expect("it starts");
        assert_eq!(pointer % 16, 0, "{size}");
        // AT_RANDOM is the entry 16, after one argument and the two ends.
        let random = word(&space, pointer + 32 + 16 * 16 + 8);
        assert_eq!(
            (bytes(&space, random, 16), random % 16),
            (RANDOM.to_vec(), 9)
        );
        assert_eq!(string(&space, random + 16), b"x86_64");
    }
    for count in 0..5 {
        let arguments = vec![&b"abc"[..]; count];
        let (space, _, pointer) = start(&simple(), LIMITS, b"a", &arguments).expect("it starts");
        assert_eq!(pointer % 16, 0, "{count}");
        assert_eq!(word(&space, pointer), count as u64);
    }
}

#[test]
fn the_stack_has_8_mib_and_the_permissions_that_the_file_asks_for() {
    let code = segment(RX, 0, BASE, (0x1000, 0x1000));
    for (flags, permissions) in [(RW, "rw-"), (RW | 1, "rwx")] {
        let file = fixed(&[code, stack(flags)]);
        let (space, ..) = start(&file, LIMITS, b"a", &[b"a"]).expect("it starts");
        let stack = &maps(&space)[1..];
        let ends = (
            stack[0].split('-').next().expect("an address"),
            stack[stack.len() - 1].contains("-7ffffffff000 "),
        );
        assert_eq!(ends, ("7fffff7ff000", true), "{stack:?}");
        assert!(
            stack.iter().all(|line| line.ends_with(permissions)),
            "{stack:?}"
        );
        let below = space.check(TOP - (8 << 20) - 1, 1, Access::Read);
        assert!(below.is_err());
    }
}

#[test]
fn the_stack_stays_away_from_what_is_below_it() {
    let near = TOP - (4 << 20);
    let file = fixed(&[
        segment(RX, 0, BASE, (0x1000, 0x1000)),
        segment(RW, 0x1000, near, (0x1000, 0x1000)),
    ]);
    let (space, _, _) = start(&file, LIMITS, b"a", &[b"a"]).expect("it starts");
    let first = space
        .mappings()
        .find(|mapping| mapping.range.start() > near)
        .expect("the stack");
    assert_eq!(first.range.start(), near + 0x1000 + (1 << 20));
}

#[test]
fn a_file_that_takes_the_place_of_the_stack_does_not_start() {
    let layout = Layout::default();
    let file = fixed(&[segment(RX, 0, TOP - 0x1000, (0x1000, 0x1000))]);
    let elf = parse(&file).expect("the file should be accepted");
    let mut space = crate::build::space(&layout);
    map_stack(&mut space, &layout).expect("it is free");
    let error = load(&file, &elf, &mut space, &layout).expect_err("the place is taken");
    assert!(matches!(error, LoadError::Occupied { .. }), "{error:?}");

    // A later segment replaces the stack, and the kernel cannot write there.
    let file = fixed(&[
        segment(RX, 0, BASE, (0x1000, 0x1000)),
        segment(RX, 0, TOP - 0x1000, (0x1000, 0x1000)),
    ]);
    let error = start(&file, LIMITS, b"a", &[b"a"]).expect_err("it is not writable");
    assert_eq!(error, StackError::Replaced);
    assert!(error.to_string().contains("where the stack goes"));
}

#[test]
fn arguments_that_execve_refuses_are_errors() {
    let long = vec![b'a'; 32 * 4096];
    let many = vec![&long[1..]; 17];
    for (path, arguments, expected) in [
        (&b"a"[..], vec![&long[..]], StackError::TooLong),
        (&long[..], vec![], StackError::TooLong),
        (b"a", many, StackError::TooLong),
        (b"a", vec![b"a\0b"], StackError::Nul),
        (b"a\0", vec![], StackError::Nul),
    ] {
        let error = start(&simple(), LIMITS, path, &arguments).expect_err("it is refused");
        assert_eq!(error, expected);
        assert_ne!(error.to_string(), "");
    }
    for (variable, expected) in [(&b"A\0"[..], StackError::Nul), (&long, StackError::TooLong)] {
        let error = start_with(&simple(), LIMITS, b"a", &[], &[variable]);
        assert_eq!(error.err(), Some(expected));
    }
    let largest = start(&simple(), LIMITS, b"a", &[&long[1..]]);
    assert!(largest.is_ok());
}

#[test]
fn the_stack_counts_for_the_limits_of_the_memory() {
    let none = Limits {
        mappings: 0,
        ..LIMITS
    };
    let error = start(&simple(), none, b"a", &[]).expect_err("no mappings");
    assert!(
        matches!(error, StackError::Limit(Limit::Mappings)),
        "{error:?}"
    );
    let few = Limits { pages: 7, ..LIMITS };
    let long = [b'a'; 9000];
    let error = start(&simple(), few, b"a", &[&long]).expect_err("no pages");
    assert!(
        matches!(error, StackError::Limit(Limit::Pages)),
        "{error:?}"
    );
    assert_ne!(error.to_string(), "");
    // It is data and nothing else unless the file says so.
    let (space, _, pointer) = start(&simple(), LIMITS, b"a", &[]).expect("it starts");
    let mapping = space.mapping_at(pointer).expect("the stack");
    assert!(mapping.permissions.allow(Access::Write));
}
