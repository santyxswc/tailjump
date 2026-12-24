/*
 * @file cases.rs
 * @brief Hand-written ELF files, each aimed at one check of the Linux loader,
 *        and the valid files that the mutator starts from.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Each case carries the outcome predicted from reading
//! `fs/binfmt_elf.c`. Files whose name starts with `zz_` are interpreters used
//! by other cases.

use tailjump_elf::{Header, LoadLimits, Segment, SegmentKind};

/// @brief `mov eax, 60; xor edi, edi; syscall`: exits with 0.
const EXIT0: &[u8] = &[0xb8, 0x3c, 0, 0, 0, 0x31, 0xff, 0x0f, 0x05];
/// @brief `mov eax, 60; mov edi, 7; syscall`: exits with 7.
const EXIT7: &[u8] = &[0xb8, 0x3c, 0, 0, 0, 0xbf, 7, 0, 0, 0, 0x0f, 0x05];
/// @brief Address at which the programs are linked.
const BASE: u64 = 0x40_0000;
/// @brief Address at which the interpreters are linked.
const INTERPRETER_BASE: u64 = 0x80_0000;
/// @brief Readable.
const R: u32 = 4;
/// @brief Readable and writable.
const RW: u32 = 6;
/// @brief Readable and executable.
const RX: u32 = 5;
/// @brief `PT_INTERP` starts this far after the headers: after the code.
const PATH_AT: u64 = 9;
/// @brief A value near the top of the address space.
const HIGH: u64 = 0xff00_0000_0000_0000;

/// @brief `ENOENT`.
const ENOENT: i32 = 2;
/// @brief `EIO`.
const EIO: i32 = 5;
/// @brief `ENOEXEC`.
const ENOEXEC: i32 = 8;
/// @brief `EACCES`.
const EACCES: i32 = 13;
/// @brief `EINVAL`.
const EINVAL: i32 = 22;
/// @brief `ELIBBAD`.
const ELIBBAD: i32 = 80;

/// @brief What the kernel is predicted to do with a case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expected {
    /// @brief The program runs and exits with this status.
    Exit(i32),
    /// @brief The exec completes and the program dies with `SIGSEGV`.
    Crash,
    /// @brief The kernel kills the process during `execve`.
    Kill,
    /// @brief `execve` returns this error number.
    Errno(i32),
}

/// @brief A hand-written file.
pub struct Case {
    /// @brief File name.
    pub name: &'static str,
    /// @brief Contents.
    pub data: Vec<u8>,
    /// @brief Predicted outcome.
    pub expected: Expected,
}

/// @brief Names a case.
///
/// @param name File name.
///
/// @param data Contents.
///
/// @param expected Predicted outcome.
///
/// @return The case.
fn case(name: &'static str, data: Vec<u8>, expected: Expected) -> Case {
    Case {
        name,
        data,
        expected,
    }
}

/// @brief The parts of a file that surround its program headers.
struct Layout<'a> {
    /// @brief Address of file offset 0, used for the entry point.
    base: u64,
    /// @brief Instructions right after the program headers.
    code: &'a [u8],
    /// @brief Bytes after the instructions.
    tail: &'a [u8],
}

impl Default for Layout<'_> {
    /// @brief A program at [`BASE`] that exits with 0.
    ///
    /// @return The layout.
    fn default() -> Self {
        Self {
            base: BASE,
            code: EXIT0,
            tail: &[],
        }
    }
}

impl Layout<'_> {
    /// @brief Encodes a file: header, program headers, code and tail.
    ///
    /// @param segments Builds the program headers from the size of the file and
    /// the offset of the code. It is first called with zeros, to count them.
    ///
    /// @param edit Changes the header after its defaults are set.
    ///
    /// @return The file.
    fn file(
        &self,
        segments: impl Fn(u64, u64) -> Vec<Segment>,
        edit: impl FnOnce(&mut Header),
    ) -> Vec<u8> {
        let count = segments(0, 0).len();
        let start = Header::SIZE + Segment::SIZE * count;
        let code_at = start as u64;
        let size = start + self.code.len() + self.tail.len();
        let mut header = Header {
            e_entry: self.base.wrapping_add(code_at),
            // The largest case has 1171 entries.
            e_phnum: u16::try_from(count).unwrap_or(u16::MAX),
            ..Header::default()
        };
        edit(&mut header);
        let mut file = header.to_bytes().to_vec();
        for segment in segments(size as u64, code_at) {
            file.extend(segment.to_bytes());
        }
        file.extend_from_slice(self.code);
        file.extend_from_slice(self.tail);
        file
    }

    /// @brief Encodes a file with an unchanged header.
    ///
    /// @param segments Builds the program headers, as in [`Layout::file`].
    ///
    /// @return The file.
    fn image(&self, segments: impl Fn(u64, u64) -> Vec<Segment>) -> Vec<u8> {
        self.file(segments, |_| {})
    }
}

/// @brief A page-aligned `PT_LOAD`, readable and executable, mapped from offset 0.
///
/// @param vaddr Address of the segment.
///
/// @param filesz Size in the file and in memory.
///
/// @return The program header.
fn load(vaddr: u64, filesz: u64) -> Segment {
    Segment {
        p_type: SegmentKind::Load.to_raw(),
        p_flags: RX,
        p_offset: 0,
        p_vaddr: vaddr,
        p_paddr: vaddr,
        p_filesz: filesz,
        p_memsz: filesz,
        p_align: 0x1000,
    }
}

/// @brief A program header of any type that loads nothing by itself.
///
/// @param kind Value of `p_type`.
///
/// @return A header with everything else zero but the flags and the alignment.
fn other(kind: u32) -> Segment {
    Segment {
        p_type: kind,
        ..load(0, 0)
    }
}

/// @brief A `PT_INTERP`.
///
/// @param offset File offset of the path.
///
/// @param vaddr Address of the path.
///
/// @param size Size of the path.
///
/// @return The program header.
fn interp(offset: u64, vaddr: u64, size: u64) -> Segment {
    Segment {
        p_type: SegmentKind::Interp.to_raw(),
        p_flags: R,
        p_offset: offset,
        p_vaddr: vaddr,
        p_paddr: vaddr,
        p_filesz: size,
        p_memsz: size,
        p_align: 0x1000,
    }
}

/// @brief The usual program: one segment holding the whole file.
///
/// @param edit Changes the header.
///
/// @return The file.
fn one(edit: impl FnOnce(&mut Header)) -> Vec<u8> {
    Layout::default().file(|t, _| vec![load(BASE, t)], edit)
}

/// @brief A file whose only segment starts at an address, with its entry there.
///
/// @param vaddr Address of the segment.
///
/// @return The file.
fn at(vaddr: u64) -> Vec<u8> {
    let layout = Layout {
        base: vaddr,
        ..Layout::default()
    };
    layout.image(|t, _| vec![load(vaddr, t)])
}

/// @brief A program with a `PT_INTERP` that points at the bytes after the code.
///
/// @param path Bytes after the code.
///
/// @param size `p_filesz` of the `PT_INTERP`, the length of the path if `None`.
///
/// @param offset `p_offset` of the `PT_INTERP`, that of the path if `None`.
///
/// @param extra Further program headers.
///
/// @return The file.
fn with_interp(
    path: &[u8],
    size: Option<u64>,
    offset: Option<fn(u64) -> u64>,
    extra: &[Segment],
) -> Vec<u8> {
    let layout = Layout {
        tail: path,
        ..Layout::default()
    };
    layout.image(|t, c| {
        let at = offset.map_or(c.wrapping_add(PATH_AT), |offset| offset(t));
        let size = size.unwrap_or(path.len() as u64);
        let mut segments = vec![load(BASE, t), interp(at, BASE + c + PATH_AT, size)];
        segments.extend_from_slice(extra);
        segments
    })
}

/// @brief Cases about the file header and the program header table.
///
/// @return The cases.
fn header_cases() -> Vec<Case> {
    use Expected::{Crash, Errno, Exit};

    let wrecked = one(|h| {
        h.e_ident = *b"\x7fELF\x01\x02\0\xff\xff\xff\xff\xff\xff\xff\xff\xff";
        h.e_version = 0xdead_beef;
        h.e_ehsize = 0;
        h.e_shoff = u64::MAX;
        h.e_shnum = 0xffff;
        h.e_shentsize = 0xffff;
        h.e_shstrndx = 0xffff;
        h.e_flags = 0xffff_ffff;
    });
    // A program header at offset 56: its p_type is e_phnum and e_shentsize, its
    // p_flags e_shnum and e_shstrndx.
    let header = Header {
        e_phoff: 56,
        e_phnum: 1,
        e_shentsize: 0,
        e_shnum: 5,
        e_entry: BASE + 112,
        ..Header::default()
    };
    let mut overlapping = header.to_bytes().to_vec();
    for field in [0, BASE, BASE, 121, 121, 0x1000_u64] {
        overlapping.extend(field.to_le_bytes());
    }
    overlapping.extend_from_slice(EXIT0);
    let mut short = Header {
        e_phoff: 0,
        e_phnum: 1,
        e_entry: 0x1000,
        ..Header::default()
    }
    .to_bytes()
    .to_vec();
    short.truncate(57);
    let mut bad_magic = one(|_| {});
    // "\x7eELF" instead of "\x7fELF".
    if let Some(byte) = bad_magic.first_mut() {
        *byte = 0x7e;
    }
    let padded = |nulls: usize| {
        Layout::default().image(|t, _| {
            let mut segments = vec![load(BASE, t)];
            segments.extend(std::iter::repeat_n(other(0), nulls));
            segments
        })
    };
    let truncated_at = one(|_| {}).len() as u64 - 10;

    vec![
        case("base", one(|_| {}), Exit(0)),
        case("d1_wrecked_ident_and_sections", wrecked, Exit(0)),
        case("d2_phdr_overlaps_header_121_bytes", overlapping, Exit(0)),
        case("short_57_bytes_no_load", short, Crash),
        case("magic_bad", bad_magic, Errno(ENOEXEC)),
        case("type_rel", one(|h| h.e_type = 1), Errno(ENOEXEC)),
        case("type_core", one(|h| h.e_type = 4), Errno(ENOEXEC)),
        case(
            "machine_aarch64",
            one(|h| h.e_machine = 183),
            Errno(ENOEXEC),
        ),
        case("phentsize_55", one(|h| h.e_phentsize = 55), Errno(ENOEXEC)),
        case("phnum_0", one(|h| h.e_phnum = 0), Errno(ENOEXEC)),
        case("d3_phnum_1170", padded(1169), Exit(0)),
        case("d3_phnum_1171", padded(1170), Errno(ENOEXEC)),
        case("phnum_ffff", one(|h| h.e_phnum = 0xffff), Errno(ENOEXEC)),
        case(
            "phdr_table_truncated",
            one(|h| h.e_phoff = truncated_at),
            Errno(ENOEXEC),
        ),
        case(
            "phoff_2_pow_63",
            one(|h| h.e_phoff = 1 << 63),
            Errno(ENOEXEC),
        ),
    ]
}

/// @brief Cases about `PT_INTERP`, with the interpreters they use.
///
/// @param directory Directory in which the files will be.
///
/// @return The cases.
fn interpreter_cases(directory: &str) -> Vec<Case> {
    use Expected::{Errno, Exit, Kill};

    let layout = Layout {
        base: INTERPRETER_BASE,
        code: EXIT7,
        tail: &[],
    };
    let interpreter =
        |edit: fn(&mut Header)| layout.file(|t, _| vec![load(INTERPRETER_BASE, t)], edit);
    let mut not_elf = vec![b'#'; 100];
    not_elf.push(b'\n');
    let good = format!("{directory}/zz_interp_exit7");
    // The path to a file of this directory, followed by a NUL.
    let path = |name: &str| format!("{directory}/{name}\0").into_bytes();
    let plain = |path: &[u8]| with_interp(path, None, None, &[]);
    // The same interpreter, reached through leading slashes, with a path of the
    // given size including its NUL.
    let long = |size: usize| {
        let mut path = vec![b'/'; size.saturating_sub(good.len() + 1)];
        path.extend_from_slice(good.as_bytes());
        path.push(0);
        plain(&path)
    };
    let ok = path("zz_interp_exit7");
    let second = [interp(1 << 63, 0, 0)];

    vec![
        case("zz_interp_exit7", interpreter(|_| {}), Exit(7)),
        case(
            "zz_interp_rel",
            interpreter(|h| h.e_type = 1),
            Errno(ENOEXEC),
        ),
        case(
            "zz_interp_arm",
            interpreter(|h| h.e_machine = 183),
            Errno(ENOEXEC),
        ),
        case("zz_notelf", not_elf, Errno(ENOEXEC)),
        case(
            "zz_short",
            b"\x7fELF\x02\x01\x01\0\0\0".to_vec(),
            Errno(ENOEXEC),
        ),
        case("interp_ok", plain(&ok), Exit(7)),
        case(
            "d7_second_interp_garbage",
            with_interp(&ok, None, None, &second),
            Exit(7),
        ),
        case("interp_no_nul", plain(good.as_bytes()), Errno(ENOEXEC)),
        case("interp_size_1", plain(b"\0"), Errno(ENOEXEC)),
        // Predicted ENOENT by reading; an empty path opens the current
        // directory, and the measured error is EACCES.
        case("interp_size_2_empty_path", plain(b"\0\0"), Errno(EACCES)),
        case("interp_size_4096", long(4096), Exit(7)),
        case("interp_size_4097", long(4097), Errno(ENOEXEC)),
        case(
            "interp_past_eof",
            with_interp(b"", Some(10), Some(|t| t + 100), &[]),
            Errno(EIO),
        ),
        case(
            "interp_offset_2_pow_63",
            with_interp(b"", Some(10), Some(|_| 1 << 63), &[]),
            Errno(EINVAL),
        ),
        case(
            "interp_missing_file",
            plain(b"/nonexistent/ld.so\0"),
            Errno(ENOENT),
        ),
        case(
            "interp_bad_magic",
            plain(&path("zz_notelf")),
            Errno(ELIBBAD),
        ),
        case(
            "interp_shorter_than_header",
            plain(&path("zz_short")),
            Errno(EIO),
        ),
        case(
            "interp_wrong_machine",
            plain(&path("zz_interp_arm")),
            Errno(ELIBBAD),
        ),
        case("interp_type_rel", plain(&path("zz_interp_rel")), Kill),
        case(
            "interp_early_nul_truncates",
            plain(&[&ok[..], b"garbage\0"].concat()),
            Exit(7),
        ),
    ]
}

/// @brief Cases about position-independent files and the entry point.
///
/// @param limits Address space of the machine that runs the files.
///
/// @return The cases.
fn image_cases(limits: &LoadLimits) -> Vec<Case> {
    use Expected::{Crash, Exit, Kill};

    let pie = Layout {
        base: 0,
        ..Layout::default()
    };
    let dynamic = |segments: fn(u64) -> Vec<Segment>| {
        pie.file(|t, _| segments(t), |h| h.e_type = Header::ET_DYN)
    };
    let bss_first = dynamic(|t| {
        let bss = Segment {
            p_flags: RW,
            p_memsz: 0x1000,
            ..load(0x2000, 0)
        };
        vec![bss, load(0, t)]
    });
    let no_load = Layout::default().file(|_, _| vec![other(0)], |h| h.e_entry = 0x1000);
    let data_entry = Layout::default().image(|t, _| {
        vec![Segment {
            p_flags: RW,
            ..load(BASE, t)
        }]
    });
    let entry = |address: u64| one(move |h| h.e_entry = address);

    vec![
        case("pie_static", dynamic(|t| vec![load(0, t)]), Exit(0)),
        case("d8_pie_bss_segment_first", bss_first, Kill),
        case("pie_zero_span", dynamic(|_| vec![load(0, 0)]), Kill),
        case("d9_no_load_segment", no_load, Crash),
        case("entry_unmapped", entry(0x50_0000), Crash),
        case("entry_in_non_executable_segment", data_entry, Crash),
        case(
            "entry_below_task_size",
            entry(limits.task_size - 0x1000),
            Crash,
        ),
        case("entry_at_task_size", entry(limits.task_size), Kill),
        case("entry_above_any_task_size", entry(HIGH), Kill),
    ]
}

/// @brief Cases about the fields of `PT_LOAD` and other program headers.
///
/// @return The cases.
fn load_cases() -> Vec<Case> {
    use Expected::{Exit, Kill};

    let plain = Layout::default();
    // The whole file in one segment, and a second program header after it.
    let two = |second: fn(u64) -> Segment| plain.image(|t, _| vec![load(BASE, t), second(t)]);
    let odd = Layout {
        base: BASE + 1,
        ..Layout::default()
    };
    let congruent = plain.image(|_, c| {
        vec![Segment {
            p_offset: c,
            ..load(BASE + c, 9)
        }]
    });
    let descending = plain.image(|t, _| {
        let data = Segment {
            p_flags: RW,
            p_align: 3,
            ..load(0x60_0000, t)
        };
        vec![
            data,
            Segment {
                p_align: 3,
                ..load(BASE, t)
            },
        ]
    });
    let smaller = plain.image(|t, _| {
        vec![Segment {
            p_memsz: t.wrapping_sub(1),
            ..load(BASE, t)
        }]
    });
    let property = two(|_| Segment {
        p_flags: R,
        p_offset: u64::MAX,
        p_filesz: u64::MAX,
        p_memsz: u64::MAX,
        ..other(SegmentKind::GnuProperty.to_raw())
    });
    vec![
        case(
            "d4_offset_vaddr_not_congruent",
            odd.image(|t, _| vec![load(BASE + 1, t)]),
            Kill,
        ),
        case("offset_vaddr_congruent_nonzero", congruent, Exit(0)),
        case("d5_align_3_descending_order", descending, Exit(0)),
        case("d6_filesz_gt_memsz", smaller, Kill),
        case("d7_gnu_property_garbage", property, Exit(0)),
    ]
}

/// @brief Cases about where `PT_LOAD` segments go and what they map.
///
/// @param limits Address space of the machine that runs the files.
///
/// @return The cases.
fn mapping_cases(limits: &LoadLimits) -> Vec<Case> {
    use Expected::{Exit, Kill};

    let plain = Layout::default();
    let memsz = |size: u64| {
        plain.image(|t, _| {
            vec![Segment {
                p_memsz: size,
                ..load(BASE, t)
            }]
        })
    };
    // The whole file in one segment, and a second program header after it.
    let two = |second: fn(u64) -> Segment| plain.image(|t, _| vec![load(BASE, t), second(t)]);
    let wx = plain.image(|t, _| {
        vec![Segment {
            p_flags: 7,
            ..load(BASE, t)
        }]
    });
    // A second segment whose contents end in a page that the file does not have.
    let bss_past_eof = |flags: u32| {
        plain.image(move |t, _| {
            let data = Segment {
                p_flags: flags,
                p_offset: 0x1000,
                p_memsz: 0x2000,
                ..load(0x60_1000, 0x10)
            };
            vec![load(BASE, t), data]
        })
    };
    let no_contents = two(|_| Segment {
        p_flags: RW,
        p_offset: 0x0dea_dbee_f123,
        p_memsz: 0x1000,
        ..load(0x60_0000, 0)
    });
    let unknown = two(|_| Segment {
        p_offset: u64::MAX,
        p_filesz: u64::MAX,
        p_memsz: u64::MAX,
        ..other(0x1234_5678)
    });

    vec![
        case("vaddr_above_any_task_size", at(HIGH), Kill),
        case(
            "vaddr_plus_memsz_over_task_size",
            memsz(limits.task_size - 0x1000),
            Kill,
        ),
        case("memsz_2_pow_63", memsz(1 << 63), Kill),
        case(
            "vaddr_below_mmap_min_addr",
            at(limits.minimum_address.saturating_sub(1) & !0xfff),
            Kill,
        ),
        case(
            "vaddr_at_mmap_min_addr",
            at(limits.minimum_address.next_multiple_of(0x1000)),
            Exit(0),
        ),
        case("segment_writable_and_executable", wx, Exit(0)),
        case("segments_overlap", two(|t| load(BASE, t)), Exit(0)),
        case(
            "segment_file_range_past_eof",
            plain.image(|_, _| vec![load(BASE, 0x3000)]),
            Exit(0),
        ),
        case("bss_tail_page_past_eof_writable", bss_past_eof(RW), Kill),
        case("bss_tail_page_past_eof_readonly", bss_past_eof(R), Exit(0)),
        case("filesz_0_offset_garbage", no_contents, Exit(0)),
        case("unknown_segment_type", unknown, Exit(0)),
        case(
            "no_flags_at_all_on_other_segment",
            two(|t| Segment {
                p_flags: 0,
                ..load(0x70_0000, t)
            }),
            Exit(0),
        ),
    ]
}

/// @brief Cases that mean nothing when every address may be mapped.
const NEED_A_MINIMUM_ADDRESS: [&str; 2] = ["d8_pie_bss_segment_first", "vaddr_below_mmap_min_addr"];

/// @brief All the hand-written cases.
///
/// @param directory Directory in which the files will be; interpreter paths
/// point into it.
///
/// @param limits Address space of the machine that runs the files.
///
/// @return The cases. Without a minimum address, those that need one are left
/// out.
pub fn hand_written(directory: &str, limits: &LoadLimits) -> Vec<Case> {
    let mut cases = header_cases();
    cases.extend(interpreter_cases(directory));
    cases.extend(image_cases(limits));
    cases.extend(load_cases());
    cases.extend(mapping_cases(limits));
    if limits.minimum_address == 0 {
        cases.retain(|case| !NEED_A_MINIMUM_ADDRESS.contains(&case.name));
    }
    cases
}

/// @brief The six valid files that the mutator changes.
///
/// @param directory Directory of the interpreter `zz_interp_exit7`.
///
/// @return Static and position-independent programs, with and without a second
/// segment or an interpreter.
pub fn bases(directory: &str) -> Vec<Vec<u8>> {
    let path = format!("{directory}/zz_interp_exit7\0").into_bytes();
    let data = |vaddr: u64| Segment {
        p_flags: RW,
        p_memsz: 0x3000,
        ..load(vaddr, 0x10)
    };
    let pie = Layout {
        base: 0,
        ..Layout::default()
    };
    let dynamic = |h: &mut Header| h.e_type = Header::ET_DYN;
    let pie_interp = Layout {
        base: 0,
        tail: &path,
        ..Layout::default()
    };
    vec![
        one(|_| {}),
        Layout::default().image(|t, _| vec![load(BASE, t), data(0x60_0000)]),
        pie.file(|t, _| vec![load(0, t)], dynamic),
        pie.file(|t, _| vec![load(0, t), data(0x20_0000)], dynamic),
        with_interp(&path, None, None, &[]),
        pie_interp.file(
            |t, c| {
                let at = c + PATH_AT;
                vec![load(0, t), interp(at, at, path.len() as u64)]
            },
            dynamic,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// @brief There are 62 cases and their names are file names of their own.
    #[test]
    fn cases_are_complete_and_distinct() {
        let cases = hand_written("/tmp/d", &LoadLimits::default());
        let names: BTreeSet<&str> = cases.iter().map(|c| c.name).collect();
        assert_eq!((cases.len(), names.len()), (62, 62));
    }

    /// @brief The cases that need an exact size have it.
    #[test]
    fn exact_sizes() {
        let size = |name: &str| {
            hand_written("/tmp/d", &LoadLimits::default())
                .iter()
                .find(|c| c.name == name)
                .map(|c| c.data.len())
        };
        assert_eq!(size("d2_phdr_overlaps_header_121_bytes"), Some(121));
        assert_eq!(size("short_57_bytes_no_load"), Some(57));
        assert_eq!(size("d3_phnum_1170"), Some(64 + 56 * 1170 + 9));
    }

    /// @brief Addresses follow the limits, and a minimum of 0 drops two cases.
    #[test]
    fn cases_follow_the_limits() {
        let limits = LoadLimits {
            task_size: (1 << 56) - 4096,
            minimum_address: 0,
            ..LoadLimits::default()
        };
        let cases = hand_written("/tmp/d", &limits);
        assert_eq!(cases.len(), 60);
        let entry = cases
            .iter()
            .find(|c| c.name == "entry_at_task_size")
            .and_then(|c| c.data.first_chunk())
            .map(|bytes| Header::from_bytes(bytes).e_entry);
        assert_eq!(entry, Some(limits.task_size));
    }

    /// @brief The mutator starts from files that the parser accepts and loads.
    #[test]
    fn bases_are_valid() {
        let bases = bases("/tmp/d");
        assert_eq!(bases.len(), 6);
        for base in bases {
            let elf = tailjump_elf::parse(&base).expect("a base is refused");
            assert_eq!(elf.load_check(&LoadLimits::default()), Ok(()));
        }
    }
}
