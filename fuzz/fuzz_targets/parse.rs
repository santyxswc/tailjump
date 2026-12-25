/*
 * @file parse.rs
 * @brief Fuzzes parse and load_check with arbitrary files.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Fuzzes `parse` and `load_check` with arbitrary files.

#![no_main]

use libfuzzer_sys::fuzz_target;
use tailjump_elf::{Elf, LoadLimits, Segment, SegmentKind, parse};
use tailjump_fuzz::{check_refusal, check_text, kernel_header};

/// @brief Asserts what `load_check` promises under some limits.
///
/// @param elf A parsed file.
///
/// @param limits The address space.
///
/// @return Whether no failure is predicted.
fn check_load(elf: &Elf<'_>, limits: &LoadLimits) -> bool {
    let result = elf.load_check(limits);
    assert_eq!(result, elf.load_check(limits));
    if let Err(failure) = &result {
        check_text(failure);
        return false;
    }
    // The conditions that hold for every file that the kernel maps.
    for segment in elf.segments() {
        if segment.kind() == SegmentKind::Load {
            assert!(segment.p_vaddr < limits.task_size);
            assert!(segment.p_filesz <= segment.p_memsz);
            assert!(
                segment
                    .p_vaddr
                    .checked_add(segment.p_memsz)
                    .is_some_and(|end| end <= limits.task_size)
            );
            assert!(
                segment.p_filesz == 0
                    || segment.p_offset % limits.page_size == segment.p_vaddr % limits.page_size
            );
        }
    }
    true
}

fuzz_target!(|data: &[u8]| {
    let result = parse(data);
    // A copy at another address, so that the answer depends on the bytes only.
    let copy = data.to_vec();
    assert_eq!(result, parse(&copy));

    let elf = match result {
        Ok(elf) => elf,
        Err(refusal) => {
            check_text(&refusal);
            check_refusal(data, &refusal);
            return;
        }
    };

    let header = elf.header();
    assert_eq!(header.to_bytes(), kernel_header(data));
    let count = elf.segments().len();
    assert_eq!(count, usize::from(header.e_phnum));
    assert!((1..=1170).contains(&count));
    let table = usize::try_from(header.e_phoff).expect("the table is in the file");
    for (index, segment) in elf.segments().iter().enumerate() {
        let at = table + index * Segment::SIZE;
        assert_eq!(data[at..at + Segment::SIZE], segment.to_bytes());
    }

    let first_interpreter = elf
        .segments()
        .iter()
        .find(|segment| segment.kind() == SegmentKind::Interp);
    assert_eq!(elf.interpreter().is_some(), first_interpreter.is_some());
    if let (Some(path), Some(segment)) = (elf.interpreter(), first_interpreter) {
        assert!(path.len() <= 4095);
        assert!(!path.contains(&0));
        let start = usize::try_from(segment.p_offset).expect("the path is in the file");
        assert_eq!(data[start..start + path.len()], *path);
        assert_eq!(data[start + path.len()], 0);
    }

    // At most five per program header, and fewer than twenty for the file.
    assert!(elf.anomalies().len() < 20 + 5 * count);
    for anomaly in elf.anomalies() {
        check_text(anomaly);
    }

    let default = LoadLimits::default();
    let privileged = LoadLimits {
        minimum_address: 0,
        ..default
    };
    let five_level = LoadLimits {
        task_size: (1 << 56) - 4096,
        ..default
    };
    let unprivileged_loads = check_load(&elf, &default);
    let privileged_loads = check_load(&elf, &privileged);
    check_load(&elf, &five_level);
    // Being allowed to map lower addresses never makes a load fail.
    assert!(!unprivileged_loads || privileged_loads);
});
