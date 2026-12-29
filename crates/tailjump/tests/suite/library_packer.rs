/*
 * @file library_packer.rs
 * @brief A packer of shared libraries for the tests.
 * @author Santiago Caicedo
 * @date 2026-12-29
 * @since 1.1.0
 * @copyright Apache-2.0
 */

//! @brief A packer of shared libraries for the tests.
//!
//! It does what the stub of UPX does, in one stage: `DT_INIT` leads to it, it
//! puts the code of the library in its place, and calls the original
//! initialization with the arguments that it received. It has the original
//! headers in its stack. The tests of the command use this file too.

use tailjump_elf::{Header, Segment};

/// @brief Where the original initialization is in the library.
pub const INIT: u32 = 0x1000;

/// @brief Where the packer is.
pub const STUB: u32 = 0x2000;

/// @brief Where the dynamic section is.
const DYNAMIC: u32 = 0x180;

/// @brief Size of the first segment of the library.
const FIRST: u64 = 0x200;

/// @brief What the packer does.
#[derive(Clone)]
pub struct LibraryPacker {
    /// @brief The code of the library. It starts with the initialization.
    pub code: Vec<u8>,
    /// @brief What it puts in its stack, a multiple of 8.
    pub headers: Vec<u8>,
    /// @brief Whether it gives the arguments to the initialization.
    pub arguments: bool,
    /// @brief Position in the code of what it jumps to in the end, instead of
    /// returning by itself.
    pub way_out: Option<u32>,
}

impl LibraryPacker {
    /// @brief One that does everything right.
    ///
    /// @return The packer.
    pub fn honest() -> Self {
        // xor eax, eax; ret, and another ret for whoever wants to go there.
        let code = b"\x31\xc0\xc3\xc3".to_vec();
        Self {
            headers: headers(&code),
            code,
            arguments: true,
            way_out: None,
        }
    }

    /// @brief Makes the packed file.
    ///
    /// @return The file.
    pub fn pack(&self) -> Vec<u8> {
        let stack = u32::try_from(self.headers.len()).expect("a small one");
        let size = u32::try_from(self.code.len()).expect("a small one");
        // Both are after the code of the packer.
        let headers = STUB + 0x100;
        let code = headers + stack;
        let mut stub = Vec::new();
        // An instruction whose last four bytes are a distance to an address.
        let relative = |stub: &mut Vec<u8>, start: &[u8], address: u32| {
            stub.extend(start);
            let next = STUB + u32::try_from(stub.len()).expect("a small one") + 4;
            stub.extend(address.wrapping_sub(next).to_le_bytes());
        };
        // push rdx; push rsi; push rdi; sub rsp, stack; mov rdi, rsp
        stub.extend(b"\x52\x56\x57\x48\x81\xec");
        stub.extend(stack.to_le_bytes());
        stub.extend(b"\x48\x89\xe7");
        // lea rsi, [headers]; mov ecx, stack; rep movsb
        relative(&mut stub, b"\x48\x8d\x35", headers);
        stub.push(0xb9);
        stub.extend(stack.to_le_bytes());
        stub.extend(b"\xf3\xa4");
        // lea rdi, [INIT]; lea rsi, [code]; mov ecx, size; rep movsb
        relative(&mut stub, b"\x48\x8d\x3d", INIT);
        relative(&mut stub, b"\x48\x8d\x35", code);
        stub.push(0xb9);
        stub.extend(size.to_le_bytes());
        stub.extend(b"\xf3\xa4");
        if self.arguments {
            // mov rdi, [rsp + stack], and then RSI and RDX
            for (index, register) in (0..).zip([b"\xbc", b"\xb4", b"\x94"]) {
                stub.extend(b"\x48\x8b");
                stub.extend(register);
                stub.push(0x24);
                stub.extend((stack + 8 * index).to_le_bytes());
            }
        }
        // lea rax, [INIT]; call rax; add rsp, stack + 24
        relative(&mut stub, b"\x48\x8d\x05", INIT);
        stub.extend(b"\xff\xd0\x48\x81\xc4");
        stub.extend((stack + 24).to_le_bytes());
        match self.way_out {
            // xor edi, edi; lea rax, [INIT + position]; jmp rax. As in UPX, the
            // arguments of the library are not there any more.
            Some(position) => {
                stub.extend(b"\x31\xff");
                relative(&mut stub, b"\x48\x8d\x05", INIT + position);
                stub.extend(b"\xff\xe0");
            }
            None => stub.push(0xc3),
        }
        assert!(stub.len() <= 0x100);

        let end = u64::from(code + size);
        let all = Segment {
            p_flags: 7,
            p_filesz: end,
            p_memsz: end,
            ..load()
        };
        let table = [all, Segment::default(), dynamic_segment()];
        let mut file = start(STUB, &table, STUB);
        file.resize(STUB as usize, 0);
        file.extend(stub);
        file.resize(headers as usize, 0);
        file.extend(&self.headers);
        file.extend(&self.code);
        file
    }
}

/// @brief A `PT_LOAD` at the start of the file.
///
/// @return The program header, without size.
fn load() -> Segment {
    Segment {
        p_type: 1,
        p_align: 4096,
        ..Segment::default()
    }
}

/// @brief The `PT_DYNAMIC` of the library.
///
/// @return The program header.
fn dynamic_segment() -> Segment {
    Segment {
        p_type: 2,
        p_flags: 4,
        p_offset: DYNAMIC.into(),
        p_vaddr: DYNAMIC.into(),
        p_filesz: 48,
        p_memsz: 48,
        p_align: 8,
        ..Segment::default()
    }
}

/// @brief Makes the headers and the dynamic section of a file.
///
/// @param entry The entry point.
///
/// @param table The program headers.
///
/// @param init The value of `DT_INIT`.
///
/// @return The first bytes of the file, up to the end of the dynamic section.
fn start(entry: u32, table: &[Segment], init: u32) -> Vec<u8> {
    let header = Header {
        e_type: Header::ET_DYN,
        e_entry: entry.into(),
        e_phnum: u16::try_from(table.len()).expect("a few"),
        ..Header::default()
    };
    let mut file = header.to_bytes().to_vec();
    file.extend(table.iter().flat_map(Segment::to_bytes));
    file.resize(DYNAMIC as usize, 0);
    // DT_NEEDED, DT_INIT and DT_NULL.
    let words = [1, 1, 12, init.into(), 0, 0_u64];
    file.extend(words.iter().flat_map(|word| word.to_le_bytes()));
    file
}

/// @brief Makes a small shared library.
///
/// @param code Its code. It starts with the initialization.
///
/// @return The file. It has no section table, so all of it is in memory.
pub fn library(code: &[u8]) -> Vec<u8> {
    let first = Segment {
        p_flags: 4,
        p_filesz: FIRST,
        p_memsz: FIRST,
        ..load()
    };
    let size = code.len() as u64;
    let second = Segment {
        p_flags: 5,
        p_offset: INIT.into(),
        p_vaddr: INIT.into(),
        p_filesz: size,
        p_memsz: size,
        ..load()
    };
    let mut file = start(0, &[first, second, dynamic_segment()], INIT);
    file.resize(INIT as usize, 0);
    file.extend(code);
    file
}

/// @brief Gives the headers of that library.
///
/// @param code Its code.
///
/// @return The file header and the program headers.
pub fn headers(code: &[u8]) -> Vec<u8> {
    let mut file = library(code);
    file.truncate(Header::SIZE + 3 * Segment::SIZE);
    file
}
