/*
 * @file packed.rs
 * @brief Small packed programs made here, and what the ELF strategies say of them.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Small packed programs made here, and what the ELF strategies say of them.

use tailjump_core::inst::Gpr;
use tailjump_core::machine::Budget;
use tailjump_elf::{Header, Part, Segment, write};
use tailjump_linux::syscalls::End;
use tailjump_unpack::{AnalysisLimits, Dump, Ending, Verdict};
use tailjump_unpack_elf::{ReuseHeader, SynthesizeHeader};

use crate::support::{Analysis, Machined, analyse, machine};

/// @brief Where the packed program is.
const OUTER: u64 = 0x40_0000;

/// @brief Where the hidden one goes.
pub const INNER: u64 = 0x50_0000;

/// @brief `xor ebp, ebp`, and `exit(9)`.
const PROGRAM: [u8; 14] = [
    0x31, 0xed, 0xb8, 0x3c, 0, 0, 0, 0xbf, 9, 0, 0, 0, 0x0f, 0x05,
];

/// @brief A loaded segment.
///
/// @param address Its address. The file offset is 0.
///
/// @param file Its size in the file.
///
/// @param memory Its size in memory.
///
/// @param flags Its permissions.
///
/// @return The program header.
pub fn load(address: u64, file: u64, memory: u64, flags: u32) -> Segment {
    Segment {
        p_type: 1,
        p_flags: flags,
        p_vaddr: address,
        p_paddr: address,
        p_filesz: file,
        p_memsz: memory,
        p_align: 4096,
        ..Segment::default()
    }
}

/// @brief The hidden file: one segment with the headers, the program and some
/// zeros after it in memory.
///
/// @return The file.
pub fn hidden() -> Vec<u8> {
    let start = 64 + 56;
    let size = start + PROGRAM.len() as u64;
    let header = Header {
        e_entry: INNER + start,
        e_phnum: 1,
        // Where a section table was, which is not in memory.
        e_shoff: 0x1234,
        e_shnum: 3,
        ..Header::default()
    };
    let part = Part {
        offset: start,
        bytes: &PROGRAM,
    };
    write(
        &header,
        &[load(INNER, size, size + 64, 5)],
        &[part],
        1 << 20,
    )
    .expect("valid")
}

/// @brief A file that copies the hidden one to its address, and jumps to an
/// address with some pushes before.
///
/// @param entry Where it jumps.
///
/// @param pushes How many.
///
/// @return The file.
fn packed(entry: u64, pushes: usize) -> Vec<u8> {
    let start = 64 + 2 * 56;
    let hidden = hidden();
    let address = |value: u64| u32::try_from(value).expect("small").to_le_bytes();
    // mov esi, source; mov edi, INNER; mov ecx, size; rep movsb
    let size = 5 + 5 + 5 + 2 + pushes + 5 + 2;
    let mut code = vec![0xbe];
    code.extend(address(OUTER + start + size as u64));
    code.push(0xbf);
    code.extend(address(INNER));
    code.push(0xb9);
    code.extend(address(hidden.len() as u64));
    code.extend([0xf3, 0xa4]);
    // push rax; mov eax, entry; jmp rax
    code.extend(vec![0x50; pushes]);
    code.push(0xb8);
    code.extend(address(entry));
    code.extend([0xff, 0xe0]);
    assert_eq!(code.len(), size);
    code.extend(hidden);
    let header = Header {
        e_entry: OUTER + start,
        e_phnum: 2,
        ..Header::default()
    };
    let total = start + code.len() as u64;
    let segments = [load(OUTER, total, total, 5), load(INNER, 0, 0x2000, 7)];
    let part = Part {
        offset: start,
        bytes: &code,
    };
    write(&header, &segments, &[part], 1 << 20).expect("valid")
}

/// @brief Analyses a machine.
///
/// @param machine The machine.
///
/// @return What was found.
fn run(machine: Machined) -> Analysis {
    analyse(machine, AnalysisLimits::default(), Budget::new(1 << 20))
}

/// @brief The names of the evidence of the only candidate.
///
/// @param analysis The analysis.
///
/// @return The names.
fn evidence(analysis: &Analysis) -> Vec<&'static str> {
    let [candidate] = &analysis.report.candidates[..] else {
        panic!("{:?}", analysis.report.candidates);
    };
    let evidence = candidate.evidence.iter();
    evidence.map(|found| found.signal.name).collect()
}

/// @brief The dump of the hidden program when it starts.
///
/// @return The dump.
pub fn dumped() -> Dump {
    let entry = run(machine(&packed(INNER + 120, 0))).entry;
    let session = entry.expect("a snapshot").dump().expect("small");
    session.dump().clone()
}

#[test]
fn a_program_that_starts_is_recognized() {
    let analysis = run(machine(&packed(INNER + 120, 0)));
    assert_eq!(
        evidence(&analysis),
        [
            "start_stack",
            "header_entry",
            "start_code",
            "last_transition"
        ]
    );
    let report = &analysis.report;
    assert_eq!(report.ending, Some(Ending::System(End::Exit { code: 9 })));
    assert_eq!(report.verdict, Verdict::Confirmed { candidate: 1 });
    let session = analysis.entry.expect("a snapshot").dump().expect("small");
    let file = session.rebuild(&ReuseHeader { limit: 1 << 20 });
    assert_eq!(file, Ok(hidden()));
    let file = session
        .rebuild(&SynthesizeHeader { limit: 1 << 20 })
        .expect("it fits");
    // The new file starts in the hidden program, and has nothing to unpack.
    let analysis = run(machine(&file));
    assert_eq!(analysis.report.verdict, Verdict::NothingGenerated);
    let end = Ending::System(End::Exit { code: 9 });
    assert_eq!(analysis.report.ending, Some(end));
}

#[test]
fn another_place_or_another_stack_say_less() {
    // After the first instruction, with a word more in the stack.
    let analysis = run(machine(&packed(INNER + 122, 1)));
    assert_eq!(evidence(&analysis), ["last_transition"]);
    assert!(matches!(
        analysis.report.verdict,
        Verdict::Inconclusive { .. }
    ));
}

/// @brief Changes the stack before the program runs, and looks for the evidence
/// about it.
///
/// @param change Receives the machine and the address of the stack.
///
/// @return Whether the stack is still one of a program that starts, and whether
/// `AT_ENTRY` says that it is the hidden one.
fn with_stack(change: impl FnOnce(&mut Machined, u64)) -> (bool, bool) {
    let mut machine = machine(&packed(INNER + 120, 0));
    let stack = machine.cpu().gpr(Gpr::Rsp);
    change(&mut machine, stack);
    let analysis = run(machine);
    let evidence = evidence(&analysis);
    (
        evidence.contains(&"start_stack"),
        evidence.contains(&"auxiliary_entry"),
    )
}

/// @brief Writes a word of the stack.
///
/// @param machine The machine.
///
/// @param address Its address.
///
/// @param value The value.
fn set(machine: &mut Machined, address: u64, value: u64) {
    let bytes = value.to_le_bytes();
    machine.space_mut().write(address, &bytes).expect("mapped");
}

/// @brief Finds an entry of the auxiliary vector.
///
/// @param machine The machine.
///
/// @param stack The address of the stack. The program has no arguments but its
/// name, and no environment.
///
/// @param kind The type of the entry.
///
/// @return Its address.
fn auxiliary(machine: &Machined, stack: u64, kind: u64) -> u64 {
    let mut entries = (0..40).map(|index| stack + 32 + index * 16);
    let entry = entries.find(|entry| {
        let mut found = [0; 8];
        machine.space().peek(*entry, &mut found).expect("mapped");
        u64::from_le_bytes(found) == kind
    });
    entry.expect("it is there")
}

#[test]
fn the_stack_is_checked_to_the_end() {
    assert_eq!(with_stack(|_, _| {}), (true, false));
    // argc, argv[0], 0, 0, and the auxiliary vector.
    let broken: [(u64, u64); 4] = [(0, 2), (0, u64::MAX), (8, 0x1000), (24, 0x1000)];
    for (offset, value) in broken {
        let change = |machine: &mut Machined, stack| set(machine, stack + offset, value);
        assert_eq!(with_stack(change), (false, false), "{offset} {value}");
    }
    // Another size of the page, and none.
    for (offset, value) in [(8, 8192), (0, 100)] {
        let change = |machine: &mut Machined, stack| {
            let entry = auxiliary(machine, stack, 6);
            set(machine, entry + offset, value);
        };
        assert_eq!(with_stack(change), (false, false), "{offset} {value}");
    }
    let odd = |machine: &mut Machined, stack| machine.cpu_mut().set_gpr(Gpr::Rsp, stack + 4);
    assert_eq!(with_stack(odd), (false, false));
    // A vector without an end.
    let endless = |machine: &mut Machined, stack: u64| {
        let start = stack - 0x4000;
        machine.cpu_mut().set_gpr(Gpr::Rsp, start);
        for pair in 0..100 {
            set(machine, start + 24 + pair * 16, 6);
            set(machine, start + 32 + pair * 16, 4096);
        }
    };
    assert_eq!(with_stack(endless), (false, false));
}

#[test]
fn the_entry_point_in_the_stack_counts_if_it_changed() {
    let declared = |machine: &mut Machined, stack: u64| {
        let entry = auxiliary(machine, stack, 9);
        set(machine, entry + 8, INNER + 120);
    };
    assert_eq!(with_stack(declared), (true, true));
}
