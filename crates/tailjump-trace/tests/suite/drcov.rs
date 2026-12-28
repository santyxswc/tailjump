/*
 * @file drcov.rs
 * @brief A reader of drcov files that shares nothing with the writer.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief A reader of drcov files that shares nothing with the writer.
//!
//! It does what two tools do with a file, step by step, and fails where either
//! would fail or they would not agree:
//!
//! * Lighthouse, `plugins/lighthouse/reader/parsers/drcov.py`;
//! * Cartographer, `src/main/java/cartographer/CoverageFile.java`.

use std::collections::BTreeMap;

/// @brief A module, as the tools see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Module {
    /// @brief Address of its start.
    pub start: u64,
    /// @brief Address after its end.
    pub end: u64,
    /// @brief Its path.
    pub path: String,
    /// @brief Distance from the start and size of each block.
    pub blocks: Vec<(u64, u64)>,
}

/// @brief Takes a line of text.
///
/// @param\[in,out\] file What is left of the file.
///
/// @return The line, without its line feed.
fn line<'a>(file: &mut &'a [u8]) -> &'a str {
    let end = file.iter().position(|byte| *byte == b'\n').expect("a line");
    let (line, rest) = file.split_at(end);
    *file = &rest[1..];
    std::str::from_utf8(line).expect("Lighthouse decodes UTF-8")
}

/// @brief Reads a file.
///
/// @param file The file.
///
/// @return The modules, by the name that the tools look for.
pub fn parse(mut file: &[u8]) -> BTreeMap<String, Module> {
    let file = &mut file;
    assert_eq!(line(file), "DRCOV VERSION: 2");
    assert_eq!(line(file), "DRCOV FLAVOR: drcov-64");
    let count = line(file)
        .strip_prefix("Module Table: version 2, count ")
        .expect("the header of the table");
    let count: usize = count.parse().expect("a number");
    assert_eq!(line(file), "Columns: id, base, end, entry, path");

    let mut modules = Vec::new();
    for index in 0..count {
        let text = line(file);
        // Lighthouse separates with a comma and a space, and Cartographer with
        // the comma and trims.
        let columns: Vec<_> = text.split(", ").collect();
        let trimmed: Vec<_> = text.split(',').map(str::trim).collect();
        assert_eq!(columns.len(), 5, "{text}");
        // Lighthouse gives the first column to int(), which ignores the spaces.
        assert_eq!(columns[0].trim(), trimmed[0]);
        assert_eq!(columns[1..], trimmed[1..]);
        assert_eq!(trimmed[0].parse(), Ok(index));
        let hex = |text: &str| {
            let digits = text.strip_prefix("0x").expect("0x");
            assert_eq!(digits.len(), 16, "as %016lx");
            u64::from_str_radix(digits, 16).expect("a number")
        };
        modules.push(Module {
            start: hex(columns[1]),
            end: hex(columns[2]),
            path: columns[4].to_owned(),
            blocks: Vec::new(),
        });
    }

    let count = line(file)
        .strip_prefix("BB Table: ")
        .and_then(|rest| rest.strip_suffix(" bbs"))
        .expect("the header of the table");
    let count: usize = count.parse().expect("a number");
    // A text table starts like this.
    assert!(!file.starts_with(b"module"));
    let (entries, rest) = file.as_chunks::<8>();
    assert_eq!((entries.len(), rest.len()), (count, 0));
    for &[a, b, c, d, e, f, g, h] in entries {
        let offset = i32::from_le_bytes([a, b, c, d]);
        let size = i16::from_le_bytes([e, f]);
        let module = &mut modules[usize::from(u16::from_le_bytes([g, h]))];
        // Cartographer reads both with a sign.
        let offset = u64::try_from(offset).expect("less than 2 GiB");
        let size = u64::try_from(size).expect("less than 32 KiB");
        assert!(size > 0);
        assert!(module.start + offset + size <= module.end);
        module.blocks.push((offset, size));
    }

    let mut named = BTreeMap::new();
    for module in modules {
        let name = module.path.rsplit('/').next().expect("one").to_owned();
        let repeated = named.insert(name, module);
        assert_eq!(repeated, None, "the tools join modules with one name");
    }
    named
}
