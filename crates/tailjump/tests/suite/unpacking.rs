/*
 * @file unpacking.rs
 * @brief Tests of unpacking a program.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Tests of unpacking a program.
//!
//! The engine has its own tests, and `cargo xtask matrix` runs it on the files
//! of UPX. These are about what the library adds: the report, the kernel, and
//! what a hostile program can make it spend.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tailjump::{
    AnalysisLimits, Outcome, RunLimit, RunOptions, UnpackOptions, UnpackVerdict, Unpacking, run,
    unpack,
};
use tailjump_elf::{Header, Segment};

use crate::build::{BASE, DATA, RWX, file, load};

/// @brief Address of the first instruction.
const CODE: u64 = BASE + DATA;

/// @brief Where the programs write code.
const HIDDEN: u32 = 0x40_3000;

/// @brief More than any of these programs should take, on a machine that is
/// busy.
const LONG: Duration = Duration::from_secs(60);

/// @brief Unpacks the program that [`program`] makes.
///
/// @param code The code.
///
/// @param options What it can take.
///
/// @return What was found.
fn result(code: &[u8], options: &UnpackOptions) -> Unpacking {
    let start = Instant::now();
    let found = unpack(&program(code), options).expect("it starts");
    assert!(start.elapsed() < LONG, "{:?}", start.elapsed());
    found
}

/// @brief Makes a program of one segment, which has 16 MiB of memory.
///
/// @param code The code.
///
/// @return The file.
fn program(code: &[u8]) -> Vec<u8> {
    let header = Header {
        e_entry: CODE,
        ..Header::default()
    };
    let segment = Segment {
        p_memsz: 16 << 20,
        ..load(DATA, code.len() as u64, RWX)
    };
    file(header, &[segment], code)
}

/// @brief Writes a program of nine bytes that ends with a code, and jumps to it.
///
/// @param code The code.
///
/// @return The packer.
fn packed(code: u8) -> Vec<u8> {
    let target = HIDDEN.to_le_bytes();
    let last = (HIDDEN + 8).to_le_bytes();
    [
        // mov rax, "mov eax, 60; mov bl, 0; nop"
        &b"\x48\xb8\xb8\x3c\0\0\0\xb3\0\x90"[..],
        // mov [HIDDEN], rax
        b"\x48\x89\x04\x25",
        &target,
        // mov dword [HIDDEN + 8], "mov dil, code; nop"
        b"\xc7\x04\x25",
        &last,
        &[0x40, 0xb7, code, 0x90],
        // mov word [HIDDEN + 12], "syscall"
        b"\x66\xc7\x04\x25",
        &(HIDDEN + 12).to_le_bytes(),
        b"\x0f\x05",
        // mov ecx, HIDDEN; jmp rcx
        b"\xb9",
        &target,
        b"\xff\xe1",
    ]
    .concat()
}

#[test]
fn a_packed_program_is_found_and_rebuilt() {
    let found = result(&packed(7), &UnpackOptions::default());
    let report = serde_json::to_value(&found).expect("plain data");
    let address = "0x403000";
    assert_eq!(report["schema"], "tailjump.unpack/1");
    let system = [&report["format"], &report["os"], &report["arch"]];
    assert_eq!(system, ["elf64", "linux", "x86-64"]);
    assert_eq!(
        report["verdict"],
        json!({ "kind": "confirmed", "candidate": 1, "address": address })
    );
    assert_eq!(report["outcome"], json!({ "kind": "exited", "code": 7 }));
    assert_eq!(report["packer_type"], "I");
    assert_eq!(report["no_file"], Value::Null);
    let candidate = &report["candidates"][0];
    assert_eq!(candidate["address"], address);
    assert_eq!(candidate["standing"], "confirmed");
    assert_eq!(candidate["branch"]["kind"], "jump");
    assert_eq!(candidate["layer"], 1);
    let names: Vec<_> = candidate["evidence"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|evidence| evidence["name"].as_str().expect("text"))
        .collect();
    assert_eq!(names, ["start_stack", "last_transition"]);
    assert_eq!(report["layers"][1]["written"], 14);
    assert_eq!(report["transitions"][0]["count"], 1);

    // The new file has the program, and needs no unpacking.
    let rebuilt = found.file.expect("a file");
    assert_eq!(report["file"]["entry"], address);
    assert_eq!(report["file"]["header"], "new");
    assert_eq!(report["file"]["size"], rebuilt.contents.len());
    assert!(report["file"]["warning"].is_string());
    assert!(report["file"].get("contents").is_none());
    let again = unpack(&rebuilt.contents, &UnpackOptions::default()).expect("it starts");
    assert_eq!(again.verdict, UnpackVerdict::NothingGenerated);
    assert_eq!(again.outcome, Outcome::Exited { code: 7 });
}

#[test]
fn the_program_sees_the_same_machine_as_when_it_runs() {
    // It ends with a byte that comes from the seed and from the clock:
    // sub rsp, 16; getrandom(rsp, 1, 0); rdtsc; xor [rsp], al;
    // movzx edi, byte [rsp]; mov eax, 60; syscall
    let mut hidden = b"\x48\x83\xec\x10\xb8\x3e\x01\0\0\x48\x89\xe7\xbe\x01\0\0\0\x31\xd2\x0f\x05\
        \x0f\x31\x30\x04\x24\x0f\xb6\x3c\x24\xb8\x3c\0\0\0\x0f\x05"
        .to_vec();
    hidden.resize(48, 0x90);
    // It is copied with vector registers, and the first write is in two pages.
    let target = HIDDEN + 0xff8;
    let copies = 3 * 18;
    let source = u32::try_from(CODE).expect("a low address") + copies + 7;
    let mut code = Vec::new();
    for offset in [0, 16, 32] {
        // movdqu xmm0, [source]; movdqu [target], xmm0
        code.extend(b"\xf3\x0f\x6f\x04\x25");
        code.extend((source + offset).to_le_bytes());
        code.extend(b"\xf3\x0f\x7f\x04\x25");
        code.extend((target + offset).to_le_bytes());
    }
    // mov ecx, target; jmp rcx
    code.push(0xb9);
    code.extend(target.to_le_bytes());
    code.extend(b"\xff\xe1");
    code.extend(hidden);

    let outcomes = [0, 1, 2].map(|seed| {
        let options = UnpackOptions {
            run: RunOptions {
                seed,
                ..RunOptions::default()
            },
            ..UnpackOptions::default()
        };
        let found = result(&code, &options);
        assert_eq!(found, result(&code, &options));
        let UnpackVerdict::Confirmed { address, .. } = found.verdict else {
            panic!("{:?}", found.verdict);
        };
        assert_eq!(address.0, u64::from(target));
        assert_eq!(found.layers[1].written, 48);
        assert_eq!(found.unknown_system_calls.total, 0);
        let ran = run(&program(&code), &options.run).expect("it starts");
        assert_eq!(found.outcome, ran.outcome);
        assert_eq!(found.instructions, ran.instructions);
        found.outcome
    });
    assert_ne!(outcomes[0], outcomes[1]);
    assert_ne!(outcomes[1], outcomes[2]);
}

#[test]
fn two_analyses_are_equal() {
    let analyse = || result(&packed(0), &UnpackOptions::default());
    assert_eq!(analyse(), analyse());
}

#[test]
fn only_what_was_asked_for_is_rebuilt() {
    let with = |entry| {
        let options = UnpackOptions {
            entry: Some(entry),
            ..UnpackOptions::default()
        };
        result(&packed(0), &options)
    };
    // The second instruction of the hidden program.
    let second = with(u64::from(HIDDEN) + 5);
    assert!(matches!(second.verdict, UnpackVerdict::Chosen { .. }));
    assert_eq!(second.file.expect("a file").entry.0, u64::from(HIDDEN) + 5);
    // The middle of the first one, where execution never is.
    let never = with(u64::from(HIDDEN) + 1);
    assert!(matches!(never.verdict, UnpackVerdict::Confirmed { .. }));
    assert!(!never.accepted && never.file.is_none());
    let reason = never.no_file.expect("a reason");
    assert!(reason.contains("did not arrive"), "{reason}");
}

/// @brief A file in memory that is written, cut to nothing, filled with zeros
/// and executed has no code that somebody wrote.
#[test]
fn a_file_in_memory_that_is_cut_was_not_written() {
    let target = HIDDEN.to_le_bytes();
    let program = |cut: bool| {
        let number: u32 = if cut { 77 } else { 39 };
        [
            // mov eax, 319 (memfd_create); mov edi, HIDDEN; xor esi, esi; syscall
            &b"\xb8\x3f\x01\0\0\xbf"[..],
            &target,
            b"\x31\xf6\x0f\x05",
            // mov ebx, eax; mov edi, eax; mov eax, 1; mov esi, CODE; mov edx, 4096
            b"\x89\xc3\x89\xc7\xb8\x01\0\0\0\xbe\0\x10\x40\0\xba\0\x10\0\0\x0f\x05",
            // ftruncate(ebx, 0) or getpid(), and the same with 4096
            b"\x89\xdf\x31\xf6\xb8",
            &number.to_le_bytes(),
            b"\x0f\x05\x89\xdf\xbe\0\x10\0\0\xb8",
            &number.to_le_bytes(),
            b"\x0f\x05",
            // mmap(0, 4096, 5, MAP_PRIVATE, ebx, 0)
            b"\x31\xff\xbe\0\x10\0\0\xba\x05\0\0\0\x41\xba\x02\0\0\0\x41\x89\xd8",
            b"\x45\x31\xc9\xb8\x09\0\0\0\x0f\x05",
            // add rax, 2048; jmp rax
            b"\x48\x05\0\x08\0\0\xff\xe0",
        ]
        .concat()
    };
    let mut code = program(false);
    code.resize(4096, 0x90);
    let kept = result(&code, &UnpackOptions::default());
    assert_eq!(kept.candidates.len(), 1, "{kept:?}");
    let mut code = program(true);
    code.resize(4096, 0x90);
    let cut = result(&code, &UnpackOptions::default());
    assert_eq!(cut.candidates, [], "{cut:?}");
}

#[test]
fn code_that_rewrites_itself_without_end_reaches_the_limit_of_layers() {
    // It copies itself to another page, and goes there and back:
    // lea rsi, [rip - 7]; mov rax, rsi; xor rax, 0x2000; mov rdi, rax;
    // mov ecx, 64; rep movsb; jmp rax
    let code = b"\x48\x8d\x35\xf9\xff\xff\xff\x48\x89\xf0\x48\x35\0\x20\0\0\x48\x89\xc7\xb9\x40\0\0\0\xf3\xa4\xff\xe0";
    let mut page = code.to_vec();
    page.resize(64, 0x90);
    let found = result(&page, &UnpackOptions::default());
    let limit = RunLimit::Layers;
    assert_eq!(found.outcome, Outcome::Limit { limit });
    assert!(found.layers.len() <= 50, "{}", found.layers.len());
}

/// @brief Writes a function that only returns and calls it, many times.
///
/// @param times How many.
///
/// @param dirty Bytes of memory that it fills before each one.
///
/// @return The program.
fn functions(times: u32, dirty: u32) -> Vec<u8> {
    let target = HIDDEN.to_le_bytes();
    let body = [
        // mov edi, HIDDEN + 4096; mov ecx, dirty; mov eax, ebx; rep stosb
        &b"\xbf"[..],
        &(HIDDEN + 4096).to_le_bytes(),
        b"\xb9",
        &dirty.to_le_bytes(),
        b"\x89\xd8\xf3\xaa",
        // mov byte [HIDDEN], 0xc3; mov eax, HIDDEN; call rax; dec ebx
        b"\xc6\x04\x25",
        &target,
        b"\xc3\xb8",
        &target,
        b"\xff\xd0\xff\xcb",
    ]
    .concat();
    let back = u8::try_from(body.len() + 2).expect("short").wrapping_neg();
    // mov ebx, times; the body; jnz; exit(0)
    let end = b"\xb8\x3c\0\0\0\x31\xff\x0f\x05";
    [
        &b"\xbb"[..],
        &times.to_le_bytes(),
        &body,
        &[0x75, back],
        end,
    ]
    .concat()
}

#[test]
fn thousands_of_candidates_are_counted_and_not_kept() {
    let options = UnpackOptions::default();
    let found = result(&functions(5000, 0), &options);
    assert_eq!(found.outcome, Outcome::Exited { code: 0 });
    assert_eq!(found.candidates.len(), options.limits.candidates);
    assert_eq!(found.dropped_candidates, 5000 - 64);

    let found = result(&functions(u32::MAX, 0), &options);
    let limit = RunLimit::Candidates;
    assert_eq!(found.outcome, Outcome::Limit { limit });
}

#[test]
fn snapshots_do_not_take_the_memory_of_the_program() {
    // It writes 128 pages before each candidate and has 300, so there is room
    // for one snapshot and not for four.
    let options = UnpackOptions {
        run: RunOptions {
            max_memory: 300 * 4096,
            ..RunOptions::default()
        },
        ..UnpackOptions::default()
    };
    let found = result(&functions(10, 128 * 4096), &options);
    assert_eq!(found.outcome, Outcome::Exited { code: 0 });
    assert_eq!(found.candidates.len(), 10);
    // And a program that needs more than there is ends for that reason.
    let found = result(&functions(10, 400 * 4096), &options);
    let limit = RunLimit::Memory;
    assert_eq!(found.outcome, Outcome::Limit { limit });
}

#[test]
fn a_program_that_does_not_fit_in_a_file_is_a_result() {
    let dump = AnalysisLimits {
        dump_bytes: 4096,
        ..AnalysisLimits::default()
    };
    let whole = AnalysisLimits::default();
    for (limits, max_file, limit) in [(dump, 1 << 20, "4096"), (whole, 1000, "1000")] {
        let options = UnpackOptions {
            limits,
            max_file,
            ..UnpackOptions::default()
        };
        let found = result(&packed(0), &options);
        assert!(found.accepted && found.file.is_none());
        let reason = found.no_file.expect("a reason");
        assert!(reason.contains(limit), "{reason}");
    }
}

#[test]
fn an_analysis_can_be_long_or_short() {
    // The hidden program is jmp $: mov word [HIDDEN], 0xfeeb; mov ecx; jmp rcx
    let target = HIDDEN.to_le_bytes();
    let code = [
        &b"\x66\xc7\x04\x25"[..],
        &target,
        b"\xeb\xfe\xb9",
        &target,
        b"\xff\xe1",
    ]
    .concat();
    let limits = AnalysisLimits {
        lookahead: 100_000,
        ..AnalysisLimits::default()
    };
    let options = UnpackOptions {
        limits,
        ..UnpackOptions::default()
    };
    let found = result(&code, &options);
    assert_eq!(found.outcome, Outcome::Settled);
    assert!(matches!(found.verdict, UnpackVerdict::Confirmed { .. }));
    // The clock is looked at too.
    let run = RunOptions {
        timeout: Duration::ZERO,
        ..RunOptions::default()
    };
    let found = result(
        &code,
        &UnpackOptions {
            run,
            ..UnpackOptions::default()
        },
    );
    let limit = RunLimit::Time;
    assert_eq!(found.outcome, Outcome::Limit { limit });
    assert_eq!(found.instructions, None);
}
