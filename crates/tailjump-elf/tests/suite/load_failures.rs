/*
 * @file load_failures.rs
 * @brief Files that the kernel accepts and then kills while mapping.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Files that the kernel accepts and then kills while mapping.

use tailjump_elf::{LoadFailure, LoadLimits, Segment};

use crate::build::{BASE, Image, PAGE, R, RW, RX, TASK, accept, load};

/// @brief A fixed-address file with one segment and an entry point of zero.
///
/// @param segment The segment.
///
/// @return The image.
fn single(segment: Segment) -> Image {
    let mut image = Image::new(vec![segment]);
    image.header.e_entry = 0;
    image
}

/// @brief The same as `ET_DYN`, without an interpreter.
///
/// @param segment The segment.
///
/// @return The image.
fn single_dynamic(segment: Segment) -> Image {
    let mut image = single(segment);
    image.header.e_type = 3;
    image
}

/// @brief A segment that has memory and no file contents.
///
/// @param address Virtual address.
///
/// @param size Size in memory.
///
/// @return The program header.
fn zeroes(address: u64, size: u64) -> Segment {
    Segment {
        p_filesz: 0,
        ..load(0, address, size, RW)
    }
}

#[test]
fn well_formed_programs_load() {
    assert_eq!(Image::program().load(), Ok(()));
    assert_eq!(Image::program().into_dynamic().load(), Ok(()));
    assert_eq!(Image::with_interpreter(b"/lib/ld.so\0").load(), Ok(()));
    assert_eq!(
        Image::with_interpreter(b"/lib/ld.so\0")
            .into_dynamic()
            .load(),
        Ok(())
    );
}

#[test]
fn misaligned() {
    let (address, size) = (BASE + 0x123, 0x10);
    assert_eq!(single(load(0x123, address, size, R)).load(), Ok(()));
    assert_eq!(single(load(0x1123, address, size, R)).load(), Ok(()));
    for offset in [0, 0x122, 0x124, 0x1122] {
        let failure = Err(LoadFailure::Misaligned {
            segment: 0,
            offset,
            address,
        });
        assert_eq!(single(load(offset, address, size, R)).load(), failure);
        assert_eq!(
            single_dynamic(load(offset, address, size, R)).load(),
            failure
        );
    }
}

#[test]
fn the_offset_does_not_matter_without_file_contents() {
    let segment = Segment {
        p_offset: u64::MAX,
        ..zeroes(BASE, PAGE)
    };
    assert_eq!(single(segment).load(), Ok(()));
}

#[test]
fn offset_too_large() {
    // The largest offset whose page still ends at a valid file position.
    let last = i64::MAX.unsigned_abs() - (2 * PAGE - 1);
    assert_eq!(single(load(last, BASE, 1, R)).load(), Ok(()));
    for offset in [last + PAGE, 1 << 63, u64::MAX - (PAGE - 1)] {
        let failure = Err(LoadFailure::OffsetTooLarge { segment: 0, offset });
        assert_eq!(single(load(offset, BASE, 1, R)).load(), failure);
        assert_eq!(single_dynamic(load(offset, 0, 1, R)).load(), failure);
    }
}

#[test]
fn address_above_task_size() {
    assert_eq!(single(load(0, TASK - PAGE, 1, R)).load(), Ok(()));
    let below = Segment {
        p_offset: PAGE - 1,
        ..load(0, TASK - 1, 1, R)
    };
    assert_eq!(single(below).load(), Ok(()));
    for address in [TASK, 1 << 63, u64::MAX - (PAGE - 1)] {
        let failure = Err(LoadFailure::AddressAboveTaskSize {
            segment: 0,
            address,
        });
        assert_eq!(single(load(0, address, 1, R)).load(), failure);
        assert_eq!(single(zeroes(address, 1)).load(), failure);
        assert_eq!(single(load(0, address, 0, R)).load(), failure);
        // The bias does not help: the kernel compares p_vaddr as it is.
        assert_eq!(single_dynamic(load(0, address, 1, R)).load(), failure);
    }
}

#[test]
fn end_above_task_size() {
    let address = TASK - PAGE;
    assert_eq!(single(zeroes(address, PAGE)).load(), Ok(()));
    let end_above = |address, size| {
        Err(LoadFailure::EndAboveTaskSize {
            segment: 0,
            address,
            size,
        })
    };
    for size in [PAGE + 1, TASK, TASK + 1, u64::MAX] {
        assert_eq!(
            single(zeroes(address, size)).load(),
            end_above(address, size)
        );
    }
    // The file part fits and the zeroed part does not.
    let tail = Segment {
        p_memsz: PAGE + 1,
        ..load(0, address, 1, R)
    };
    assert_eq!(single(tail).load(), end_above(address, PAGE + 1));
    // The file part alone does not fit, which the kernel finds before it
    // compares the two sizes.
    let head = Segment {
        p_memsz: 1,
        ..load(0, address, PAGE + 1, R)
    };
    assert_eq!(single(head).load(), end_above(address, PAGE + 1));
    // The span of an ET_DYN file may fit when the declared range does not.
    let moved = Segment {
        p_memsz: PAGE + 1,
        ..load(0, address, 1, R)
    };
    assert_eq!(single_dynamic(moved).load(), end_above(address, PAGE + 1));
}

#[test]
fn file_size_above_memory_size() {
    for (file_size, memory_size) in [(2, 1), (1, 0), (0x201, 0x200)] {
        let segment = Segment {
            p_memsz: memory_size,
            ..load(0, BASE, file_size, R)
        };
        let failure = LoadFailure::FileSizeAboveMemorySize {
            segment: 0,
            file_size,
            memory_size,
        };
        assert_eq!(single(segment).load(), Err(failure));
    }
    assert_eq!(single(load(0, BASE, 1, R)).load(), Ok(()));
}

#[test]
fn a_file_size_that_wraps_maps_nothing_and_still_fails() {
    // p_filesz plus the position in the page is 2^64, so elf_map() has nothing
    // to map and never looks at p_offset.
    let segment = Segment {
        p_filesz: u64::MAX,
        p_memsz: 1,
        ..load(0, BASE + 1, 0, R)
    };
    let failure = LoadFailure::FileSizeAboveMemorySize {
        segment: 0,
        file_size: u64::MAX,
        memory_size: 1,
    };
    assert_eq!(single(segment).load(), Err(failure));
}

#[test]
fn below_minimum_address() {
    assert_eq!(single(load(0, 0x1_0000, 1, R)).load(), Ok(()));
    for (address, segment) in [
        (0, load(0, 0, 1, R)),
        (0xffff, load(0xfff, 0xffff, 1, R)),
        (0xf000, zeroes(0xf000, 1)),
    ] {
        let failure = Err(LoadFailure::BelowMinimumAddress {
            segment: 0,
            address,
        });
        assert_eq!(single(segment).load(), failure);
        // A process with CAP_SYS_RAWIO can map it.
        let file = single(segment).bytes();
        let privileged = LoadLimits {
            minimum_address: 0,
            ..LoadLimits::default()
        };
        assert_eq!(accept(&file).load_check(&privileged), Ok(()));
    }
    // An empty segment maps nothing, so its address is harmless, also in the
    // middle of a page.
    assert_eq!(single(load(0, 0, 0, R)).load(), Ok(()));
    assert_eq!(single(load(0x123, 0x123, 0, R)).load(), Ok(()));
}

#[test]
fn memory_without_contents_starts_at_its_first_page() {
    // The first page has nothing of the file, so it is made of zeros too. Without
    // it these would map nothing, and the second one only a page that is allowed.
    for size in [0x10, 0x1000] {
        let failure = LoadFailure::BelowMinimumAddress {
            segment: 0,
            address: 0xf123,
        };
        assert_eq!(single(zeroes(0xf123, size)).load(), Err(failure));
    }
}

#[test]
fn empty_image() {
    let empty = load(0, 0x1000, 0, R);
    assert_eq!(single_dynamic(empty).load(), Err(LoadFailure::EmptyImage));
    // The span is measured from the start of the page, so this one is 1 byte.
    assert_eq!(single_dynamic(load(1, 0x1001, 0, R)).load(), {
        // It is not empty, and the kernel has nothing to map: the base stays at
        // 0 and the first page is computed just below it.
        Err(LoadFailure::AddressAboveTaskSize {
            segment: 0,
            address: 1_u64.wrapping_sub(PAGE),
        })
    });
    assert_eq!(single(empty).load(), Ok(()));
}

#[test]
fn image_too_large() {
    let far = |address| {
        let mut image = single_dynamic(load(0, 0, 1, R));
        image.push(load(0, address, 1, R));
        image.load()
    };
    // The kernel reserves the span with the first segment, so it fails there and
    // not at the second one, whose address is wrong.
    assert_eq!(
        far(TASK),
        Err(LoadFailure::ImageTooLarge { size: TASK + 1 })
    );
    // The kernel chooses where this image goes and never looks below the
    // minimum address, so that part of the address space is not room.
    let minimum = LoadLimits::default().minimum_address;
    assert_eq!(
        far(TASK - minimum),
        Err(LoadFailure::ImageTooLarge {
            size: TASK - minimum + 1
        })
    );
    assert_eq!(far(TASK - minimum - PAGE), Ok(()));
    // A span within a page of 2^64 wraps to an empty mapping, which also fails.
    assert_eq!(
        far(u64::MAX - (PAGE - 1)),
        Err(LoadFailure::ImageTooLarge {
            size: u64::MAX - (PAGE - 2)
        })
    );
}

#[test]
fn zero_fill_outside_file() {
    // The file ends exactly at 0x2000, where the last page of contents starts.
    let writable = Segment {
        p_memsz: 0x3000,
        ..load(0x1000, BASE, 0x1010, RW)
    };
    assert_eq!(
        single(writable).load(),
        Err(LoadFailure::ZeroFillOutsideFile {
            segment: 0,
            offset: 0x2010,
            file_size: 0x2000
        })
    );
    // One byte in that page is enough for the kernel to clear the rest.
    assert_eq!(
        Image {
            size: 0x2001,
            ..single(writable)
        }
        .load(),
        Ok(())
    );
    // Nothing to clear if the contents end with the page, if nothing follows
    // them, or if the kernel ignores the error.
    for harmless in [
        Segment {
            p_filesz: 0x2000,
            ..writable
        },
        Segment {
            p_memsz: 0x1010,
            ..writable
        },
        Segment {
            p_flags: RX,
            ..writable
        },
    ] {
        assert_eq!(single(harmless).load(), Ok(()));
    }
}

#[test]
fn entry_above_task_size() {
    let entry_at = |mut image: Image, entry| {
        image.header.e_entry = entry;
        image.load()
    };
    let failure = |entry| Err(LoadFailure::EntryAboveTaskSize { entry });
    assert_eq!(entry_at(Image::program(), TASK - 1), Ok(()));
    assert_eq!(entry_at(Image::program(), TASK), failure(TASK));
    assert_eq!(entry_at(Image::program(), u64::MAX), failure(u64::MAX));
    // With an interpreter the kernel does not look at it.
    assert_eq!(
        entry_at(Image::with_interpreter(b"/lib/ld.so\0"), u64::MAX),
        Ok(())
    );
}

#[test]
fn entry_of_a_dynamic_file_is_judged_after_relocation() {
    let entry_at = |entry| {
        let mut image = Image::program().into_dynamic();
        image.header.e_entry = entry;
        image.load()
    };
    let failure = |entry| Err(LoadFailure::EntryAboveTaskSize { entry });
    // The lowest base is 0x10000, so this is where every base goes too far.
    assert_eq!(entry_at(TASK - 0x1_0000 - 1), Ok(()));
    assert_eq!(entry_at(TASK - 0x1_0000), failure(TASK - 0x1_0000));
    assert_eq!(entry_at(1 << 63), failure(1 << 63));
    // A "negative" entry point wraps to an address just below the image.
    assert_eq!(entry_at(u64::MAX - 0xfff), Ok(()));
    let lowest = 0_u64.wrapping_sub(TASK - PAGE);
    assert_eq!(entry_at(lowest), Ok(()));
    assert_eq!(entry_at(lowest - 1), failure(lowest - 1));
}

#[test]
fn an_alignment_above_the_task_size_moves_the_image_to_zero() {
    let aligned = |alignment| {
        let mut image = Image::program().into_dynamic();
        image.segments[1].p_align = alignment;
        image.load()
    };
    assert_eq!(aligned(1 << 46), Ok(()));
    let failure = Err(LoadFailure::BelowMinimumAddress {
        segment: 0,
        address: 0,
    });
    assert_eq!(aligned(1 << 47), failure);
    assert_eq!(aligned(1 << 63), failure);
    // Not a power of two, so the kernel skips it.
    assert_eq!(aligned((1 << 47) + 1), Ok(()));
    // The limit itself is not above the limit.
    let mut image = Image::program().into_dynamic();
    image.segments[1].p_align = 1 << 46;
    let limits = LoadLimits {
        map_window: 1 << 46,
        ..LoadLimits::default()
    };
    assert_eq!(accept(&image.bytes()).load_check(&limits), Ok(()));
    // A fixed-address file does not use p_align at all.
    let mut fixed = Image::program();
    fixed.segments[1].p_align = 1 << 63;
    assert_eq!(fixed.load(), Ok(()));
}

#[test]
fn an_empty_first_segment_fixes_a_dynamic_file_at_its_addresses() {
    // Nothing is mapped for the first segment, so the bias stays at zero and the
    // next one is mapped at p_vaddr, as in an ET_EXEC file.
    let with_second_at = |address| {
        let mut image = single_dynamic(load(0, 0, 0, R));
        image.push(load(0, address, 1, RX));
        image.load()
    };
    assert_eq!(with_second_at(BASE), Ok(()));
    assert_eq!(
        with_second_at(0x1000),
        Err(LoadFailure::BelowMinimumAddress {
            segment: 1,
            address: 0x1000
        })
    );
}

#[test]
fn the_first_failure_in_table_order_is_reported() {
    let mut image = single(load(1, BASE, 1, R));
    image.push(load(0, TASK, 1, R));
    image.header.e_entry = TASK;
    assert!(matches!(
        image.load(),
        Err(LoadFailure::Misaligned { segment: 0, .. })
    ));
    image.segments[0].p_offset = 0;
    assert!(matches!(
        image.load(),
        Err(LoadFailure::AddressAboveTaskSize { segment: 1, .. })
    ));
    image.segments[1].p_vaddr = BASE + PAGE;
    assert!(matches!(
        image.load(),
        Err(LoadFailure::EntryAboveTaskSize { .. })
    ));
}

#[test]
fn absurd_limits_do_not_panic() {
    for value in [0, 1, 3, u64::MAX] {
        let limits = LoadLimits {
            page_size: value,
            task_size: value,
            map_window: value,
            minimum_address: value,
        };
        for image in [Image::program(), Image::program().into_dynamic()] {
            let _ = accept(&image.bytes()).load_check(&limits);
        }
    }
}

/// @brief Limits with five-level page tables: a larger task size, the same
/// window for the addresses that the kernel chooses.
///
/// @return The limits.
fn five_levels() -> LoadLimits {
    LoadLimits {
        task_size: (1 << 56) - 4096,
        ..LoadLimits::default()
    }
}

/// @brief Checks the loading of an image with five-level page tables.
///
/// @param image The file.
///
/// @return What `load_check` answers.
///
/// @retval `Err` The predicted failure.
fn load_with_five_levels(image: &Image) -> Result<(), LoadFailure> {
    accept(&image.bytes()).load_check(&five_levels())
}

/// @brief A position-independent file with two segments.
///
/// @param first Address of the first one in the table.
///
/// @param second Address of the other.
///
/// @param alignment `p_align` of both.
///
/// @return The image.
fn dynamic_pair(first: u64, second: u64, alignment: u64) -> Image {
    let segment = |address| Segment {
        p_align: alignment,
        ..load(0, address, 0x81, RX)
    };
    let mut image = single_dynamic(segment(first));
    image.push(segment(second));
    image
}

#[test]
fn five_levels_a_chosen_image_has_to_fit_in_the_window() {
    let size = 0x7fff_ffff_f001;
    let image = single_dynamic(Segment {
        p_memsz: size,
        ..load(0, 0, 0x81, R)
    });
    assert_eq!(
        load_with_five_levels(&image),
        Err(LoadFailure::ImageTooLarge { size })
    );
    assert_eq!(
        load_with_five_levels(&dynamic_pair(1 << 54, 0x20_0000, PAGE)),
        Err(LoadFailure::ImageTooLarge {
            size: (1 << 54) + 0x81 - 0x20_0000
        })
    );
}

#[test]
fn five_levels_the_base_of_an_aligned_image_is_in_the_window() {
    let mut image = single_dynamic(load(0, 1 << 47, 0x81, RX));
    image.header.e_entry = 0x78;
    assert_eq!(
        load_with_five_levels(&image),
        Err(LoadFailure::EntryAboveTaskSize { entry: 0x78 })
    );
}

#[test]
fn five_levels_an_alignment_above_the_window_moves_the_image_to_zero() {
    assert_eq!(
        load_with_five_levels(&dynamic_pair(0, 0x20_0000, 1 << 47)),
        Err(LoadFailure::BelowMinimumAddress {
            segment: 0,
            address: 0
        })
    );
}

#[test]
fn five_levels_an_address_within_the_page_lets_the_kernel_use_all_of_the_space() {
    // The hint of the first mapping is then the last page of the 64-bit space.
    let mut image = single_dynamic(load(0x78, (1 << 47) + 0x78, 0x81, RX));
    image.header.e_entry = 0x78;
    assert_eq!(load_with_five_levels(&image), Ok(()));
    let large = single_dynamic(Segment {
        p_memsz: 1 << 50,
        ..load(0x78, 0x78, 0x81, R)
    });
    assert_eq!(load_with_five_levels(&large), Ok(()));
    // An alignment above a page makes the kernel look for the base without the
    // hint, so the window applies again.
    let mut aligned = large;
    aligned.segments[0].p_align = 2 * PAGE;
    assert!(matches!(
        load_with_five_levels(&aligned),
        Err(LoadFailure::ImageTooLarge { .. })
    ));
}

#[test]
fn five_levels_an_image_with_interpreter_may_end_above_the_window() {
    let mut image = Image::with_interpreter(b"/lib/ld.so\0").into_dynamic();
    image.segments[1].p_memsz = 1 << 50;
    assert_eq!(load_with_five_levels(&image), Ok(()));
}

#[test]
fn five_levels_fixed_addresses_above_the_window_are_valid() {
    let image = single(load(0, 1 << 47, 0x81, R));
    assert_eq!(load_with_five_levels(&image), Ok(()));
    assert_eq!(
        image.load(),
        Err(LoadFailure::AddressAboveTaskSize {
            segment: 0,
            address: 1 << 47
        })
    );
}
