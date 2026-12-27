/*
 * @file memory_calls.rs
 * @brief Tests of the system calls about memory.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Tests of the system calls about memory.
//!
//! The results of the tables are those of Linux: `samples/src/calls.asm` makes
//! the same calls, except for those whose result depends on the machine, and
//! `samples/run.sh` compares them with the running kernel.

use tailjump_core::mem::{Limit, Limits};
use tailjump_linux::binfmt::Layout;
use tailjump_linux::syscalls::End;

use crate::linux::{
    BRK, FTRUNCATE, LIMITS, LSEEK, Linux, MEMFD, MMAP, MPROTECT, MSYNC, MUNMAP, OPEN, PAGE, PREAD,
    SCRATCH, WRITE,
};

/// @brief `PROT_NONE`.
const NONE: u64 = 0;
/// @brief `PROT_READ`.
const R: u64 = 1;
/// @brief `PROT_READ` and `PROT_WRITE`.
const RW: u64 = 3;
/// @brief `PROT_READ` and `PROT_EXEC`.
const RX: u64 = 5;

/// @brief `MAP_SHARED`.
const SHARED: u64 = 1;
/// @brief `MAP_PRIVATE`.
const PRIVATE: u64 = 2;
/// @brief `MAP_SHARED_VALIDATE`.
const VALIDATE: u64 = 3;
/// @brief `MAP_FIXED`.
const FIXED: u64 = 0x10;
/// @brief `MAP_PRIVATE` and `MAP_ANONYMOUS`.
const MEMORY: u64 = 0x22;
/// @brief `MAP_ANONYMOUS`.
const ANONYMOUS: u64 = 0x20;
/// @brief `MAP_32BIT`.
const LOW: u64 = 0x40;
/// @brief `MAP_NORESERVE`.
const NO_RESERVE: u64 = 0x4000;
/// @brief `MAP_FIXED_NOREPLACE`.
const NO_REPLACE: u64 = 0x10_0000;

/// @brief An address where nothing is mapped.
const A: u64 = 0x1000_0000;
/// @brief Another one.
const B: u64 = 0x2000_0000;
/// @brief The end of the addresses.
const TOP: u64 = 0x7fff_ffff_f000;
/// @brief The place of the vDSO, the highest thing below the stack.
const VDSO: u64 = 0x7fff_f7ff_7000;
/// @brief What a descriptor is in a call that has none.
const NO_FILE: u64 = u64::MAX;
/// @brief A terabyte.
const TERABYTE: u64 = 1 << 40;

/// @brief `EPERM` as a result.
const EPERM: i64 = -1;
/// @brief `EBADF`.
const EBADF: i64 = -9;
/// @brief `ENOMEM`.
const ENOMEM: i64 = -12;
/// @brief `EACCES`.
const EACCES: i64 = -13;
/// @brief `EFAULT`.
const EFAULT: i64 = -14;
/// @brief `EEXIST`.
const EEXIST: i64 = -17;
/// @brief `ENODEV`.
const ENODEV: i64 = -19;
/// @brief `EINVAL`.
const EINVAL: i64 = -22;
/// @brief `EOVERFLOW`.
const EOVERFLOW: i64 = -75;
/// @brief `EOPNOTSUPP`.
const EOPNOTSUPP: i64 = -95;

#[test]
fn mmap_checks_its_arguments_in_the_order_of_linux() {
    Linux::new().check(&[
        (MMAP, &[A, PAGE, RW, MEMORY, NO_FILE, 1], EINVAL),
        (MMAP, &[0, 0, RW, PRIVATE, 99], EBADF),
        (MMAP, &[0, 0, RW, MEMORY, NO_FILE], EINVAL),
        (MMAP, &[0, u64::MAX, RW, MEMORY, NO_FILE], ENOMEM),
        (MMAP, &[0, TOP + PAGE, RW, MEMORY, NO_FILE], ENOMEM),
        (MMAP, &[A + 1, PAGE, RW, MEMORY | FIXED, NO_FILE], EINVAL),
        (MMAP, &[0, PAGE, RW, MEMORY | FIXED, NO_FILE], EPERM),
        (MMAP, &[TOP, PAGE, RW, MEMORY | FIXED, NO_FILE], ENOMEM),
        (MMAP, &[0, PAGE, RW, ANONYMOUS, NO_FILE], EINVAL),
        (MMAP, &[0, PAGE, RW, VALIDATE | ANONYMOUS, NO_FILE], EINVAL),
        // The standard output is not a file.
        (MMAP, &[0, PAGE, R, PRIVATE, 1], ENODEV),
        // Huge pages, of which there are none.
        (MMAP, &[0, PAGE, RW, MEMORY | 0x4_0000, NO_FILE], ENOMEM),
    ]);
}

#[test]
fn mmap_puts_things_where_linux_does() {
    let (at, lower) = (A.cast_signed(), VDSO.cast_signed());
    let page = PAGE.cast_signed();
    let mut linux = Linux::new();
    linux.check(&[
        (MMAP, &[A, 3 * PAGE, RW, MEMORY | FIXED, NO_FILE], at),
        (
            MMAP,
            &[A + PAGE, PAGE, R, MEMORY | NO_REPLACE, NO_FILE],
            EEXIST,
        ),
        (
            MMAP,
            &[A + 3 * PAGE, 1, R, MEMORY | NO_REPLACE, NO_FILE],
            at + 3 * page,
        ),
        // A hint is rounded down and used if there is room.
        (
            MMAP,
            &[B + 0x123, PAGE, RW, MEMORY, NO_FILE],
            B.cast_signed(),
        ),
        // Without one that can be used, it goes below the last mapping.
        (MMAP, &[B, PAGE, RW, MEMORY, NO_FILE], lower - page),
        (MMAP, &[0, 2 * PAGE, RW, MEMORY, NO_FILE], lower - 3 * page),
        (MMAP, &[TOP, PAGE, RW, MEMORY, NO_FILE], lower - 4 * page),
        // The lowest addresses are not for programs, so the hint is moved.
        (MMAP, &[1 << 12, PAGE, RW, MEMORY, NO_FILE], 0x1_0000),
        (MMAP, &[0, PAGE, RW, MEMORY | LOW, NO_FILE], 0x4000_0000),
        (
            MMAP,
            &[0x7fff_f000, PAGE, RW, MEMORY | LOW, NO_FILE],
            0x7fff_f000,
        ),
        (
            MMAP,
            &[0x8000_0000, PAGE, RW, MEMORY | LOW, NO_FILE],
            0x4000_1000,
        ),
    ]);
    assert_eq!(linux.access(A), "rw-");
    assert_eq!(linux.access(A + 3 * PAGE), "r--");
    assert_eq!(linux.access(A + 4 * PAGE), "");
}

#[test]
fn memory_that_fills_huge_pages_is_aligned_to_them() {
    let huge = 2 << 20;
    let map = |linux: &mut Linux, hint, size, flags| {
        let result = linux.call(MMAP, &[hint, size, RW, flags, NO_FILE]);
        result.cast_unsigned()
    };
    let mut linux = Linux::new();
    // Shared memory is a file, and is not aligned.
    let shared = map(&mut linux, 0, huge, SHARED | ANONYMOUS);
    assert_eq!(shared, VDSO - huge);
    // The last multiple of 2 MiB with room below that, and the next one.
    assert_eq!(map(&mut linux, 0, huge, MEMORY), 0x7fff_f7a0_0000);
    assert_eq!(map(&mut linux, 0, huge, MEMORY), 0x7fff_f780_0000);
    // What does not fill them goes in the first hole.
    let hole = map(&mut linux, 0, huge + PAGE, MEMORY);
    assert_eq!(hole, 0x7fff_f780_0000 - huge - PAGE);
    // Nor is it aligned if there is an address, although it is taken.
    let small = map(&mut linux, SCRATCH, huge, MEMORY);
    assert_eq!(small, hole - huge);
    // Nor is a private file.
    let own = linux.text(b"/proc/self/exe");
    assert_eq!(linux.call(OPEN, &[own, 0]), 3);
    let file = linux.call(MMAP, &[0, huge, R, PRIVATE, 3]);
    assert_eq!(file.cast_unsigned(), small - huge);
}

#[test]
fn the_ends_of_every_range_are_valid() {
    let (low, last) = (0x1_0000_u64, TOP - PAGE);
    let total = 8 << 30;
    let mut linux = Linux::new();
    let name = linux.text(b"name");
    assert_eq!(linux.access(VDSO), "---");
    linux.check(&[
        (
            MMAP,
            &[low, PAGE, RW, MEMORY | FIXED, NO_FILE],
            low.cast_signed(),
        ),
        (
            MMAP,
            &[low - PAGE, PAGE, RW, MEMORY | FIXED, NO_FILE],
            EPERM,
        ),
        (
            MMAP,
            &[last, PAGE, RW, MEMORY | FIXED, NO_FILE],
            last.cast_signed(),
        ),
        (MUNMAP, &[last, PAGE], 0),
        (
            MMAP,
            &[TERABYTE, total, RW, MEMORY, NO_FILE],
            TERABYTE.cast_signed(),
        ),
        (MMAP, &[0, total + 1, RW, MEMORY, NO_FILE], ENOMEM),
        (MPROTECT, &[TERABYTE, total, R], 0),
        (MPROTECT, &[TERABYTE, total, RW], 0),
        // What can be written already is not counted again.
        (MUNMAP, &[TERABYTE, total], 0),
        (
            MMAP,
            &[A, 2 * total, RW, MEMORY | NO_RESERVE | FIXED, NO_FILE],
            A.cast_signed(),
        ),
        (MPROTECT, &[A, 2 * total, RW | 4], 0),
        // PROT_SEM does nothing.
        (MPROTECT, &[A, PAGE, RW | 8], 0),
        (MUNMAP, &[A, 2 * total], 0),
        (BRK, &[0x40_1000 + total], 0x40_1000 + total.cast_signed()),
        (BRK, &[0x40_1000], 0x40_1000),
        (BRK, &[0x40_1000 + total + 1], 0x40_1000),
    ]);
    // Those are the addresses of the strings too.
    let mut linux = Linux::new();
    assert_eq!(linux.text(b"name"), name);
    let largest = i64::MAX.cast_unsigned();
    linux.check(&[
        (MEMFD, &[name, 0], 3),
        (MMAP, &[A, PAGE, R, SHARED | FIXED, 3], A.cast_signed()),
        // A memfd can be written, so its mapping can be too.
        (MPROTECT, &[A, PAGE, RW], 0),
        // Only MAP_SHARED_VALIDATE looks at the flags.
        (MMAP, &[B, PAGE, R, SHARED | NO_REPLACE, 3], B.cast_signed()),
        (LSEEK, &[3, largest - 1, 0], largest.cast_signed() - 1),
        (WRITE, &[3, name, 4], 1),
        (LSEEK, &[3, 0, 1], largest.cast_signed()),
        (FTRUNCATE, &[3, largest], 0),
    ]);
}

#[test]
fn addresses_of_57_bits_are_only_for_who_asks_for_them() {
    let mut linux = Linux::start_in(Layout::FIVE_LEVEL, &[], LIMITS).expect("it starts");
    let window = Layout::FIVE_LEVEL.map_window;
    let mut map = |hint, size| {
        let result = linux.call(MMAP, &[hint, size, NONE, MEMORY, NO_FILE]);
        result.cast_unsigned()
    };
    let high = 1 << 50;
    assert!(map(0, PAGE) < window);
    assert_eq!(map(high, PAGE), high);
    // It is taken, so it goes to the end of all the addresses.
    let other = map(high, PAGE);
    assert!(other > high, "{other:#x}");
    // One that starts below the window does not leave it.
    assert!(map(window - 2 * PAGE, TERABYTE) < window - TERABYTE);
}

#[test]
fn what_can_be_written_or_executed_can_be_read() {
    let mut linux = Linux::new();
    for (protection, expected) in [
        (0, "---"),
        (1, "r--"),
        (2, "rw-"),
        (4, "r-x"),
        (6, "rwx"),
        (7, "rwx"),
        (8, "---"),
    ] {
        linux.call(MMAP, &[A, PAGE, protection, MEMORY | FIXED, NO_FILE]);
        assert_eq!(linux.access(A), expected, "{protection}");
        linux.call(MMAP, &[A, PAGE, NONE, MEMORY | FIXED, NO_FILE]);
        linux.call(MPROTECT, &[A, PAGE, protection]);
        assert_eq!(linux.access(A), expected, "{protection}");
    }
}

#[test]
fn a_fixed_mapping_replaces_what_was_there() {
    let mut linux = Linux::new();
    linux.call(MMAP, &[A, 3 * PAGE, RW, MEMORY | FIXED, NO_FILE]);
    linux
        .space
        .write(A, &[1; 3 * 4096])
        .expect("it is writable");
    linux.call(MMAP, &[A + PAGE, PAGE, RW, MEMORY | FIXED, NO_FILE]);
    let firsts = [0, 1, 2].map(|page| linux.bytes(A + page * PAGE, 1)[0]);
    assert_eq!(firsts, [1, 0, 1]);
}

#[test]
fn a_file_is_mapped_with_the_rules_of_its_descriptor() {
    let mut linux = Linux::new();
    let own = linux.text(b"/proc/self/exe");
    assert_eq!(linux.call(OPEN, &[own, 0]), 3);
    let at = A.cast_signed();
    let last_page = 0x7fff_ffff_ffff_f000;
    linux.check(&[
        (MMAP, &[A, PAGE, RW, SHARED, 3], EACCES),
        (MMAP, &[A, PAGE, RX, SHARED | FIXED, 3], at),
        (MPROTECT, &[A, PAGE, RW], EACCES),
        (MPROTECT, &[A, PAGE, R], 0),
        (MMAP, &[A, PAGE, R, VALIDATE | FIXED, 3], at),
        (MMAP, &[A, PAGE, R, VALIDATE | NO_REPLACE, 3], EEXIST),
        (
            MMAP,
            &[A + PAGE, PAGE, R, VALIDATE | NO_REPLACE, 3],
            EOPNOTSUPP,
        ),
        (MMAP, &[0, PAGE, R, PRIVATE | 0x100, 3], EINVAL),
        (MMAP, &[0, PAGE, R, PRIVATE | 0x4_0000, 3], EINVAL),
        (MMAP, &[0, PAGE, R, PRIVATE, 3, last_page], EOVERFLOW),
        (MMAP, &[0, PAGE, R, 0, 3], EINVAL),
        (MMAP, &[0, PAGE, R, 8, 3], EINVAL),
        // The changes to a private one are not for the file.
        (
            MMAP,
            &[B, PAGE, RW, PRIVATE | FIXED, 3, PAGE],
            B.cast_signed(),
        ),
    ]);
    let file = crate::linux::program();
    assert_eq!(linux.bytes(A, 4096), file[..4096]);
    assert_eq!(linux.bytes(B, 4096), file[4096..8192]);
    linux.space.write(B, b"changed").expect("it is writable");
    assert_eq!(linux.call(PREAD, &[3, SCRATCH + PAGE, 7, PAGE]), 7);
    assert_eq!(linux.bytes(SCRATCH + PAGE, 7), file[4096..4103]);
}

#[test]
fn what_is_written_to_a_memfd_is_what_its_mappings_have() {
    let mut linux = Linux::new();
    let name = linux.text(b"upX");
    let code = linux.text(b"\x0f\x05\xc3");
    let at = A.cast_signed();
    linux.check(&[
        (MEMFD, &[name, 0x10], 3),
        (WRITE, &[3, code, 3], 3),
        (FTRUNCATE, &[3, 2 * PAGE], 0),
        (MMAP, &[A, 2 * PAGE, RW, SHARED | FIXED, 3], at),
        (MMAP, &[B, 2 * PAGE, RX, SHARED | FIXED, 3], B.cast_signed()),
    ]);
    assert_eq!(linux.bytes(B, 4), b"\x0f\x05\xc3\0");
    // They are the same page and not copies.
    let page = |linux: &Linux, address| linux.space.page_at(address).expect("a page");
    assert_eq!(page(&linux, A), page(&linux, B));
    let before = page(&linux, B);
    linux.space.write(A, b"\x90").expect("it is writable");
    assert_eq!(linux.bytes(B, 2), b"\x90\x05");
    assert_ne!(page(&linux, B), before);
    // And they stay after the descriptor is closed.
    assert_eq!(linux.call(crate::linux::CLOSE, &[3]), 0);
    assert_eq!(linux.bytes(B, 2), b"\x90\x05");
}

#[test]
fn shared_memory_without_a_file_is_one_object() {
    let mut linux = Linux::new();
    let flags = SHARED | ANONYMOUS | FIXED;
    linux.call(MMAP, &[A, 2 * PAGE, RW, flags, NO_FILE]);
    linux.space.write(A + PAGE, b"x").expect("it is writable");
    let mapping = linux.space.mapping_at(A).expect("it is mapped");
    let (object, _) = mapping.backing.object().expect("an object");
    assert_eq!(linux.space.object_size(object), Ok(2 * PAGE));
    // It goes away with the mapping.
    assert_eq!(linux.call(MUNMAP, &[A, 2 * PAGE]), 0);
    assert!(linux.space.object_size(object).is_err());
}

#[test]
fn munmap_makes_holes() {
    let mut linux = Linux::new();
    linux.call(MMAP, &[A, 3 * PAGE, RW, MEMORY | FIXED, NO_FILE]);
    linux.check(&[
        (MUNMAP, &[A + 1, PAGE], EINVAL),
        (MUNMAP, &[A, 0], EINVAL),
        (MUNMAP, &[A, TOP], EINVAL),
        (MUNMAP, &[0u64.wrapping_sub(PAGE), PAGE], EINVAL),
        (MUNMAP, &[TOP, PAGE], EINVAL),
        (MUNMAP, &[B, PAGE], 0),
        (MUNMAP, &[A + PAGE, 1], 0),
    ]);
    let pages = [0, 1, 2].map(|page| linux.access(A + page * PAGE));
    assert_eq!(pages, ["rw-", "", "rw-"]);
}

#[test]
fn mprotect_changes_what_is_before_a_hole() {
    let mut linux = Linux::new();
    linux.call(MMAP, &[A, 4 * PAGE, RW, MEMORY | FIXED, NO_FILE]);
    linux.call(MUNMAP, &[A + 2 * PAGE, PAGE]);
    linux.check(&[
        (MPROTECT, &[A + 1, PAGE, R], EINVAL),
        (MPROTECT, &[A + 1, 0, R], EINVAL),
        (MPROTECT, &[B, 0, 0x100], 0),
        (MPROTECT, &[A, PAGE, 0x100], EINVAL),
        (MPROTECT, &[A, u64::MAX, R], ENOMEM),
        (MPROTECT, &[A, 1 << 63, R], ENOMEM),
        (MPROTECT, &[B, PAGE, R], ENOMEM),
        (MPROTECT, &[A, 4 * PAGE, R], ENOMEM),
    ]);
    let pages = [0, 1, 2, 3].map(|page| linux.access(A + page * PAGE));
    assert_eq!(pages, ["r--", "r--", "", "rw-"]);
    linux.check(&[
        (MPROTECT, &[A + PAGE, 1, NONE], 0),
        (WRITE, &[1, A + PAGE, 1], EFAULT),
        (WRITE, &[1, A, 2 * PAGE], 4096),
    ]);
}

#[test]
fn msync_only_looks_at_its_arguments() {
    let mut linux = Linux::new();
    linux.call(MMAP, &[A, 2 * PAGE, RW, MEMORY | FIXED, NO_FILE]);
    linux.check(&[
        (MSYNC, &[A, PAGE, 8], EINVAL),
        (MSYNC, &[A, PAGE, 5], EINVAL),
        (MSYNC, &[A + 1, PAGE, 4], EINVAL),
        (MSYNC, &[A, PAGE, 4], 0),
        (MSYNC, &[A, 2 * PAGE, 1 << 32 | 2], 0),
        (MSYNC, &[B, 0, 4], 0),
        (MSYNC, &[B, PAGE, 1], ENOMEM),
        (MSYNC, &[A, 3 * PAGE, 4], ENOMEM),
        // The size becomes zero when it is rounded.
        (MSYNC, &[B, u64::MAX, 4], 0),
    ]);
}

#[test]
fn the_break_moves_and_never_fails_with_an_error() {
    let mut linux = Linux::new();
    let first = linux.call(BRK, &[0]);
    // The kernel puts it after the last segment.
    assert_eq!(first, 0x40_1000);
    let start = first.cast_unsigned();
    assert_eq!(linux.access(start), "");
    linux.check(&[
        (BRK, &[start - 1], first),
        (BRK, &[u64::MAX], first),
        (BRK, &[start + 10], first + 10),
        (BRK, &[start + 5 * PAGE], first + 5 * 4096),
    ]);
    assert_eq!(linux.access(start + 5 * PAGE - 1), "rw-");
    linux
        .space
        .write(start + PAGE, b"x")
        .expect("it is writable");
    // What is given back is zero if it is taken again.
    linux.check(&[
        (BRK, &[start + 1], first + 1),
        (BRK, &[start + 5 * PAGE], first + 5 * 4096),
    ]);
    assert_eq!(linux.bytes(start + PAGE, 1), [0]);
    // A page stays free between the heap and what is above.
    let above = start + 8 * PAGE;
    linux.call(MMAP, &[above, PAGE, R, MEMORY | FIXED, NO_FILE]);
    linux.check(&[
        (BRK, &[above], first + 5 * 4096),
        (BRK, &[above - PAGE], first + 7 * 4096),
        (BRK, &[start], first),
    ]);
    assert_eq!(linux.access(start), "");
}

#[test]
fn a_terabyte_costs_nothing_or_is_refused() {
    let mut linux = Linux::new();
    let name = linux.text(b"");
    let before = linux.space.pages_in_use();
    assert_eq!(
        linux.call(MMAP, &[0, TERABYTE, RW, MEMORY, NO_FILE]),
        ENOMEM
    );
    let first = linux.call(BRK, &[0]);
    assert_eq!(linux.call(BRK, &[first.cast_unsigned() + TERABYTE]), first);
    // Memory that is not promised, that cannot be written, or that is a file.
    for (protection, flags) in [(RW, MEMORY | NO_RESERVE), (NONE, MEMORY), (R, MEMORY)] {
        let result = linux.call(MMAP, &[0, TERABYTE, protection, flags, NO_FILE]);
        assert!(result > 0, "{result}");
        let address = result.cast_unsigned();
        if protection != RW {
            assert_eq!(linux.call(MPROTECT, &[address, TERABYTE, RW]), ENOMEM);
            assert_eq!(linux.call(MPROTECT, &[address, PAGE, RW]), 0);
        }
    }
    assert_eq!(linux.call(MEMFD, &[name, 0]), 3);
    assert_eq!(linux.call(FTRUNCATE, &[3, TERABYTE]), 0);
    assert!(linux.call(MMAP, &[0, TERABYTE, RW, SHARED, 3]) > 0);
    assert_eq!(linux.space.pages_in_use(), before);
}

#[test]
fn the_limits_of_the_emulator_end_the_program() {
    let few = Limits {
        mappings: 20,
        ..LIMITS
    };
    let mut linux = Linux::start(&[], few).expect("it starts");
    let end = (0..1000)
        .map(|index| {
            let address = A + 2 * index * PAGE;
            linux.try_call(MMAP, &[address, PAGE, R, MEMORY | FIXED, NO_FILE])
        })
        .find_map(Result::err);
    assert_eq!(end, Some(End::Memory(Limit::Mappings)));
    // One more would be needed to divide one.
    let end = linux.try_call(MPROTECT, &[SCRATCH + PAGE, PAGE, R]);
    assert_eq!(end, Err(End::Memory(Limit::Mappings)));
    let end = linux.try_call(MUNMAP, &[SCRATCH + PAGE, PAGE]);
    assert_eq!(end, Err(End::Memory(Limit::Mappings)));
    let end = linux.try_call(BRK, &[0x40_2000]);
    assert_eq!(end, Err(End::Memory(Limit::Mappings)));

    let few = Limits {
        objects: 2,
        ..LIMITS
    };
    let mut linux = Linux::start(&[], few).expect("it starts");
    let shared = [0, PAGE, RW, SHARED | ANONYMOUS, NO_FILE];
    assert!(linux.call(MMAP, &shared) > 0);
    let end = linux.try_call(MMAP, &shared);
    assert_eq!(end, Err(End::Memory(Limit::Objects)));
}
