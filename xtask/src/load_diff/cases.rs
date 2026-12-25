/*
 * @file cases.rs
 * @brief ELF files that stress the mapping of segments, and copies of a file
 *        without its section table.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief ELF files that stress the mapping of segments.
//!
//! No byte of these files is zero after the headers, so that a byte that should
//! have been cleared, or should not, is seen. Nothing in them is executed.

use tailjump_elf::{Header, Segment, SegmentKind};

/// @brief Name of the interpreter that every file of a run uses.
pub const INTERPRETER: &str = "zz_interp_exit7";
/// @brief Address at which the fixed programs are linked.
const BASE: u64 = 0x40_0000;
/// @brief Size of the files, five pages and a bit.
const SIZE: u16 = 0x5080;
/// @brief Offset of the interpreter path.
const PATH: u16 = 0xe00;

/// @brief `PF_X`.
const X: u32 = 1;
/// @brief `PF_W`.
const W: u32 = 2;
/// @brief `PF_R`.
const R: u32 = 4;
/// @brief Readable and executable.
const RX: u32 = R | X;
/// @brief Readable and writable.
const RW: u32 = R | W;
/// @brief Everything.
const RWX: u32 = R | W | X;

/// @brief A `PT_LOAD` aligned to a page.
///
/// @param flags `p_flags`.
///
/// @param offset `p_offset`.
///
/// @param address `p_vaddr`.
///
/// @param sizes `p_filesz` and `p_memsz`.
///
/// @return The program header.
fn load(flags: u32, offset: u64, address: u64, sizes: (u64, u64)) -> Segment {
    Segment {
        p_type: SegmentKind::Load.to_raw(),
        p_flags: flags,
        p_offset: offset,
        p_vaddr: address,
        p_paddr: address,
        p_filesz: sizes.0,
        p_memsz: sizes.1,
        p_align: 0x1000,
    }
}

/// @brief A `PT_GNU_STACK`.
///
/// @param flags `p_flags`.
///
/// @return The program header.
fn stack(flags: u32) -> Segment {
    Segment {
        p_type: SegmentKind::GnuStack.to_raw(),
        p_flags: flags,
        ..Segment::default()
    }
}

/// @brief Encodes a file.
///
/// @param kind `e_type`.
///
/// @param interpreter Whether it has a `PT_INTERP`.
///
/// @param segments The other program headers.
///
/// @return The file. Its section table is said to be at an offset that exists.
fn file(kind: u16, interpreter: bool, segments: &[Segment]) -> Vec<u8> {
    let mut segments = segments.to_vec();
    let path = format!("{INTERPRETER}\0").into_bytes();
    if interpreter {
        let size = path.len() as u64;
        segments.push(Segment {
            p_type: SegmentKind::Interp.to_raw(),
            p_flags: R,
            p_offset: PATH.into(),
            p_filesz: size,
            p_memsz: size,
            p_align: 1,
            ..Segment::default()
        });
    }
    let header = Header {
        e_type: kind,
        e_entry: segments.first().map_or(0, |first| first.p_vaddr) + 0x200,
        e_phnum: u16::try_from(segments.len()).unwrap_or(u16::MAX),
        e_shoff: 0x4f00,
        e_shentsize: 64,
        e_shnum: 6,
        e_shstrndx: 5,
        ..Header::default()
    };
    let mut bytes = header.to_bytes().to_vec();
    bytes.extend(segments.iter().flat_map(Segment::to_bytes));
    // Consecutive pages are different, and no byte is zero.
    let filler = |at: u16| {
        let [low, high] = at.to_be_bytes().map(|byte| byte.wrapping_mul(29));
        (low ^ high) | 1
    };
    let done = u16::try_from(bytes.len()).unwrap_or(SIZE);
    bytes.extend((done..SIZE).map(filler));
    if interpreter {
        for (to, from) in bytes.iter_mut().skip(PATH.into()).zip(path) {
            *to = from;
        }
    }
    bytes
}

/// @brief Files with fixed addresses whose second segment ends in zeros.
///
/// @return Names and program headers.
fn zero_filled() -> Vec<(&'static str, Vec<Segment>)> {
    let text = load(RX, 0, BASE, (0x1800, 0x1800));
    // A second segment in the pages that follow the text.
    let with = |second: Segment| vec![text, second];
    let data = |flags, sizes| with(load(flags, 0x2000, BASE + 0x2000, sizes));

    vec![
        ("plain", data(RW, (0x800, 0x800))),
        ("bss_in_the_last_page", data(RW, (0x123, 0x456))),
        ("bss_of_several_pages", data(RW, (0x123, 0x5123))),
        ("bss_ends_with_the_page", data(RW, (0x123, 0x1000))),
        ("bss_after_a_full_page", data(RW, (0x1000, 0x1001))),
        ("bss_read_only", data(R, (0x123, 0x3000))),
        ("bss_read_only_in_the_page", data(R, (0x123, 0x456))),
        ("bss_executable", data(RX, (0x123, 0x3000))),
        ("bss_everything", data(RWX, (0x123, 0x3000))),
        ("bss_write_only", data(W, (0x123, 0x3000))),
        ("bss_execute_only", data(X, (0x123, 0x3000))),
        ("bss_no_access", data(0, (0x123, 0x3000))),
        ("bss_8_gib", data(RW, (0x123, 8 << 30))),
        ("bss_1_tib", data(RW, (0x123, 1 << 40))),
        ("bss_64_tib_read_only", data(R, (0x123, 1 << 46))),
        ("bss_without_contents", data(RW, (0, 0x1800))),
        (
            "bss_without_contents_unaligned",
            with(load(RW, 7, BASE + 0x2345, (0, 0x1800))),
        ),
    ]
}

/// @brief Files with fixed addresses about segments that overlap, continue
/// each other, are out of order or are not in the file.
///
/// @return Names and program headers.
fn arranged() -> Vec<(&'static str, Vec<Segment>)> {
    let text = load(RX, 0, BASE, (0x1800, 0x1800));
    let with = |second: Segment| vec![text, second];
    let far = BASE + 0x20_0000;
    let mut second_half = load(RW, 0x1800, BASE + 0x1800, (0x900, 0x900));
    second_half.p_align = 1;

    vec![
        ("bss_first", vec![load(RW, 0, far, (0, 0x1800)), text]),
        ("page_shared_later_wins", with(second_half)),
        ("page_shared_text_wins", vec![second_half, text]),
        (
            "contents_inside_contents",
            vec![
                load(RX, 0, BASE, (0x5000, 0x5000)),
                load(RW, 0x4000, BASE + 0x2000, (0x100, 0x100)),
            ],
        ),
        (
            "bss_over_contents",
            vec![
                load(RX, 0, BASE, (0x5000, 0x5000)),
                load(RW, 0x4000, BASE + 0x1000, (0x100, 0x2100)),
            ],
        ),
        (
            "contents_over_bss",
            vec![
                load(RW, 0, BASE, (0x700, 0x8000)),
                load(RX, 0x1000, BASE + 0x3000, (0x1000, 0x1000)),
            ],
        ),
        (
            "bss_over_the_first_segment",
            vec![
                load(RX, 0, far, (0x2000, 0x2000)),
                load(RW, 0, far, (0, 0x1000)),
            ],
        ),
        (
            "congruent_not_aligned",
            vec![
                load(RX, 0x234, BASE + 0x234, (0x1111, 0x1111)),
                load(RW, 0x1345, far + 0x345, (0x777, 0x2345)),
            ],
        ),
        (
            "descending",
            vec![
                load(RW, 0x3000, far + 0x4000, (0x20, 0x1020)),
                load(R, 0x2000, far, (0x20, 0x20)),
                text,
            ],
        ),
        ("nothing_first", vec![load(RW, 0x123, far, (0, 0)), text]),
        (
            "nothing_in_the_middle",
            vec![text, load(R, 0x123, 0x10, (0, 0)), load(RW, 0, far, (9, 9))],
        ),
        (
            "continues_same_flags",
            with(load(RX, 0x2000, BASE + 0x2000, (0x800, 0x800))),
        ),
        (
            "continues_other_offset",
            with(load(RX, 0x3000, BASE + 0x2000, (0x800, 0x800))),
        ),
        (
            "bss_next_to_bss",
            vec![
                text,
                load(RW, 0, far, (0, 0x1000)),
                load(RW, 0, far + 0x1000, (0, 0x1000)),
            ],
        ),
        (
            "bss_below_bss",
            vec![
                text,
                load(RW, 0, far + 0x1000, (0, 0x1000)),
                load(RW, 0, far, (0, 0x1000)),
            ],
        ),
    ]
}

/// @brief Files with fixed addresses about the end of the file, the program
/// headers and the stack.
///
/// @return Names and program headers.
fn edges() -> Vec<(&'static str, Vec<Segment>)> {
    let text = load(RX, 0, BASE, (0x1800, 0x1800));
    let with = |second: Segment| vec![text, second];
    let far = BASE + 0x20_0000;

    vec![
        (
            "past_the_end_of_the_file",
            with(load(R, 0x2000, BASE + 0x2000, (0x8000, 0x8000))),
        ),
        (
            "past_the_end_with_bss",
            with(load(R, 0x7000, far, (0x123, 0x3000))),
        ),
        (
            "ends_in_the_last_page",
            with(load(RW, 0x5000, far, (0x100, 0x2000))),
        ),
        (
            "headers_not_loaded",
            vec![load(RX, 0x1000, BASE, (0x800, 0x800))],
        ),
        (
            "headers_loaded_twice",
            with(load(R, 0, far, (0x400, 0x400))),
        ),
        ("no_segment", vec![stack(RW)]),
        ("stack_executable", vec![text, stack(RWX)]),
        ("stack_last_one_wins", vec![stack(RWX), text, stack(RW)]),
        (
            "stack_last_one_wins_executable",
            vec![stack(RW), text, stack(X)],
        ),
    ]
}

/// @brief Position-independent files. Each one is made with and without an
/// interpreter.
///
/// @return Names and program headers.
fn dynamic() -> Vec<(&'static str, Vec<Segment>)> {
    let text = load(RX, 0, 0, (0x1800, 0x1800));
    let data = load(RW, 0x2234, 0x3234, (0x123, 0x2123));
    let aligned = |align: u64| {
        vec![
            Segment {
                p_align: align,
                ..text
            },
            Segment { p_align: 1, ..data },
        ]
    };
    let shifted = |align: u64| {
        vec![
            Segment {
                p_align: align,
                ..load(RX, 0x234, 0x1_0234, (0x1111, 0x1111))
            },
            Segment {
                p_align: align,
                ..load(RW, 0x2000, 0x1_4000, (0x123, 0x1123))
            },
        ]
    };
    vec![
        ("dyn", vec![text, data]),
        ("dyn_align_0", aligned(0)),
        ("dyn_align_1", aligned(1)),
        (
            "dyn_align_3",
            vec![
                Segment { p_align: 3, ..text },
                Segment { p_align: 3, ..data },
            ],
        ),
        ("dyn_align_16k", aligned(0x4000)),
        ("dyn_align_2m", aligned(0x20_0000)),
        ("dyn_align_1g", aligned(1 << 30)),
        ("dyn_align_64t", aligned(1 << 46)),
        ("dyn_shifted", shifted(0x1000)),
        ("dyn_shifted_align_0", shifted(0)),
        ("dyn_shifted_align_2m", shifted(0x20_0000)),
        ("dyn_descending", vec![data, text]),
        (
            "dyn_holes",
            vec![text, load(RW, 0x2000, 0x80_0000, (0x123, 0x2123))],
        ),
        (
            "dyn_bss_1_gib",
            vec![text, load(RW, 0x2000, 0x3000, (0x123, 1 << 30))],
        ),
        (
            "dyn_bss_first",
            vec![load(RW, 0, 0x8000, (0, 0x1000)), text],
        ),
        // Without an interpreter this one is loaded at bias 0.
        (
            "dyn_nothing_first_text_high",
            vec![
                load(RW, 0, 0, (0, 0)),
                load(RX, 0, 0x20_0000, (0x1800, 0x1800)),
            ],
        ),
        ("dyn_nothing_first", vec![load(RW, 0, 0, (0, 0)), text]),
        (
            "dyn_writable_first",
            vec![load(RW, 0, 0, (0x1800, 0x2800)), load(R, 0, 0x4000, (9, 9))],
        ),
        ("dyn_no_segment", vec![stack(RW)]),
    ]
}

/// @brief All the files.
///
/// @return Names and contents.
pub fn all() -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    for (name, segments) in [zero_filled(), arranged(), edges()].concat() {
        files.push((format!("l_{name}"), file(Header::ET_EXEC, false, &segments)));
    }
    for (name, segments) in zero_filled().iter().take(2) {
        files.push((
            format!("l_{name}_interp"),
            file(Header::ET_EXEC, true, segments),
        ));
    }
    for (name, segments) in dynamic() {
        files.push((format!("l_{name}"), file(Header::ET_DYN, false, &segments)));
        files.push((
            format!("l_{name}_interp"),
            file(Header::ET_DYN, true, &segments),
        ));
    }
    files
}

/// @brief The interpreter: position-independent, so that the kernel puts it
/// where it is not in the way, and without zeros of its own, so that every
/// anonymous mapping of a process belongs to the program.
///
/// @return The file.
pub fn interpreter() -> Vec<u8> {
    file(Header::ET_DYN, false, &[load(RX, 0, 0, (0x1000, 0x1000))])
}

/// @brief Offset and size of the fields of the file header that describe the
/// section table: `e_shoff`, then `e_shentsize`, `e_shnum` and `e_shstrndx`.
pub const SECTION_FIELDS: [(usize, usize); 2] = [(40, 8), (58, 6)];

/// @brief Copies a file and destroys what says where its section table is.
///
/// @param data The file.
///
/// @param value Written over every byte of the fields.
///
/// @return The copy.
pub fn without_sections(data: &[u8], value: u8) -> Vec<u8> {
    let mut copy = data.to_vec();
    for (at, size) in SECTION_FIELDS {
        copy.iter_mut()
            .skip(at)
            .take(size)
            .for_each(|byte| *byte = value);
    }
    copy
}

/// @brief Makes a program use the interpreter of the run, which exists wherever
/// the test runs. Only the bytes of the path change.
///
/// @param data The program.
///
/// @return The copy, or `None` if the path does not fit.
pub fn with_own_interpreter(data: &[u8]) -> Option<Vec<u8>> {
    let mut copy = data.to_vec();
    let elf = tailjump_elf::parse(data).ok()?;
    if let Some(segment) = elf
        .segments()
        .iter()
        .find(|s| s.kind() == SegmentKind::Interp)
    {
        let start = usize::try_from(segment.p_offset).ok()?;
        let size = usize::try_from(segment.p_filesz).ok()?;
        let place = copy.get_mut(start..start.checked_add(size)?)?;
        if INTERPRETER.len() >= size {
            return None;
        }
        place.fill(0);
        for (to, from) in place.iter_mut().zip(INTERPRETER.bytes()) {
            *to = from;
        }
    }
    Some(copy)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// @brief Every file is accepted by the parser and has a name of its own.
    #[test]
    fn files_are_valid_and_distinct() {
        let files = all();
        let names: BTreeSet<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names.len(), files.len());
        for (name, data) in &files {
            assert!(tailjump_elf::parse(data).is_ok(), "{name}");
            assert_eq!(data.len(), usize::from(SIZE), "{name}");
        }
        assert!(tailjump_elf::parse(&interpreter()).is_ok());
    }

    /// @brief The copies differ from the file in the fields and nowhere else.
    #[test]
    fn section_fields_are_destroyed() {
        let original = interpreter();
        let copy = without_sections(&original, 0xff);
        let changed: Vec<usize> = (0..original.len())
            .filter(|at| original[*at] != copy[*at])
            .collect();
        assert_eq!(
            changed,
            [(40..48), (58..64)]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
        );
    }

    /// @brief A path that is long enough is replaced, and a short one is not.
    #[test]
    fn interpreter_is_replaced() {
        let mut data = file(Header::ET_EXEC, true, &[]);
        assert_eq!(with_own_interpreter(&data).as_ref(), Some(&data));
        // p_filesz of the only program header.
        data[64 + 32] = 5;
        data[usize::from(PATH) + 4] = 0;
        assert!(tailjump_elf::parse(&data).is_ok());
        assert_eq!(with_own_interpreter(&data), None);
    }
}
