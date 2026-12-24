/*
 * @file build.rs
 * @brief Builds ELF files for the tests.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Builds ELF files for the tests.

use tailjump_elf::{Elf, Header, LoadFailure, LoadLimits, Segment, SegmentKind, parse};

/// @brief Address at which the test programs are linked.
pub const BASE: u64 = 0x40_0000;
/// @brief Size of a page.
pub const PAGE: u64 = 4096;
/// @brief Task size of the default limits.
pub const TASK: u64 = 0x7fff_ffff_f000;
/// @brief `R`, `RW`, `RX` and `RWX` as `p_flags` values.
pub const R: u32 = 4;
/// @brief Readable and writable.
pub const RW: u32 = 6;
/// @brief Readable and executable.
pub const RX: u32 = 5;
/// @brief Everything allowed.
pub const RWX: u32 = 7;

/// @brief A file described by its parts.
#[derive(Clone)]
pub struct Image {
    /// @brief The file header. `e_phnum` is written as it is.
    pub header: Header,
    /// @brief The program headers, written at `e_phoff`.
    pub segments: Vec<Segment>,
    /// @brief Bytes written at file offsets, after the headers.
    pub data: Vec<(usize, Vec<u8>)>,
    /// @brief Size of the file. Whatever is not written is zero.
    pub size: usize,
}

impl Image {
    /// @brief A file of two pages with the given program headers.
    ///
    /// @param segments The program headers.
    ///
    /// @return The image, with `e_phnum` set to their number.
    pub fn new(segments: Vec<Segment>) -> Self {
        let count = u16::try_from(segments.len()).expect("too many segments");
        let header = Header {
            e_entry: BASE + 0x1000,
            e_phnum: count,
            ..Header::default()
        };
        Self {
            header,
            segments,
            data: Vec::new(),
            size: 0x2000,
        }
    }

    /// @brief A well-formed static program: headers, then code that exits.
    ///
    /// @return The image.
    pub fn program() -> Self {
        let mut image = Self::new(vec![
            load(0, BASE, 0x200, R),
            load(0x1000, BASE + 0x1000, 0x10, RX),
        ]);
        // mov edi, 0; mov eax, 60; syscall
        image.data.push((
            0x1000,
            vec![0xbf, 0, 0, 0, 0, 0xb8, 60, 0, 0, 0, 0x0f, 0x05],
        ));
        image
    }

    /// @brief The same program with an interpreter path at offset 0x800.
    ///
    /// @param path Contents of `PT_INTERP`, with the final NUL if it has one.
    ///
    /// @return The image.
    pub fn with_interpreter(path: &[u8]) -> Self {
        let mut image = Self::program();
        image.push(Segment {
            p_type: SegmentKind::Interp.to_raw(),
            p_flags: R,
            p_offset: 0x800,
            p_filesz: path.len() as u64,
            p_memsz: path.len() as u64,
            p_align: 1,
            ..Segment::default()
        });
        image.data.push((0x800, path.to_vec()));
        image
    }

    /// @brief Adds a program header and counts it.
    ///
    /// @param segment The program header.
    pub fn push(&mut self, segment: Segment) {
        self.segments.push(segment);
        self.header.e_phnum += 1;
    }

    /// @brief Turns the file into `ET_DYN`, moving everything down to address 0.
    ///
    /// @return The changed image.
    pub fn into_dynamic(mut self) -> Self {
        self.header.e_type = Header::ET_DYN;
        self.header.e_entry -= BASE;
        for segment in self
            .segments
            .iter_mut()
            .filter(|s| s.kind() == SegmentKind::Load)
        {
            segment.p_vaddr -= BASE;
        }
        self
    }

    /// @brief Encodes the file. Parts that do not fit are cut.
    ///
    /// @return Contents of the file, `size` bytes long.
    pub fn bytes(&self) -> Vec<u8> {
        let mut file = vec![0; self.size];
        let mut write = |at: usize, bytes: &[u8]| {
            for (slot, byte) in file.iter_mut().skip(at).zip(bytes) {
                *slot = *byte;
            }
        };
        write(0, &self.header.to_bytes());
        if let Ok(start) = usize::try_from(self.header.e_phoff) {
            for (index, segment) in self.segments.iter().enumerate() {
                write(
                    start.saturating_add(index * Segment::SIZE),
                    &segment.to_bytes(),
                );
            }
        }
        for (at, bytes) in &self.data {
            write(*at, bytes);
        }
        file
    }

    /// @brief Parses the file, which must be accepted, and checks its loading.
    ///
    /// @return Nothing if the file loads.
    ///
    /// @retval `Err(_)` The kernel would kill the process while mapping.
    pub fn load(&self) -> Result<(), LoadFailure> {
        accept(&self.bytes()).load_check(&LoadLimits::default())
    }
}

/// @brief Parses a file that must not be refused.
///
/// @param file Contents of the file.
///
/// @return The parsed headers.
pub fn accept(file: &[u8]) -> Elf<'_> {
    parse(file).expect("the file should be accepted")
}

/// @brief A page-aligned `PT_LOAD` whose sizes in the file and in memory agree.
///
/// @param offset Offset in the file.
///
/// @param address Virtual address.
///
/// @param size Size in bytes.
///
/// @param flags Value of `p_flags`.
///
/// @return The program header.
pub fn load(offset: u64, address: u64, size: u64, flags: u32) -> Segment {
    Segment {
        p_type: SegmentKind::Load.to_raw(),
        p_flags: flags,
        p_offset: offset,
        p_vaddr: address,
        p_paddr: address,
        p_filesz: size,
        p_memsz: size,
        p_align: PAGE,
    }
}
