/*
 * @file coverage.rs
 * @brief Which module each block is in.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief Which module each block is in.

use tailjump_trace::Coverage;

use crate::drcov::parse;

/// @brief The coverage of a program at 0x400000 with two pages.
///
/// @return The coverage.
fn program() -> Coverage {
    let mut coverage = Coverage::default();
    coverage.program(b"/home/user/program", 0x40_0000..0x40_2000, 0x40_1000);
    coverage
}

/// @brief The distances and sizes of the blocks of a module.
///
/// @param coverage The coverage.
///
/// @param name Name of the module.
///
/// @return The blocks in order.
fn blocks(coverage: &Coverage, name: &str) -> Vec<(u64, u64)> {
    let modules = parse(&coverage.to_drcov());
    let Some(module) = modules.get(name) else {
        panic!("{name} is not one of {:?}", modules.keys());
    };
    module.blocks.clone()
}

#[test]
fn the_file_is_the_one_that_dynamorio_would_write() {
    let mut coverage = program();
    assert!(coverage.add(0x40_1000, 0x10));
    assert!(coverage.add(0x40_1234, 1));
    let expected = b"DRCOV VERSION: 2\n\
        DRCOV FLAVOR: drcov-64\n\
        Module Table: version 2, count 1\n\
        Columns: id, base, end, entry, path\n\
        \x20 0, 0x0000000000400000, 0x0000000000402000, 0x0000000000401000, /home/user/program\n\
        BB Table: 2 bbs\n\
        \x00\x10\x00\x00\x10\x00\x00\x00\
        \x34\x12\x00\x00\x01\x00\x00\x00";
    let file = coverage.to_drcov();
    assert_eq!(
        file.escape_ascii().to_string(),
        expected.escape_ascii().to_string()
    );
}

#[test]
fn a_block_is_there_once() {
    let mut coverage = program();
    for _ in 0..3 {
        // They have the same place among the last ones.
        let first = coverage.add(0x40_1000, 5);
        let second = coverage.add(0x40_1001, 4);
        assert_eq!(first, second);
    }
    assert_eq!(coverage.blocks().count(), 2);
    // The same address with another size is another one.
    assert!(coverage.add(0x40_1000, 6));
    assert_eq!(
        blocks(&coverage, "program"),
        [(0x1000, 5), (0x1001, 4), (0x1000, 6)]
    );
}

#[test]
fn memory_that_was_asked_for_is_a_module_from_its_start() {
    let mut coverage = program();
    // A stub reserves room, puts segments in it, and one more after it.
    coverage.map(0x7f00_0000..0x7f00_8000, false);
    coverage.map(0x7f00_1000..0x7f00_2000, true);
    coverage.map(0x7f00_8000..0x7f00_9000, true);
    assert!(coverage.add(0x7f00_1010, 4));
    assert!(coverage.add(0x7f00_8010, 4));
    assert_eq!(
        blocks(&coverage, "mapped-7f000000"),
        [(0x1010, 4), (0x8010, 4)]
    );
    // What comes next by chance is another one, on both sides.
    coverage.map(0x7f00_9000..0x7f00_a000, false);
    coverage.map(0x7eff_f000..0x7f00_0000, false);
    assert!(coverage.add(0x7f00_9000, 1));
    assert!(coverage.add(0x7eff_f000, 1));
    assert_eq!(blocks(&coverage, "mapped-7f009000"), [(0, 1)]);
    assert_eq!(blocks(&coverage, "mapped-7efff000"), [(0, 1)]);
    assert_eq!(blocks(&coverage, "mapped-7f000000").len(), 2);
}

#[test]
fn an_address_that_is_mapped_again_is_in_another_module() {
    let mut coverage = program();
    let range = 0x7f00_0000..0x7f00_1000;
    for expected in 1..=3 {
        coverage.map(range.clone(), false);
        assert!(coverage.add(range.start, 4), "{expected}");
        coverage.unmap(range.clone());
        assert_eq!(coverage.modules().len(), expected + 1);
    }
    assert_eq!(blocks(&coverage, "mapped-7f000000"), [(0, 4)]);
    assert_eq!(blocks(&coverage, "mapped-7f000000-3"), [(0, 4)]);
}

#[test]
fn a_hole_does_not_move_what_is_around_it() {
    let mut coverage = program();
    coverage.map(0x7f00_0000..0x7f00_9000, false);
    coverage.unmap(0x7f00_3000..0x7f00_6000);
    assert!(coverage.add(0x7f00_2000, 4));
    assert!(coverage.add(0x7f00_7000, 4));
    // Nothing is mapped there.
    assert!(!coverage.add(0x7f00_4000, 4));
    assert_eq!(coverage.dropped(), 1);
    assert_eq!(
        blocks(&coverage, "mapped-7f000000"),
        [(0x2000, 4), (0x7000, 4)]
    );
}

#[test]
fn what_does_not_fit_in_the_file_is_divided() {
    let mut coverage = program();
    // A block of more than 32 KiB, and memory of more than 2 GiB.
    let start = 0x10_0000_0000;
    coverage.map(start..start + 0x1_4000_0000, false);
    assert!(coverage.add(start, 0x1_0000));
    assert!(coverage.add(start + 0x7fff_fffe, 4));
    let sizes = blocks(&coverage, "mapped-1000000000");
    assert_eq!(
        sizes,
        [(0, 0x7fff), (0x7fff, 0x7fff), (0xfffe, 2), (0x7fff_fffe, 2)]
    );
    assert_eq!(blocks(&coverage, "mapped-1000000000-1080000000"), [(0, 2)]);
}

#[test]
fn a_path_does_not_break_the_table() {
    let mut coverage = Coverage::default();
    let path = b"/tmp/a, b\nBB Table: 9 bbs\n\x1b[31m\xff";
    coverage.program(path, 0x1000..0x2000, 0x1000);
    let modules = parse(&coverage.to_drcov());
    let names: Vec<_> = modules.keys().collect();
    assert_eq!(names, ["a_ b_BB Table: 9 bbs__[31m_"]);
}

#[test]
fn a_rebuilt_file_has_the_blocks_that_are_inside() {
    let mut coverage = program();
    coverage.map(0x7f00_0000..0x7f00_8000, false);
    coverage.add(0x40_1000, 4);
    coverage.add(0x7f00_1000, 4);
    coverage.add(0x7f00_4000, 4);
    coverage.add(0x7f00_1ffe, 4);
    let parts = [0x7f00_1000..0x7f00_2000, 0x7f00_3000..0x7f00_5000];
    coverage.add_view(b"unpacked.elf", &parts, 0x7f00_1000);
    assert_eq!(blocks(&coverage, "unpacked.elf"), [(0, 4), (0x3000, 4)]);
    assert_eq!(blocks(&coverage, "mapped-7f000000").len(), 3);
    // The name of the program is taken.
    coverage.add_view(b"out/program", &parts, 0);
    assert_eq!(blocks(&coverage, "program-rebuilt").len(), 2);
    assert_eq!(blocks(&coverage, "program"), [(0x1000, 4)]);
}

#[test]
fn there_are_not_more_blocks_or_modules_than_the_limit() {
    let mut coverage = Coverage::default();
    coverage.program(b"program", 0..1 << 30, 0);
    for address in 0..(1 << 20) + 5 {
        coverage.add(address, 1);
    }
    assert_eq!(coverage.blocks().count(), 1 << 20);
    assert_eq!(coverage.dropped(), 5);

    let mut coverage = program();
    for index in 1..5000_u64 {
        let start = index << 32;
        coverage.map(start..start + 0x1000, false);
        coverage.add(start, 1);
    }
    assert_eq!(coverage.modules().len(), 4096);
    assert_eq!(coverage.dropped(), 4999 - 4095);
    parse(&coverage.to_drcov());
}

#[test]
fn a_module_grows_with_its_region_after_its_code_was_executed() {
    let mut coverage = program();
    coverage.map(0x7f00_0000..0x7f00_1000, false);
    assert!(coverage.add(0x7f00_0010, 4));
    let end = |coverage: &Coverage| coverage.modules()[1].end;
    assert_eq!(end(&coverage), 0x7f00_1000);
    coverage.map(0x7f00_1000..0x7f00_3000, true);
    assert_eq!(end(&coverage), 0x7f00_3000);
    // A block that crosses the old end is one, in one module.
    assert!(coverage.add(0x7f00_0ffe, 4));
    assert_eq!(coverage.modules().len(), 2);
    assert_eq!(
        blocks(&coverage, "mapped-7f000000"),
        [(0x10, 4), (0xffe, 4)]
    );
    // A module ends where a distance does not fit in the file.
    coverage.map(0x7f00_3000..0x10_0000_0000, true);
    assert_eq!(end(&coverage), 0x7f00_0000 + (1 << 31));
}

#[test]
fn an_address_that_the_program_chose_far_from_all_is_a_module() {
    let mut coverage = program();
    // Below everything that there is, and after a hole.
    coverage.map(0x1_0000..0x1_1000, true);
    coverage.map(0x40_3000..0x40_4000, true);
    assert!(coverage.add(0x1_0000, 1));
    assert!(coverage.add(0x40_3000, 1));
    assert_eq!(blocks(&coverage, "mapped-10000"), [(0, 1)]);
    assert_eq!(blocks(&coverage, "mapped-403000"), [(0, 1)]);
}

#[test]
fn a_view_of_nothing_is_not_a_module() {
    let mut coverage = program();
    coverage.add(0x40_1000, 4);
    let before = coverage.to_drcov();
    coverage.add_view(b"unpacked", &[], 0);
    assert_eq!(coverage.to_drcov(), before);
}
