/*
 * @file seeds.rs
 * @brief Writes the seed corpus of the ELF fuzz targets.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Writes the seed corpus of the ELF fuzz targets: small files that are
//! valid or nearly valid, built with the encoders of the crate.
//!
//! Usage: `seeds DIRECTORY`. The corpus is generated so that no binary file has
//! to be committed.

use std::process::ExitCode;

use tailjump_elf::{Header, Segment, SegmentKind};
use tailjump_fuzz::seeds_main;

/// @brief Address at which the fixed programs are linked.
const BASE: u64 = 0x40_0000;
/// @brief Size of a page.
const PAGE: u64 = 4096;

/// @brief A file described by its parts.
#[derive(Clone)]
struct Image {
    /// @brief The file header.
    header: Header,
    /// @brief The program headers, written at `e_phoff`.
    segments: Vec<Segment>,
    /// @brief Bytes of the interpreter path, written after the table.
    path: Vec<u8>,
}

impl Image {
    /// @brief A static program with one segment that holds the headers.
    ///
    /// @return The image.
    fn program() -> Self {
        Self {
            header: Header {
                e_entry: BASE + 64,
                e_phnum: 1,
                ..Header::default()
            },
            segments: vec![load(0, BASE, 120, 120)],
            path: Vec::new(),
        }
    }

    /// @brief Adds a program header and counts it.
    ///
    /// @param segment The program header.
    ///
    /// @return The image.
    fn with(mut self, segment: Segment) -> Self {
        self.segments.push(segment);
        self.header.e_phnum += 1;
        self
    }

    /// @brief Adds a `PT_INTERP` whose path follows the table.
    ///
    /// @param path Bytes of the path, with its NUL if it should have one.
    ///
    /// @return The image.
    fn with_interpreter(self, path: &[u8]) -> Self {
        let size = path.len() as u64;
        let mut image = self.with(Segment {
            p_type: SegmentKind::Interp.to_raw(),
            p_flags: 4,
            p_filesz: size,
            p_memsz: size,
            p_align: 1,
            ..Segment::default()
        });
        let offset = (Header::SIZE + image.segments.len() * Segment::SIZE) as u64;
        if let Some(last) = image.segments.last_mut() {
            last.p_offset = offset;
        }
        image.path = path.to_vec();
        image
    }

    /// @brief Turns the file into `ET_DYN`, linked at address 0.
    ///
    /// @return The image.
    fn into_dynamic(mut self) -> Self {
        self.header.e_type = Header::ET_DYN;
        self.header.e_entry = self.header.e_entry.wrapping_sub(BASE);
        for segment in &mut self.segments {
            if segment.kind() == SegmentKind::Load {
                segment.p_vaddr = segment.p_vaddr.wrapping_sub(BASE);
            }
        }
        self
    }

    /// @brief Encodes the file: header, table right after it, path.
    ///
    /// @return The bytes.
    fn bytes(&self) -> Vec<u8> {
        let mut file = self.header.to_bytes().to_vec();
        for segment in &self.segments {
            file.extend(segment.to_bytes());
        }
        file.extend(&self.path);
        file
    }
}

/// @brief A readable and executable `PT_LOAD`.
///
/// @param offset File offset.
///
/// @param address Address in memory.
///
/// @param file_size Bytes taken from the file.
///
/// @param memory_size Bytes in memory.
///
/// @return The program header.
fn load(offset: u64, address: u64, file_size: u64, memory_size: u64) -> Segment {
    Segment {
        p_type: SegmentKind::Load.to_raw(),
        p_flags: 5,
        p_offset: offset,
        p_vaddr: address,
        p_paddr: address,
        p_filesz: file_size,
        p_memsz: memory_size,
        p_align: PAGE,
    }
}

/// @brief A program with a number of unused program headers.
///
/// @param count Number of entries of the table.
///
/// @return The image.
fn table_of(count: u16) -> Image {
    let mut image = Image::program();
    image
        .segments
        .resize(usize::from(count), Segment::default());
    image.header.e_phnum = count;
    image
}

/// @brief Changes one thing of a static program.
///
/// @param edit The change.
///
/// @return The encoded file.
fn changed(edit: impl FnOnce(&mut Image)) -> Vec<u8> {
    let mut image = Image::program();
    edit(&mut image);
    image.bytes()
}

/// @brief Builds every seed.
///
/// @return Names and contents.
fn seeds() -> Vec<(&'static str, Vec<u8>)> {
    let program = Image::program;
    let zero_filled = || {
        let mut data = load(0, BASE + PAGE, 120, 3 * PAGE);
        data.p_flags = 6;
        program().with(data)
    };
    let interpreter = || program().with_interpreter(b"/lib/ld.so\0");
    let stack = Segment {
        p_type: SegmentKind::GnuStack.to_raw(),
        p_flags: 6,
        ..Segment::default()
    };

    // A table that lies on the header, in a file shorter than the header.
    let short = Header {
        e_phoff: 0,
        e_phnum: 1,
        ..Header::default()
    };
    let overlapping = |offset: u64| changed(|image| image.header.e_phoff = offset);

    vec![
        ("static", program().bytes()),
        ("static-stack", program().with(stack).bytes()),
        ("pie", program().into_dynamic().bytes()),
        ("interpreter", interpreter().bytes()),
        ("interpreter-pie", interpreter().into_dynamic().bytes()),
        (
            "two-interpreters",
            interpreter().with_interpreter(b"/other\0").bytes(),
        ),
        ("zero-filled", zero_filled().bytes()),
        ("zero-filled-pie", zero_filled().into_dynamic().bytes()),
        (
            "only-zeroes",
            program().with(load(0, BASE + PAGE, 0, PAGE)).bytes(),
        ),
        ("overlapping-segments", {
            let mut image = zero_filled();
            image.segments[1].p_vaddr = BASE;
            image.bytes()
        }),
        ("descending-segments-pie", {
            let mut image = zero_filled().into_dynamic();
            image.segments.swap(0, 1);
            image.bytes()
        }),
        ("only-zeroes-first-pie", {
            let mut image = program().into_dynamic();
            image.segments.insert(0, load(0, 0, 0, 0));
            image.segments[1].p_vaddr = BASE;
            image.header.e_phnum = 2;
            image.segments[1].p_filesz = 176;
            image.segments[1].p_memsz = 176;
            image.bytes()
        }),
        ("largest-table", table_of(1170).bytes()),
        ("table-too-large", table_of(1171).bytes()),
        ("short-file", short.to_bytes()[..58].to_vec()),
        ("table-on-header", overlapping(0)),
        ("table-on-header-end", overlapping(56)),
        ("table-outside", overlapping(u64::MAX - 8)),
        ("table-cut", program().bytes()[..100].to_vec()),
        ("bad-magic", changed(|i| i.header.e_ident[0] = 0)),
        ("relocatable", changed(|i| i.header.e_type = 1)),
        ("other-machine", changed(|i| i.header.e_machine = 3)),
        ("entry-size", changed(|i| i.header.e_phentsize = 55)),
        ("no-segments", changed(|i| i.header.e_phnum = 0)),
        (
            "interpreter-empty",
            program().with_interpreter(b"\0").bytes(),
        ),
        (
            "interpreter-unterminated",
            program().with_interpreter(b"/lib/ld.so").bytes(),
        ),
        (
            "interpreter-nul-inside",
            program().with_interpreter(b"/lib\0ld\0").bytes(),
        ),
        ("misaligned", changed(|i| i.segments[0].p_vaddr += 1)),
        ("file-above-memory", changed(|i| i.segments[0].p_memsz = 1)),
        ("below-minimum", changed(|i| i.segments[0].p_vaddr = 0)),
        ("above-task", changed(|i| i.segments[0].p_vaddr = 1 << 47)),
        ("entry-above-task", changed(|i| i.header.e_entry = u64::MAX)),
        ("huge-alignment", {
            let mut image = program().into_dynamic();
            image.segments[0].p_align = 1 << 62;
            image.bytes()
        }),
        ("empty-pie", {
            let mut image = program().into_dynamic();
            image.segments[0] = load(0, 0, 0, 0);
            image.bytes()
        }),
        ("no-load", changed(|i| i.segments[0] = Segment::default())),
    ]
}

/// @brief Writes the seeds into the directory given as the only argument.
///
/// @return Failure without that argument or if a file cannot be written.
fn main() -> ExitCode {
    let seeds: Vec<_> = seeds()
        .into_iter()
        .map(|(name, bytes)| (name.to_owned(), bytes))
        .collect();
    seeds_main(&seeds)
}
