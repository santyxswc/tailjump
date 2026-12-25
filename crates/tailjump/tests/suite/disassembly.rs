/*
 * @file disassembly.rs
 * @brief The sweep over the executable memory of a file.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief The sweep over the executable memory of a file.

use serde_json::json;
use tailjump::{
    Encoding, Hex, Line, LoadError, NoListing, Program, SkipReason, Stop, Summary, SweepOptions,
};
use tailjump_core::mem::Limit;
use tailjump_elf::{Header, Segment};

use crate::build::{BASE, DATA, R, RWX, RX, file, load};

/// @brief Address of the contents of the test files.
const CODE: u64 = BASE + DATA;

/// @brief Everything, without limits.
const ALL: SweepOptions = SweepOptions {
    start: None,
    stop: None,
    max_instructions: u64::MAX,
};

/// @brief A header with an entry point.
///
/// @param entry The address.
///
/// @return The header.
fn entry(entry: u64) -> Header {
    Header {
        e_entry: entry,
        ..Header::default()
    }
}

/// @brief Loads a file whose only executable segment has some code.
///
/// @param code The code. The rest of its page is what the file does not have.
///
/// @return The program.
fn program(code: &[u8]) -> Program {
    let segments = [load(0, DATA, R), load(DATA, code.len() as u64, RX)];
    Program::load(&file(entry(CODE), &segments, code)).expect("it loads")
}

/// @brief One line in a short form.
///
/// @param line The line.
///
/// @return Its address, relative to [`CODE`], and what it says.
fn short(line: &Line) -> String {
    let at = |address: &Hex| format!("{:x}", address.0.wrapping_sub(CODE));
    match line {
        Line::Mapping {
            start,
            end,
            permissions,
            file_offset,
            file_size,
        } => {
            let offset = file_offset.map_or_else(|| "none".to_owned(), |hex| hex.to_string());
            format!(
                "map {}-{} {permissions} {offset} {file_size}",
                at(start),
                at(end)
            )
        }
        Line::Instruction {
            address,
            text,
            supported,
            ..
        } => {
            let mark = if *supported { "" } else { "!" };
            format!("{} {mark}{text}", at(address))
        }
        Line::Data { address, bytes } => format!("{} data {bytes}", at(address)),
        Line::Skipped {
            address,
            size,
            reason,
        } => format!("{} skip {size} {reason:?}", at(address)),
        other => panic!("{other:?}"),
    }
}

/// @brief Sweeps a program.
///
/// @param program The program.
///
/// @param options What to disassemble.
///
/// @return The lines in their short form, and the totals.
fn sweep(program: &Program, options: &SweepOptions) -> (Vec<String>, Summary) {
    let mut sweep = program.sweep(options);
    let lines = sweep.by_ref().map(|line| short(&line)).collect();
    assert_eq!(sweep.next(), None, "it goes on after the end");
    (lines, sweep.summary().clone())
}

/// @brief The options for a range of the code.
///
/// @param start First byte, relative to [`CODE`].
///
/// @param stop First byte after the range.
///
/// @return The options.
fn between(start: u64, stop: u64) -> SweepOptions {
    SweepOptions {
        start: Some(CODE + start),
        stop: Some(CODE + stop),
        ..ALL
    }
}

#[test]
fn executable_mappings_are_swept_in_the_order_of_their_addresses() {
    let mut code = vec![0x90; 0x2000];
    code[0xfff] = 0xc3;
    code[0x1fff] = 0xc3;
    // The first one in the table has the highest address.
    let segments = [
        load(2 * DATA, DATA, RX),
        load(0, DATA, R),
        load(DATA, 1, RX),
    ];
    let segments = [
        Segment {
            p_vaddr: BASE + 5 * DATA,
            ..segments[0]
        },
        segments[1],
        segments[2],
    ];
    // The kernel puts the lowest address first only if the table does.
    let program = Program::load(&file(entry(CODE), &segments, &code)).expect("it loads");
    let (lines, summary) = sweep(&program, &ALL);
    let maps: Vec<_> = lines
        .iter()
        .filter(|line| line.starts_with("map"))
        .collect();
    assert_eq!(
        maps,
        [
            "map 0-1000 r-x 0x1000 4096",
            "map 4000-5000 r-x 0x2000 4096"
        ]
    );
    assert_eq!(lines.last().map(String::as_str), Some("4fff ret"));
    assert_eq!(summary.instructions, 0x2000);
    assert_eq!((summary.undecodable, summary.stopped_by), (0, None));
}

#[test]
fn a_range_starts_and_stops_where_it_is_asked() {
    // push rbp; mov rbp, rsp; xor eax, eax; ret
    let program = program(b"\x55\x48\x89\xe5\x31\xc0\xc3");
    let (lines, _) = sweep(&program, &between(1, 6));
    assert_eq!(
        lines,
        ["map 1-6 r-x 0x1001 5", "1 mov rbp,rsp", "4 xor eax,eax"]
    );
    for empty in [between(3, 3), between(5, 4), between(0x1000, 0x2000)] {
        assert_eq!(sweep(&program, &empty), (vec![], Summary::default()));
    }
    // One limit alone.
    let from = SweepOptions {
        start: Some(CODE + 0xffe),
        ..ALL
    };
    let (lines, _) = sweep(&program, &from);
    assert_eq!(
        lines,
        ["map ffe-1000 r-x 0x1ffe 0", "ffe add byte ptr [rax],al"]
    );
    let to = SweepOptions {
        stop: Some(CODE + 1),
        ..ALL
    };
    assert_eq!(sweep(&program, &to).0[1..], ["0 push rbp"]);
}

#[test]
fn addresses_have_the_bias_of_a_position_independent_file() {
    let code = b"\x90\xc3";
    let header = Header {
        e_type: Header::ET_DYN,
        ..entry(CODE + 1)
    };
    let segments = [load(DATA, 2, RX)];
    let program = Program::load(&file(header, &segments, code)).expect("it loads");
    let summary = program.summary();
    assert_ne!(summary.load_bias, Hex(0));
    assert_eq!(summary.schema, "tailjump.disasm/1");
    let expected = summary.load_bias.0.wrapping_add(CODE + 1);
    assert_eq!(summary.entry, Hex(expected));
    assert_eq!(program.entry(), expected);
    assert_eq!(program.executable_entry(), Ok(expected));
    let options = SweepOptions {
        start: Some(expected),
        ..ALL
    };
    let line = program.sweep(&options).nth(1);
    assert!(
        matches!(&line, Some(Line::Instruction { address, text, .. })
            if address.0 == expected && text == "ret"),
        "{line:?}"
    );
}

#[test]
fn bytes_that_are_not_an_instruction_do_not_stop_the_sweep() {
    // 06 and 62 do not exist or are not complete, and cpuid is not executed.
    let program = program(b"\x06\x90\x0f\xa2\x0f\xa2\x0f\x0b\xc3");
    let (lines, summary) = sweep(&program, &between(0, 9));
    assert_eq!(
        lines[1..],
        [
            "0 data 06",
            "1 nop",
            "2 !cpuid",
            "4 !cpuid",
            "6 !ud2",
            "8 ret"
        ]
    );
    assert_eq!((summary.instructions, summary.undecodable), (5, 1));
    assert_eq!(summary.unsupported_mnemonics.get("cpuid"), Some(&2));
    let counted: u64 = summary.unsupported_mnemonics.values().sum();
    assert_eq!(counted, summary.unsupported);
}

#[test]
fn an_instruction_cut_by_the_end_is_data() {
    // mov eax, 0x90909090 without its last byte.
    let program = program(b"\xb8\x90\x90\x90\x90");
    let (lines, summary) = sweep(&program, &between(0, 4));
    assert_eq!(lines[1..], ["0 data b8", "1 nop", "2 nop", "3 nop"]);
    assert_eq!(summary.undecodable, 1);

    // The same at the end of a mapping.
    let mut code = vec![0x90; 0x1000];
    code[0xffe] = 0x0f;
    code[0xfff] = 0x0f;
    let program = self::program(&code);
    let (lines, _) = sweep(&program, &between(0xffd, 0x1000));
    assert_eq!(lines[1..], ["ffd nop", "ffe data 0f", "fff data 0f"]);
}

#[test]
fn whole_pages_of_zeros_are_skipped() {
    // A page of code, two of zeros, and one with a byte at the start.
    let mut code = vec![0; 0x4000];
    code[..0x1000].fill(0x90);
    code[0x3000] = 0xc3;
    code[0x3001..].fill(0x90);
    let program = program(&code);
    let (lines, summary) = sweep(&program, &ALL);
    assert_eq!(
        lines[0x1000..0x1003],
        ["fff nop", "1000 skip 8192 Zeros", "3000 ret"]
    );
    assert_eq!(summary.skipped, 0x2000);
    assert_eq!(summary.instructions, 0x2000);

    // A range inside the zeros, and an instruction that goes into them.
    assert_eq!(
        sweep(&program, &between(0x1801, 0x1903)).0[1..],
        ["1801 skip 258 Zeros"]
    );
    code[0xfff] = 0xb8;
    let program = self::program(&code);
    assert_eq!(
        sweep(&program, &between(0xffe, 0x3001)).0[1..],
        [
            "ffe nop",
            "fff mov eax,0x0",
            "1004 skip 8188 Zeros",
            "3000 ret"
        ]
    );
}

#[test]
fn zeros_that_end_a_page_are_skipped() {
    // Two nops, and zeros up to the end of the page of the file.
    let mut code = vec![0; 0x1000];
    code[..2].fill(0x90);
    let (lines, summary) = sweep(&program(&code), &ALL);
    assert_eq!(
        lines,
        [
            "map 0-1000 r-x 0x1000 4096",
            "0 nop",
            "1 nop",
            "2 skip 4094 Zeros"
        ]
    );
    assert_eq!((summary.instructions, summary.skipped), (2, 4094));
    // A listing that has all the instructions is complete.
    let limited = SweepOptions {
        max_instructions: 2,
        ..ALL
    };
    assert_eq!(sweep(&program(&code), &limited), (lines, summary));

    // The stop address cuts them, and can leave too few. Those are listed.
    let program = program(&code);
    assert_eq!(
        sweep(&program, &between(1, 0x12)).0[1..],
        ["1 nop", "2 skip 16 Zeros"]
    );
    let (lines, summary) = sweep(&program, &between(1, 0x10));
    assert_eq!(lines[1..3], ["1 nop", "2 add byte ptr [rax],al"]);
    assert_eq!((summary.instructions, summary.skipped), (8, 0));
    // A start address inside them.
    assert_eq!(
        sweep(&program, &between(0x801, 0x1000)).0[1..],
        ["801 skip 2047 Zeros"]
    );
}

#[test]
fn only_zeros_up_to_the_end_of_the_page_are_skipped() {
    // Sixteen at the end are enough and fifteen are not.
    for (last, skipped) in [(0xfef, 16), (0xff0, 0)] {
        let mut code = vec![0x90; 0x1000];
        code[last + 1..].fill(0);
        let (_, summary) = sweep(&program(&code), &ALL);
        assert_eq!(summary.skipped, skipped);
    }

    // Zeros with code after them in the same page are listed.
    let mut code = vec![0; 0x1000];
    code[0x800..].fill(0x90);
    let (lines, summary) = sweep(&program(&code), &ALL);
    assert_eq!(lines[1], "0 add byte ptr [rax],al");
    assert_eq!((summary.instructions, summary.skipped), (0xc00, 0));

    // The zeros that belong to an instruction are not in the run.
    let mut code = vec![0; 0x1000];
    code[0] = 0xb8;
    assert_eq!(
        sweep(&program(&code), &ALL).0[1..],
        ["0 mov eax,0x0", "5 skip 4091 Zeros"]
    );
}

#[test]
fn zeros_that_end_a_page_join_the_pages_of_zeros_after_it() {
    let mut code = vec![0; 0x4000];
    code[0] = 0xc3;
    code[0x3004] = 0xc3;
    let program = program(&code);
    let (lines, summary) = sweep(&program, &ALL);
    assert_eq!(
        lines[1..],
        [
            "0 ret",
            "1 skip 12287 Zeros",
            // The page has contents, so the zeros at its start are listed.
            "3000 add byte ptr [rax],al",
            "3002 add byte ptr [rax],al",
            "3004 ret",
            "3005 skip 4091 Zeros"
        ]
    );
    assert_eq!((summary.instructions, summary.skipped), (4, 0x3ffa));
    assert_eq!(
        sweep(&program, &between(0, 0x2345)).0[1..],
        ["0 ret", "1 skip 9028 Zeros"]
    );
}

#[test]
fn terabytes_without_contents_take_one_line() {
    let huge = Segment {
        p_memsz: 1 << 45,
        ..load(DATA, 1, RWX)
    };
    let program = Program::load(&file(entry(CODE), &[huge], b"\xc3")).expect("it loads");
    let (lines, summary) = sweep(&program, &ALL);
    assert_eq!(lines[..2], ["map 0-1000 rwx 0x1000 1", "0 ret"]);
    let size = (1_u64 << 45) - 0x1000;
    let end = 1_u64 << 45;
    assert_eq!(
        lines[lines.len() - 2..],
        [
            format!("map 1000-{end:x} rwx none 0"),
            format!("1000 skip {size} Zeros")
        ]
    );
    // With the zeros that end the page of the file.
    assert_eq!((summary.skipped, summary.stopped_by), (size + 0xfff, None));
}

#[test]
fn memory_past_the_end_of_the_file_is_told_apart() {
    let long = load(DATA, 1 << 40, RX);
    let program = Program::load(&file(entry(CODE), &[long], b"\xc3")).expect("it loads");
    let (lines, summary) = sweep(&program, &ALL);
    let size = (1_u64 << 40) - 0x1000;
    assert_eq!(lines[0], "map 0-10000000000 r-x 0x1000 1");
    assert_eq!(lines.last(), Some(&format!("1000 skip {size} BeyondFile")));
    assert_eq!(lines[1..3], ["0 ret", "1 skip 4095 Zeros"]);
    assert_eq!(summary.skipped, size + 0xfff);
}

#[test]
fn what_the_kernel_clears_does_not_come_from_the_file() {
    let segment = Segment {
        p_filesz: 2,
        p_memsz: 0x20,
        ..load(DATA, 2, RWX)
    };
    let code = b"\x90\xc3\xcc\xcc\xcc\xcc";
    let program = Program::load(&file(entry(CODE), &[segment], code)).expect("it loads");
    assert_eq!(
        sweep(&program, &between(0, 6)).0,
        [
            "map 0-6 rwx 0x1000 2",
            "0 nop",
            "1 ret",
            "2 add byte ptr [rax],al",
            "4 add byte ptr [rax],al"
        ]
    );
    assert_eq!(sweep(&program, &between(4, 6)).0[0], "map 4-6 rwx 0x1004 0");

    // In a segment that is not writable nothing is cleared.
    let segment = Segment {
        p_flags: RX,
        ..segment
    };
    let program = Program::load(&file(entry(CODE), &[segment], code)).expect("it loads");
    let (lines, _) = sweep(&program, &between(0, 6));
    assert_eq!(lines[0], "map 0-6 r-x 0x1000 6");
    assert_eq!(lines.len(), 7);
}

#[test]
fn a_limit_ends_the_sweep_only_if_something_is_left() {
    let program = program(b"\x90\x06\x90\xc3");
    let limited = |max_instructions| SweepOptions {
        max_instructions,
        ..between(0, 4)
    };
    for (limit, lines, stopped_by) in [
        (0, 1, Some(Stop::MaxInstructions)),
        // The byte that is not an instruction counts too.
        (3, 4, Some(Stop::MaxInstructions)),
        (4, 5, None),
        (5, 5, None),
    ] {
        let (found, summary) = sweep(&program, &limited(limit));
        assert_eq!((found.len(), summary.stopped_by), (lines, stopped_by));
    }
}

#[test]
fn a_file_without_a_listing_says_why() {
    let refused = Program::load(b"#!/bin/sh\n").expect_err("it is a script");
    assert!(matches!(&refused, NoListing::Refused(_)));
    let report = serde_json::to_value(&refused).expect("it serializes");
    assert_eq!(report["schema"], "tailjump.error/1");
    assert_eq!(report["kind"], "refused");
    assert_eq!(report["message"], refused.to_string());

    let misaligned = Segment {
        p_vaddr: BASE + 1,
        ..load(DATA, 1, RX)
    };
    let killed =
        Program::load(&file(entry(CODE), &[misaligned], b"\xc3")).expect_err("the kernel kills it");
    assert!(matches!(&killed, NoListing::Failed(error) if error.is_kill()));
    assert_eq!(
        serde_json::to_value(&killed).expect("it serializes"),
        json!({
            "schema": "tailjump.error/1",
            "kind": "killed_while_loading",
            "message": killed.to_string(),
        })
    );

    let limit = NoListing::from(LoadError::Limit(Limit::Pages));
    let report = serde_json::to_value(&limit).expect("it serializes");
    assert_eq!(report["kind"], "limit");

    // The entry point is in a segment that is only readable.
    let segments = [load(0, DATA, R), load(DATA, 1, RX)];
    let program = Program::load(&file(entry(BASE), &segments, b"\xc3")).expect("it loads");
    let error = program.executable_entry().expect_err("it is not code");
    assert_eq!(error, NoListing::EntryNotExecutable { entry: Hex(BASE) });
    assert_eq!(
        serde_json::to_value(&error).expect("it serializes"),
        json!({
            "schema": "tailjump.error/1",
            "kind": "entry_not_executable",
            "message": "the entry point 0x400000 is not in executable memory",
        })
    );
}

#[test]
fn the_records_have_the_documented_form() {
    let program = program(b"\x0f\xa2\x06");
    let mut sweep = program.sweep(&between(0, 3));
    let mut records = vec![serde_json::to_value(program.summary()).expect("it serializes")];
    for line in &mut sweep {
        records.push(serde_json::to_value(&line).expect("it serializes"));
        if let Line::Instruction { bytes, .. } = &line {
            let bytes: &Encoding = bytes;
            assert_eq!(bytes.as_bytes(), [0x0f, 0xa2]);
            assert_eq!(format!("{bytes:<6}|"), "0f a2 |");
        }
    }
    records.push(serde_json::to_value(sweep.summary()).expect("it serializes"));
    let skipped = Line::Skipped {
        address: Hex(1),
        size: 2,
        reason: SkipReason::BeyondFile,
    };
    records.push(serde_json::to_value(skipped).expect("it serializes"));
    assert_eq!(
        serde_json::Value::from(records),
        json!([
            {
                "record": "image", "schema": "tailjump.disasm/1",
                "entry": "0x401000", "load_bias": "0x0"
            },
            {
                "record": "mapping", "start": "0x401000", "end": "0x401003",
                "permissions": "r-x", "file_offset": "0x1000", "file_size": 3
            },
            {
                "record": "instruction", "address": "0x401000", "bytes": "0fa2",
                "text": "cpuid", "supported": false
            },
            { "record": "data", "address": "0x401002", "bytes": "06" },
            {
                "record": "summary", "instructions": 1, "unsupported": 1,
                "undecodable": 1, "skipped": 0, "stopped_by": null,
                "unsupported_mnemonics": { "cpuid": 1 }
            },
            {
                "record": "skipped", "address": "0x1", "size": 2,
                "reason": "beyond_file"
            },
        ])
    );
}
