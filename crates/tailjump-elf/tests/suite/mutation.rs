/*
 * @file mutation.rs
 * @brief Mutated files never panic and always give a consistent result.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Mutated files never panic and always give a consistent result.

use std::collections::BTreeMap;

use tailjump_elf::{Header, LoadLimits, Segment, SegmentKind, parse};

use crate::build::{Image, PAGE, TASK};
use crate::random::Random;

/// @brief Number of seeded mutations.
const MUTATIONS: usize = 20_000;

/// @brief Offset and size of every field of the file header.
const HEADER_FIELDS: [(usize, usize); 14] = [
    (0, 4),
    (4, 1),
    (16, 2),
    (18, 2),
    (20, 4),
    (24, 8),
    (32, 8),
    (40, 8),
    (52, 2),
    (54, 2),
    (56, 2),
    (58, 2),
    (60, 2),
    (62, 2),
];

/// @brief Offset and size of every field of a program header.
const SEGMENT_FIELDS: [(usize, usize); 8] = [
    (0, 4),
    (4, 4),
    (8, 8),
    (16, 8),
    (24, 8),
    (32, 8),
    (40, 8),
    (48, 8),
];

/// @brief Values at which some check changes its answer.
const BOUNDARIES: [u64; 31] = [
    0,
    1,
    2,
    3,
    4,
    55,
    56,
    57,
    62,
    64,
    1170,
    1171,
    PAGE - 1,
    PAGE,
    PAGE + 1,
    0xffff,
    0x1_0000,
    0x1_0001,
    0x40_0000,
    0x40_1000,
    TASK - PAGE,
    TASK - 1,
    TASK,
    TASK + 1,
    1 << 47,
    i64::MAX.unsigned_abs(),
    1 << 63,
    u64::MAX - PAGE,
    u64::MAX - PAGE + 1,
    u64::MAX - 1,
    u64::MAX,
];

/// @brief How often each result was seen.
#[derive(Default)]
struct Tally {
    /// @brief Files that parse and load.
    loads: usize,
    /// @brief Refusals by variant.
    refusals: BTreeMap<String, usize>,
    /// @brief Load failures by variant.
    failures: BTreeMap<String, usize>,
    /// @brief Anomalies by variant.
    anomalies: BTreeMap<String, usize>,
}

/// @brief Name of an enum variant, from its `Debug` form.
///
/// @param value The enum.
///
/// @return The name, without the fields.
fn variant(value: &impl std::fmt::Debug) -> String {
    format!("{value:?}")
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect()
}

impl Tally {
    /// @brief Parses one file, checks what must always hold and counts.
    ///
    /// @param file Contents of the file.
    fn observe(&mut self, file: &[u8]) {
        let elf = match parse(file) {
            Ok(elf) => elf,
            Err(refusal) => {
                assert_ne!(refusal.to_string(), "");
                *self.refusals.entry(variant(&refusal)).or_default() += 1;
                return;
            }
        };

        let header = elf.header();
        assert_eq!(header.magic(), Header::MAGIC);
        assert!(matches!(header.e_type, Header::ET_EXEC | Header::ET_DYN));
        assert_eq!(header.e_machine, Header::EM_X86_64);
        assert_eq!(elf.segments().len(), usize::from(header.e_phnum));
        assert!((1..=1170).contains(&elf.segments().len()));
        let start = usize::try_from(header.e_phoff).expect("the table is in the file");
        for (index, segment) in elf.segments().iter().enumerate() {
            let at = start + index * Segment::SIZE;
            assert_eq!(file[at..at + Segment::SIZE], segment.to_bytes());
        }
        let has_interpreter = elf
            .segments()
            .iter()
            .any(|s| s.kind() == SegmentKind::Interp);
        assert_eq!(elf.interpreter().is_some(), has_interpreter);
        assert!(
            elf.interpreter()
                .is_none_or(|path| path.len() < 4096 && !path.contains(&0))
        );
        // At most five per program header, and fewer than twenty for the file.
        assert!(elf.anomalies().len() < 20 + 5 * elf.segments().len());
        for anomaly in elf.anomalies() {
            assert_ne!(anomaly.to_string(), "");
            *self.anomalies.entry(variant(anomaly)).or_default() += 1;
        }

        match elf.load_check(&LoadLimits::default()) {
            Ok(()) => {
                self.loads += 1;
                // The conditions that hold for every file the kernel maps.
                for s in elf
                    .segments()
                    .iter()
                    .filter(|s| s.kind() == SegmentKind::Load)
                {
                    assert!(s.p_vaddr < TASK && s.p_filesz <= s.p_memsz);
                    assert!(
                        s.p_vaddr
                            .checked_add(s.p_memsz)
                            .is_some_and(|end| end <= TASK)
                    );
                    assert!(s.p_filesz == 0 || s.p_offset % PAGE == s.p_vaddr % PAGE);
                }
            }
            Err(failure) => {
                assert_ne!(failure.to_string(), "");
                *self.failures.entry(variant(&failure)).or_default() += 1;
            }
        }
    }
}

/// @brief Writes the low bytes of a value, if the place is in the file.
///
/// @param file Contents of the file.
///
/// @param place Offset and size of the field.
///
/// @param value The value, stored as little-endian.
fn write(file: &mut [u8], (at, size): (usize, usize), value: u64) {
    if let Some(slot) = file.get_mut(at..at + size) {
        slot.copy_from_slice(&value.to_le_bytes()[..size]);
    }
}

/// @brief Applies one random change.
///
/// @param file Contents of the file.
///
/// @param random Source of the change.
///
/// @param segments Number of program headers, which follow the file header.
fn mutate(file: &mut Vec<u8>, random: &mut Random, segments: usize) {
    // Most changes go to the headers, because the rest is never read.
    let headers = 64 + segments * Segment::SIZE;
    match random.below(8) {
        0 => {
            let at = random.below(headers);
            if let Some(byte) = file.get_mut(at) {
                *byte ^= 1 << random.below(8);
            }
        }
        1 => {
            let at = random.below(headers);
            let value = random.next();
            write(file, (at, 1), value);
        }
        2 => file.truncate(random.below(file.len() + 1)),
        3 | 4 => {
            let field = random.pick(&HEADER_FIELDS);
            let value = random.pick(&BOUNDARIES);
            write(file, field, value);
        }
        _ => {
            let (at, size) = random.pick(&SEGMENT_FIELDS);
            let entry = 64 + random.below(segments) * Segment::SIZE;
            let value = random.pick(&BOUNDARIES);
            write(file, (entry + at, size), value);
        }
    }
}

#[test]
fn mutated_files_give_consistent_results() {
    let seeds = [
        Image::program(),
        Image::program().into_dynamic(),
        Image::with_interpreter(b"/lib/ld.so\0"),
        Image::with_interpreter(b"/lib/ld.so\0").into_dynamic(),
    ]
    .map(|image| (image.bytes(), image.segments.len()));
    let mut random = Random::new(0x2026_1224_0000_0001);
    let mut tally = Tally::default();

    for round in 0..MUTATIONS {
        let (seed, segments) = &seeds[round % seeds.len()];
        let mut file = seed.clone();
        for _ in 0..=random.below(3) {
            mutate(&mut file, &mut random, *segments);
        }
        tally.observe(&file);
    }

    println!("{MUTATIONS} mutations: {} load", tally.loads);
    println!("refused: {:#?}", tally.refusals);
    println!("killed: {:#?}", tally.failures);
    println!("anomalies: {:#?}", tally.anomalies);
    // The mutator is only useful if it reaches the checks.
    assert!(tally.loads > 1000);
    assert!(tally.refusals.len() >= 9, "{:?}", tally.refusals);
    assert!(tally.failures.len() >= 8, "{:?}", tally.failures);
    assert!(tally.anomalies.len() >= 18, "{:?}", tally.anomalies);
}

#[test]
fn every_field_takes_every_boundary_value() {
    for image in [
        Image::program(),
        Image::with_interpreter(b"/lib/ld.so\0").into_dynamic(),
    ] {
        let seed = image.bytes();
        let entries = (0..image.segments.len()).flat_map(|index| {
            SEGMENT_FIELDS.map(|(at, size)| (64 + index * Segment::SIZE + at, size))
        });
        let mut tally = Tally::default();
        for field in HEADER_FIELDS.into_iter().chain(entries) {
            for value in BOUNDARIES {
                let mut file = seed.clone();
                write(&mut file, field, value);
                tally.observe(&file);
            }
        }
        assert!(tally.loads > 0);
    }
}

#[test]
fn every_length_of_a_file_gives_a_consistent_result() {
    let file = Image::with_interpreter(b"/lib/ld.so\0").bytes();
    let mut tally = Tally::default();
    for length in 0..=file.len() {
        tally.observe(&file[..length]);
    }
    // Cutting after the interpreter path at 0x800..0x80b leaves nothing that the
    // kernel misses before the program runs.
    assert_eq!(tally.loads, 0x2000 - 0x80b + 1);
}
