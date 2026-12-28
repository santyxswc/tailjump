/*
 * @file packer.rs
 * @brief A packer of dynamic programs for the tests.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

//! @brief A packer of dynamic programs for the tests.
//!
//! It does what the stub of UPX does: it puts the program in memory, maps the
//! dynamic linker that the program asks for, corrects the auxiliary vector and
//! jumps. The program has to start without environment, because the packer knows
//! where the vector is. The tests of the command use this file too.

use tailjump_elf::{Header, Segment};

/// @brief Address of the packer.
const CODE: u64 = 0x40_1000;

/// @brief Where the packer puts the program.
pub const PROGRAM: u32 = 0x50_0000;

/// @brief Offset of the path of the dynamic linker in the program.
const PATH: u32 = 0x100;

/// @brief Offset of its first instruction.
pub const ENTRY: u32 = 0x140;

/// @brief The dynamic linker that it asks for.
pub const LINKER: &[u8] = b"/lib64/ld-linux-x86-64.so.2\0";

/// @brief What the packer does.
#[derive(Clone)]
pub struct Packer {
    /// @brief The program.
    pub program: Vec<u8>,
    /// @brief What it says in `AT_ENTRY`.
    pub entry: u32,
    /// @brief Distance from the start of the dynamic linker to where it jumps.
    pub jump: u32,
    /// @brief Offset of a byte of the dynamic linker that it writes over.
    pub touched: u32,
    /// @brief What it writes there.
    pub byte: u8,
}

impl Packer {
    /// @brief One that does everything right.
    ///
    /// @return The packer.
    pub fn honest() -> Self {
        Self {
            program: dynamic(LINKER),
            entry: PROGRAM + ENTRY,
            jump: 0x78,
            // The last byte of the first page of the stand-in, which is zero.
            touched: 0xfff,
            byte: 0,
        }
    }

    /// @brief Makes the packed file.
    ///
    /// @return The file.
    pub fn pack(&self) -> Vec<u8> {
        const LENGTH: u32 = 119;
        let source = u32::try_from(CODE).expect("a low address") + LENGTH;
        let size = u32::try_from(self.program.len()).expect("a small one");
        let code = [
            // mov esi, source; mov edi, PROGRAM; mov ecx, size; rep movsb
            &b"\xbe"[..],
            &source.to_le_bytes(),
            b"\xbf",
            &PROGRAM.to_le_bytes(),
            b"\xb9",
            &size.to_le_bytes(),
            b"\xf3\xa4",
            // open(PROGRAM + PATH, O_RDONLY)
            b"\xbf",
            &(PROGRAM + PATH).to_le_bytes(),
            b"\x31\xf6\xb8\x02\0\0\0\x0f\x05",
            // mmap(0, 0x2000, everything, MAP_PRIVATE, the file, 0)
            b"\x41\x89\xc0\x31\xff\xbe\0\x20\0\0\xba\x07\0\0\0\x41\xba\x02\0\0\0\x45\x31\xc9",
            b"\xb8\x09\0\0\0\x0f\x05",
            // lea rdi, [rsp + 32], the auxiliary vector if there is no
            // environment. Of each entry: mov rcx, [rdi]; if it is AT_PHDR,
            // mov qword [rdi + 8], PROGRAM + 64
            b"\x48\x8d\x7c\x24\x20\x48\x8b\x0f\x83\xf9\x03\x75\x08\x48\xc7\x47\x08",
            &(PROGRAM + 64).to_le_bytes(),
            // and if it is AT_ENTRY, mov qword [rdi + 8], entry
            b"\x83\xf9\x09\x75\x08\x48\xc7\x47\x08",
            &self.entry.to_le_bytes(),
            // add rdi, 16, up to AT_NULL
            b"\x48\x83\xc7\x10\x85\xc9\x75\xdb",
            // mov byte [rax + touched], byte
            b"\xc6\x80",
            &self.touched.to_le_bytes(),
            &[self.byte],
            // add rax, jump; jmp rax
            b"\x48\x05",
            &self.jump.to_le_bytes(),
            b"\xff\xe0",
        ]
        .concat();
        assert_eq!(code.len(), LENGTH as usize);
        let data = [&code[..], &self.program].concat();
        let header = Header {
            e_entry: CODE,
            e_phnum: 1,
            ..Header::default()
        };
        let segment = Segment {
            p_type: 1,
            p_flags: 7,
            p_offset: 0x1000,
            p_vaddr: CODE,
            p_filesz: data.len() as u64,
            p_memsz: 2 << 20,
            p_align: 4096,
            ..Segment::default()
        };
        let mut file = [&header.to_bytes()[..], &segment.to_bytes()].concat();
        file.resize(0x1000, 0);
        file.extend(data);
        file
    }
}

/// @brief Makes a small dynamic program.
///
/// @param linker The path of its dynamic linker, with the NUL.
///
/// @return The file. It has no section table, so all of it is in memory.
pub fn dynamic(linker: &[u8]) -> Vec<u8> {
    let base = u64::from(PROGRAM);
    let size = u64::from(ENTRY) + 2;
    let header = Header {
        e_entry: base + u64::from(ENTRY),
        e_phnum: 2,
        ..Header::default()
    };
    let path = Segment {
        p_type: 3,
        p_flags: 4,
        p_offset: PATH.into(),
        p_vaddr: base + u64::from(PATH),
        p_filesz: linker.len() as u64,
        p_memsz: linker.len() as u64,
        p_align: 1,
        ..Segment::default()
    };
    let all = Segment {
        p_type: 1,
        p_flags: 5,
        p_vaddr: base,
        p_filesz: size,
        p_memsz: size,
        p_align: 4096,
        ..Segment::default()
    };
    let mut file = [&header.to_bytes()[..], &path.to_bytes(), &all.to_bytes()].concat();
    file.resize(PATH as usize, 0);
    file.extend(linker);
    file.resize(ENTRY as usize, 0);
    // jmp $
    file.extend(b"\xeb\xfe");
    file
}
