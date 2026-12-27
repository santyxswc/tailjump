/*
 * @file effects.rs
 * @brief Tests of what the system calls tell about the memory.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Tests of what the system calls tell about the memory.

use tailjump_core::mem::{Backing, Limits, PageId, PageRange, PageSpan, Permissions};
use tailjump_linux::effects::Effect;

use crate::linux::{
    BRK, CLOSE, FTRUNCATE, LIMITS, LSEEK, Linux, MEMFD, MMAP, MPROTECT, MSYNC, MUNMAP, OPEN, PAGE,
    PREAD, READ, READLINK, SCRATCH, WRITE,
};

/// @brief An address where nothing is mapped.
const A: u64 = 0x1000_0000;
/// @brief A buffer near the end of a page.
const BUFFER: u64 = SCRATCH + 9 * PAGE - 4;
/// @brief The permission to read.
const R: Permissions = Permissions::READ;
/// @brief Those to read and write.
const RW: Permissions = Permissions::READ.union(Permissions::WRITE);

/// @brief A range.
///
/// @param start Where it starts.
///
/// @param pages How many pages it has.
///
/// @return The range.
fn range(start: u64, pages: u64) -> PageRange {
    PageRange::new(start, pages * PAGE).expect("whole pages")
}

/// @brief The writes of the last call.
///
/// @param linux The program.
///
/// @return The address and the span of each one.
fn writes(linux: &Linux) -> Vec<(Option<u64>, PageSpan)> {
    let effects = linux.effects.0.iter();
    effects
        .filter_map(|effect| match effect {
            Effect::Write { address, span } => Some((*address, *span)),
            _ => None,
        })
        .collect()
}

/// @brief Checks that the last call told what it wrote to memory, all in the
/// buffer, and nothing else.
///
/// @param linux The program.
///
/// @param size How many bytes it wrote.
fn wrote_to_buffer(linux: &Linux, size: usize) {
    let writes = writes(linux);
    assert_eq!(writes.len(), linux.effects.0.len());
    let mut next = BUFFER;
    for (address, span) in &writes {
        assert_eq!(*address, Some(next));
        assert_eq!(span.offset as u64, next % PAGE);
        let now = linux.space.page_at(next).expect("it is mapped");
        assert_eq!(now.page, span.version.page);
        next += span.length as u64;
    }
    assert_eq!(next, BUFFER + size as u64);
}

#[test]
fn what_the_kernel_writes_for_the_program_is_told() {
    let mut linux = Linux::new();
    let own = linux.text(b"/proc/self/exe");
    assert_eq!(linux.call(OPEN, &[own, 0]), 3);
    assert_eq!(linux.effects.0, []);
    assert_eq!(linux.call(READ, &[3, BUFFER, 10_000]), 10_000);
    wrote_to_buffer(&linux, 10_000);
    // The first write to a page of zeros makes it, and the others do not.
    let copies = writes(&linux).into_iter().filter_map(|it| it.1.copied_from);
    assert_eq!(copies.collect::<Vec<_>>(), [PageId::Zero; 4]);
    assert_eq!(linux.call(PREAD, &[3, BUFFER, 100, 0]), 100);
    wrote_to_buffer(&linux, 100);
    assert_eq!(linux.call(READLINK, &[own, BUFFER, 100]), 18);
    wrote_to_buffer(&linux, 18);
    // What fails writes nothing, and what goes to the output is not memory.
    for (number, arguments) in [
        (READ, [3, 8, 4]),
        (READ, [99, BUFFER, 4]),
        (READ, [0, BUFFER, 4]),
        (WRITE, [1, BUFFER, 4]),
        (LSEEK, [3, 0, 0]),
        (MSYNC, [SCRATCH, PAGE, 4]),
        (CLOSE, [3, 0, 0]),
    ] {
        linux.call(number, &arguments);
        assert_eq!(linux.effects.0, [], "{number}");
    }
}

#[test]
fn what_goes_to_a_memfd_is_told_with_the_pages_of_its_mappings() {
    let mut linux = Linux::new();
    let name = linux.text(b"upX");
    linux.call(MEMFD, &[name, 0]);
    assert_eq!(linux.effects.0, []);
    assert_eq!(linux.call(WRITE, &[3, SCRATCH, 5000]), 5000);
    let spans = writes(&linux);
    let sizes: Vec<_> = spans.iter().map(|(_, span)| span.length).collect();
    assert_eq!(sizes, [4096, 904]);
    assert!(spans.iter().all(|(address, _)| address.is_none()));
    // The size goes first, because what it adds is zeros.
    assert!(matches!(linux.effects.0[0], Effect::Resize { .. }));
    let resizes = linux.effects.0.iter().filter_map(|effect| match effect {
        Effect::Resize { old, new, .. } => Some((*old, *new)),
        _ => None,
    });
    let resizes: Vec<_> = resizes.collect();
    assert_eq!(resizes, [(0, 4096), (4096, 5000)]);

    linux.call(MMAP, &[A, 2 * PAGE, 5, 0x11, 3]);
    let [Effect::Map { backing, .. }] = linux.effects.0[..] else {
        panic!("{:?}", linux.effects.0);
    };
    let (object, _) = backing.object().expect("a memfd");
    for (page, (_, span)) in (0..).zip(&spans) {
        assert_eq!(linux.space.page_at(A + page * PAGE), Ok(span.version));
    }
    // One that does not make it larger only writes.
    linux.call(LSEEK, &[3, 10, 0]);
    linux.call(WRITE, &[3, SCRATCH, 5]);
    assert_eq!((writes(&linux).len(), linux.effects.0.len()), (1, 1));
    linux.call(FTRUNCATE, &[3, 100]);
    let resize = Effect::Resize {
        object,
        old: 5000,
        new: 100,
    };
    assert_eq!(linux.effects.0, [resize]);
}

#[test]
fn every_change_to_the_mappings_is_told() {
    let mut linux = Linux::new();
    let heap = linux.call(BRK, &[0]).cast_unsigned();
    assert_eq!(linux.effects.0, []);
    let map = |start, pages, permissions| Effect::Map {
        range: range(start, pages),
        permissions,
        backing: Backing::Anonymous,
    };
    let unmap = |start, pages| Effect::Unmap {
        range: range(start, pages),
    };
    let protect = |start, pages, permissions| Effect::Protect {
        range: range(start, pages),
        permissions,
    };
    let anonymous = u64::MAX;
    let calls: [(u64, &[u64], Vec<Effect>); 12] = [
        (
            MMAP,
            &[A, 4 * PAGE, 3, 0x32, anonymous],
            vec![map(A, 4, RW)],
        ),
        (MMAP, &[A, 1, 1, 0x32, anonymous], vec![map(A, 1, R)]),
        (MMAP, &[A, 1, 1, 0x10_0022, anonymous], vec![]),
        (MPROTECT, &[A, 2 * PAGE, 1], vec![protect(A, 2, R)]),
        (MPROTECT, &[A, 0, 1], vec![]),
        (MUNMAP, &[A + 2 * PAGE, 1], vec![unmap(A + 2 * PAGE, 1)]),
        // It fails at the hole, and what is before it changed.
        (MPROTECT, &[A, 4 * PAGE, 3], vec![protect(A, 2, RW)]),
        (MPROTECT, &[A + 2 * PAGE, 1, 3], vec![]),
        (MUNMAP, &[A + 1, 1], vec![]),
        (BRK, &[heap + 5000], vec![map(heap, 2, RW)]),
        (BRK, &[heap + 5001], vec![]),
        (BRK, &[heap + 1], vec![unmap(heap + PAGE, 1)]),
    ];
    for (index, (number, arguments, expected)) in calls.into_iter().enumerate() {
        linux.call(number, arguments);
        assert_eq!(linux.effects.0, expected, "{index}");
    }
    // Shared memory without a file has an object.
    let address = linux.call(MMAP, &[0, PAGE, 3, 0x21, anonymous]);
    assert!(address > 0);
    let shared = linux.effects.0[..].iter().all(|effect| {
        matches!(
            effect,
            Effect::Map {
                backing: Backing::Shared { .. },
                ..
            }
        )
    });
    assert!(shared && linux.effects.0.len() == 1);
}

#[test]
fn what_was_done_before_a_limit_is_told() {
    let few = Limits {
        pages: 20,
        ..LIMITS
    };
    let mut linux = Linux::start(&[], few).expect("it starts");
    let name = linux.text(b"name");
    linux.call(MEMFD, &[name, 0]);
    let before = linux.space.pages_in_use();
    linux
        .try_call(WRITE, &[3, SCRATCH, 16 * PAGE])
        .expect_err("there are not so many pages");
    let written = writes(&linux).len();
    assert!(written > 0);
    assert_eq!(linux.space.pages_in_use(), before + written);
}
