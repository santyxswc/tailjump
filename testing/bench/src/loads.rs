/*
 * @file loads.rs
 * @brief The programs that are measured.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 0.7.0
 * @copyright Apache-2.0
 */

//! @brief The programs that are measured.
//!
//! They never change, so that two measurements can be compared. One is made
//! here, and `samples/build.sh` makes the others.

use std::fs;
use std::path::Path;

use tailjump_elf::{Header, Segment};

/// @brief A program and what it stands for.
#[derive(Debug, Clone)]
pub struct Load {
    /// @brief Short name, used in the reports and to choose it.
    pub name: &'static str,
    /// @brief What it is.
    pub about: &'static str,
    /// @brief The ELF file.
    pub file: Vec<u8>,
}

/// @brief The ones that are files: name, what it is, and path below the
/// directory of the samples.
const FILES: [(&str, &str, &str); 3] = [
    (
        "nrv2b",
        "a static C program packed by UPX 5.3.1 with NRV2B",
        "table-static.upx-5.3.1-nrv2b",
    ),
    (
        "lzma",
        "the same program packed with LZMA",
        "table-static.upx-5.3.1-lzma",
    ),
    (
        "static-c",
        "a static C program with musl that sorts, formats and allocates",
        "conformance/libc-static",
    ),
];

/// @brief Counts down from ten million, and ends.
const LOOP: [u8; 21] = [
    0xb9, 0x80, 0x96, 0x98, 0, // mov ecx, 10000000
    0x01, 0xc8, // add eax, ecx
    0xff, 0xc9, // dec ecx
    0x75, 0xfa, // jne to add
    0xb8, 60, 0, 0, 0, // mov eax, 60
    0x31, 0xff, // xor edi, edi
    0x0f, 0x05, // syscall
    0xf4, // hlt
];

/// @brief Makes an ELF file with one segment that is only code.
///
/// @param code The code. It starts at its first byte.
///
/// @return The file.
pub fn program(code: &[u8]) -> Vec<u8> {
    const BASE: u64 = 0x40_0000;
    let start = (Header::SIZE + Segment::SIZE) as u64;
    let size = start + code.len() as u64;
    let header = Header {
        e_type: Header::ET_EXEC,
        e_entry: BASE + start,
        e_phnum: 1,
        ..Header::default()
    };
    let segment = Segment {
        p_type: 1,
        p_flags: 5,
        p_vaddr: BASE,
        p_filesz: size,
        p_memsz: size,
        p_align: 0x1000,
        ..Segment::default()
    };
    [&header.to_bytes()[..], &segment.to_bytes(), code].concat()
}

/// @brief Reads or makes every program.
///
/// @param samples Directory that `samples/build.sh` fills.
///
/// @return The programs.
///
/// @retval `Err(_)` A file cannot be read.
pub fn all(samples: &Path) -> Result<Vec<Load>, String> {
    let mut loads = vec![Load {
        name: "loop",
        about: "three integer instructions, ten million times",
        file: program(&LOOP),
    }];
    for (name, about, path) in FILES {
        let path = samples.join(path);
        let file = fs::read(&path).map_err(|error| {
            let path = path.display();
            format!("{path}: {error}: run ./dev.sh samples sh samples/build.sh before")
        })?;
        loads.push(Load { name, about, file });
    }
    Ok(loads)
}

#[cfg(test)]
mod tests {
    use tailjump::{Outcome, RunOptions, run};

    use super::{LOOP, all, program};

    #[test]
    fn the_loop_ends_after_what_it_says() {
        let done = run(&program(&LOOP), &RunOptions::default()).expect("it is a valid file");
        assert_eq!(done.outcome, Outcome::Exited { code: 0 });
        assert_eq!(done.instructions, Some(30_000_004));
    }

    #[test]
    fn a_missing_file_says_how_to_make_it() {
        let error = all("/nowhere".as_ref()).expect_err("there is no such directory");
        assert!(error.contains("samples/build.sh"), "{error}");
    }
}
