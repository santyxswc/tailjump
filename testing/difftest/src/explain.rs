/*
 * @file explain.rs
 * @brief The differences that were investigated, each with its reason.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The differences that were investigated, each with its reason.
//!
//! An entry is about one processor, the one that departs from what the
//! architecture says or from what the others do. Its condition is as narrow as
//! the reason allows, so that another difference in the same instruction is
//! still a failure. The list is printed in `docs/fidelity.md`.

use iced_x86::{OpKind, Register};

use crate::compare::Difference;
use crate::{Access, End, Exception, MachineState, Outcome, Subject, Vendor, layout};

/// @brief Two outcomes that differ in something that is defined.
#[derive(Debug, Clone, Copy)]
pub struct Disagreement<'a> {
    /// @brief The instruction and the state before it.
    pub subject: &'a Subject<'a>,
    /// @brief What the processor of the entry says.
    pub outcome: &'a Outcome,
    /// @brief What the other one says.
    pub other: &'a Outcome,
    /// @brief The differences that are not masked.
    pub differences: &'a [Difference],
}

/// @brief One entry of the list.
#[derive(Debug, Clone, Copy)]
pub struct Explanation {
    /// @brief Short name for the reports.
    pub id: &'static str,
    /// @brief Name of the processor that departs.
    pub processor: &'static str,
    /// @brief The vendor of the processor of the machine with which it happens.
    /// `None` if it does not depend on that. With another vendor the entry does
    /// not apply.
    pub vendor: Option<Vendor>,
    /// @brief The processors with which it was observed.
    pub seen: &'static [&'static str],
    /// @brief What it does.
    pub what: &'static str,
    /// @brief Why, and how it is known.
    pub why: &'static str,
    /// @brief Where it can be read.
    pub link: &'static str,
    /// @brief Tells whether a disagreement is this one, and nothing more.
    pub applies: fn(&Disagreement<'_>) -> bool,
}

/// @brief A line of the translator of Unicorn 2.1.5, in the commit that the
/// crate was made from.
macro_rules! translator {
    ($line:literal) => {
        concat!(
            "https://github.com/unicorn-engine/unicorn/blob/",
            "9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/translate.c#L",
            $line
        )
    };
}

/// @brief The manual of Intel.
const INTEL: &str =
    "https://www.intel.com/content/www/us/en/developer/articles/technical/intel-sdm.html";
/// @brief The manual of AMD, volume 3.
const AMD: &str = "https://docs.amd.com/v/u/en-US/24594_3.37";

/// @brief Where Unicorn turns MXCSR into the state of its operations.
const STATUS: &str = "https://github.com/unicorn-engine/unicorn/blob/\
     9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/fpu_helper.c#L1580";

/// @brief The machine where the tests were written.
const ZEN_3: &str = "AMD Zen 3 (family 25, model 80)";
/// @brief A machine of the CI, an EPYC 9V74.
const ZEN_4: &str = "AMD Zen 4 (family 25, model 17)";
/// @brief A machine of the CI, an EPYC 9V45.
const ZEN_5: &str = "AMD Zen 5 (family 26, model 2)";
/// @brief A machine of the CI, a Xeon 6975P-C.
const XEON_6: &str = "Intel Xeon 6 (family 6, model 173)";

/// @brief The list.
pub const EXPLANATIONS: &[Explanation] = &[
    Explanation {
        id: "encoding-too-long",
        processor: "emulator",
        vendor: None,
        seen: &[ZEN_3, XEON_6],
        what: "An instruction of more than 15 bytes is #UD.",
        why: "The processor raises #GP. The decoder says that the bytes are not an \
              instruction, without the reason. A program that is not looking for it \
              receives a signal in both cases, SIGILL and not SIGSEGV here. If the \
              processor cannot fetch the first 15 bytes it is a page fault.",
        link: AMD,
        applies: |d| {
            d.subject.too_long
                && d.outcome.end == End::Exception(Exception::InvalidOpcode)
                && (d.other.end == End::Exception(Exception::GeneralProtection)
                    || page_fault(d.other).is_some_and(|address| {
                        address.is_multiple_of(layout::PAGE)
                            && address.wrapping_sub(d.subject.before.cpu.rip) < 15
                    }))
                && d.differences == [Difference::End]
        },
    },
    Explanation {
        id: "operand-before-length",
        processor: "unicorn",
        vendor: None,
        seen: &[ZEN_3, XEON_6],
        what: "An instruction of more than 15 bytes can be a page fault of its operand, or \
               of its last bytes.",
        why: "The processor looks at the length first. The translator counts the bytes as \
              it reads them, and the immediate comes after the code that reads the \
              operand.",
        link: translator!(2148),
        applies: |d| {
            d.subject.too_long
                && page_fault(d.outcome).is_some()
                && matches!(
                    d.other.end,
                    End::Exception(Exception::GeneralProtection | Exception::InvalidOpcode)
                )
                && d.differences == [Difference::End]
        },
    },
    Explanation {
        id: "ignored-segment-prefix",
        processor: "unicorn",
        vendor: None,
        seen: &[ZEN_3, XEON_6],
        what: "A prefix 2E, 36, 3E or 26 after a prefix 64 or 65 cancels it.",
        why: "In 64-bit mode the prefixes of CS, SS, DS and ES do nothing, and the \
              processor still adds the base of FS or GS. The translator keeps only the \
              last prefix.",
        link: translator!(4876),
        applies: |d| {
            let prefixes = prefixes(d.subject);
            let last = prefixes.iter().rfind(|byte| is_segment(**byte));
            let base = match prefixes.iter().rfind(|byte| matches!(byte, 0x64 | 0x65)) {
                Some(0x64) => d.subject.before.cpu.fs_base,
                Some(_) => d.subject.before.cpu.gs_base,
                None => 0,
            };
            base != 0 && matches!(last, Some(0x26 | 0x2e | 0x36 | 0x3e))
        },
    },
    Explanation {
        id: "stack-fault-as-general-protection",
        processor: "unicorn",
        vendor: None,
        seen: &[ZEN_3, XEON_6],
        what: "An access with RSP or RBP to an address that is not canonical is #GP.",
        why: "The manual says #SS for the stack segment, and the processor does it. The \
              code that emulates paging only knows #GP.",
        link: "https://github.com/unicorn-engine/unicorn/blob/\
               9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/excp_helper.c#L403",
        applies: |d| {
            d.outcome.end == End::Exception(Exception::GeneralProtection)
                && d.other.end == End::Exception(Exception::StackFault)
                && d.differences == [Difference::End]
        },
    },
    Explanation {
        id: "read-before-write",
        processor: "unicorn",
        vendor: None,
        seen: &[ZEN_3, XEON_6],
        what: "When an instruction reads and writes an operand that is in two pages, the \
               first cannot be written and the second does not exist, the page fault is \
               about the second.",
        why: "The translator makes a read of the whole operand, and then a write. The \
              processor asks for permission to write from the beginning.",
        link: translator!(1482),
        applies: |d| {
            let (Some(address), Some(start)) = (page_fault(d.outcome), bit_address(d.subject, 0))
            else {
                return false;
            };
            page_fault(d.other) == Some(start)
                && start / layout::PAGE + 1 == address / layout::PAGE
                && address.is_multiple_of(layout::PAGE)
                && address - start < u64::from(d.subject.width() / 8)
        },
    },
    Explanation {
        id: "branch-to-not-canonical",
        processor: "unicorn",
        vendor: None,
        seen: &[ZEN_3, XEON_6],
        what: "`call`, `jmp` and `ret` to an address that is not canonical complete.",
        why: "The processor checks the destination before it changes anything, and the \
              instruction is #GP. The translator does not check it.",
        link: translator!(513),
        applies: |d| {
            matches!(d.subject.operation, "call" | "jmp" | "ret")
                && d.other.end == End::Exception(Exception::GeneralProtection)
                && d.outcome.end == End::Completed
                && !is_canonical(d.outcome.after.cpu.rip, 48)
        },
    },
    Explanation {
        id: "lock-neg-flags",
        processor: "unicorn",
        vendor: None,
        seen: &[ZEN_3, XEON_6],
        what: "`lock neg` computes the flags from the operand and not from the result.",
        why: "After the loop with the compare and exchange, the register that should have \
              the result has the old value.",
        link: translator!(5293),
        applies: |d| {
            d.subject.operation == "neg"
                && d.subject.instruction.has_lock_prefix()
                && matches!(d.differences, [Difference::Flags(_)])
        },
    },
    Explanation {
        id: "mov-immediate-rex-r",
        processor: "unicorn",
        vendor: None,
        seen: &[ZEN_3, XEON_6],
        what: "`mov` with an immediate (C6 /0 and C7 /0) and REX.R is #UD.",
        why: "The field of the ModRM byte is part of the opcode there, and the processor \
              ignores REX.R. The translator adds the bit and finds another opcode.",
        link: translator!(5973),
        applies: |d| {
            d.subject.operation == "mov"
                && matches!(opcode(d.subject)[..], [0xc6 | 0xc7, ..])
                && prefixes(d.subject)
                    .last()
                    .is_some_and(|byte| byte & 0xf4 == 0x44)
                && d.outcome.end == End::Exception(Exception::InvalidOpcode)
        },
    },
    Explanation {
        id: "test-alias",
        processor: "unicorn",
        vendor: None,
        seen: &[ZEN_3, XEON_6],
        what: "`test` in the encoding F6 /1 or F7 /1 is #UD, or an exception of its operand.",
        why: "The processor executes it as /0, which the manual of AMD documents. The \
              translator only knows /0. It reads the operand before it finds out, with an \
              address that lacks the size of the immediate if it is relative to RIP.",
        link: translator!(5229),
        applies: |d| {
            matches!(opcode(d.subject)[..], [0xf6 | 0xf7, modrm, ..] if modrm >> 3 & 7 == 1)
                && matches!(d.outcome.end, End::Exception(_))
        },
    },
    Explanation {
        id: "double-shift-relative-to-rip",
        processor: "unicorn",
        vendor: None,
        seen: &[ZEN_3, XEON_6],
        what: "`shld` and `shrd` with an immediate use the address before the right one if \
               it is relative to RIP.",
        why: "The address is relative to the end of the instruction. The translator \
              computes it before it reads the immediate, and does not count that byte.",
        link: translator!(6301),
        applies: |d| {
            matches!(d.subject.operation, "shld" | "shrd")
                && d.subject.instruction.is_ip_rel_memory_operand()
                && d.subject.instruction.op2_kind() == OpKind::Immediate8
        },
    },
    Explanation {
        id: "ret-immediate-sign",
        processor: "unicorn",
        vendor: None,
        seen: &[ZEN_3, XEON_6],
        what: "`ret` subtracts from RSP if its immediate is 8000 or more.",
        why: "The immediate is a number of bytes without a sign. The translator extends \
              its sign.",
        link: translator!(7106),
        applies: |d| {
            let (rsp, other) = (d.outcome.after.cpu.gpr[4], d.other.after.cpu.gpr[4]);
            d.subject.operation == "ret"
                && d.differences == [Difference::Register(4)]
                && other.wrapping_sub(rsp) == 0x1_0000
        },
    },
    Explanation {
        id: "bsf-as-tzcnt",
        processor: "unicorn",
        vendor: None,
        seen: &[ZEN_3, XEON_6],
        what: "`bsf` with a prefix F3 followed by a prefix F2 is executed as `tzcnt`, and \
               `bsr` as `lzcnt`.",
        why: "The last of the two decides, and F2 makes neither of them. The translator \
              only looks whether there is an F3.",
        link: translator!(7633),
        applies: |d| {
            matches!(d.subject.operation, "bsf" | "bsr")
                && prefixes(d.subject).contains(&0xf3)
                && d.outcome.end == End::Completed
                && d.other.end == End::Completed
        },
    },
    Explanation {
        id: "vector-alignment",
        processor: "unicorn",
        vendor: None,
        seen: &[ZEN_3],
        what: "An operand of 16 bytes can be at any address.",
        why: "All the instructions with one, except `movdqu`, are #GP if its address is \
              not a multiple of 16. The translator does two accesses of 8 bytes and never \
              checks it.",
        link: translator!(2923),
        applies: |d| {
            let mut operands = 0..d.subject.instruction.op_count();
            d.subject.instruction.memory_size().size() == 16
                && operands.any(|operand| {
                    d.subject
                        .address(operand)
                        .is_some_and(|address| !address.is_multiple_of(16))
                })
                && d.other.end == End::Exception(Exception::GeneralProtection)
                && d.outcome.end != d.other.end
        },
    },
    Explanation {
        id: "vector-in-two-accesses",
        processor: "unicorn",
        vendor: None,
        seen: &[ZEN_3],
        what: "When an operand of 16 bytes is in two pages and the second is a page fault, \
               the first 8 bytes were already copied.",
        why: "An instruction that fails changes nothing. It is the same translation in two \
              accesses of 8 bytes, and the second one is what fails.",
        link: translator!(2923),
        applies: |d| {
            let Some(address) = page_fault(d.outcome) else {
                return false;
            };
            let operands = 0..d.subject.instruction.op_count();
            let mut starts = operands.filter_map(|operand| d.subject.address(operand));
            let to = d.subject.instruction.op0_register();
            d.subject.instruction.memory_size().size() == 16
                && address.is_multiple_of(layout::PAGE)
                && !d.differences.is_empty()
                && starts.any(|start| {
                    (8..16).contains(&address.wrapping_sub(start))
                        && d.differences.iter().all(|difference| match difference {
                            Difference::Vector(number) => to.is_xmm() && to.number() == *number,
                            Difference::Memory(changed) => changed.wrapping_sub(start) < 8,
                            _ => false,
                        })
                })
        },
    },
    Explanation {
        id: "cmpxchg-upper-half",
        processor: "unicorn",
        vendor: None,
        seen: &[ZEN_3],
        what: "`cmpxchg` with 32 bits clears the upper half of the register that it does \
               not change: the destination if they are different, and RAX if they are equal.",
        why: "The processor writes only one of the two. QEMU corrected it later, with the \
              explanation that the other one must not be touched.",
        link: translator!(5747),
        applies: |d| {
            let half = |number: &usize, outcome: &Outcome| {
                outcome.after.cpu.gpr[*number] == d.subject.before.cpu.gpr[*number] & 0xffff_ffff
            };
            let kept = |number: &usize| {
                d.other.after.cpu.gpr[*number] == d.subject.before.cpu.gpr[*number]
            };
            d.subject.operation == "cmpxchg"
                && d.subject.width() == 32
                && matches!(d.differences, [Difference::Register(number)]
                    if half(number, d.outcome) && kept(number))
        },
    },
    Explanation {
        id: "vector-prefix-order",
        processor: "unicorn",
        vendor: None,
        seen: &[ZEN_3],
        what: "`movq` with the prefixes F3 and 66 stores the register instead of loading it.",
        why: "F3 is part of the opcode and 66 does nothing then. The translator looks for \
              66 first, and finds the instruction in the other direction.",
        link: translator!(3325),
        applies: |d| {
            let prefixes = prefixes(d.subject);
            d.subject.operation == "movd"
                && prefixes.contains(&0x66)
                && prefixes.contains(&0xf3)
                && matches!(opcode(d.subject)[..], [0x0f, 0x7e, ..])
        },
    },
    Explanation {
        id: "scalar-prefix-order",
        processor: "unicorn",
        vendor: None,
        seen: &[ZEN_3],
        what: "A scalar instruction with two of the prefixes 66, F3 and F2 is executed as \
               another one: that of two numbers, or that of the other size.",
        why: "The last of F2 and F3 decides, and 66 does nothing then. The translator \
              looks for 66, F3 and F2, in that order.",
        link: translator!(3325),
        applies: |d| {
            let prefixes = prefixes(d.subject);
            let last = prefixes.iter().rfind(|byte| matches!(byte, 0xf2 | 0xf3));
            let first = [0x66, 0xf3, 0xf2]
                .into_iter()
                .find(|byte| prefixes.contains(byte));
            matches!(d.subject.operation, "cvtsi2ss" | "divss" | "movss")
                && last.is_some_and(|last| first != Some(*last))
        },
    },
    Explanation {
        id: "floating-point-not-masked",
        processor: "unicorn",
        vendor: None,
        seen: &[ZEN_3],
        what: "A floating-point operation completes when MXCSR does not mask what it finds.",
        why: "It is #XM, and the result is not written. The functions that do the \
              operations only compute the result.",
        link: STATUS,
        applies: |d| {
            uses_mxcsr(d.subject)
                && d.outcome.end == End::Completed
                && d.outcome.after.cpu.mxcsr == d.subject.before.cpu.mxcsr
                && d.other.end == End::Exception(Exception::FloatingPoint)
        },
    },
    Explanation {
        id: "floating-point-flags",
        processor: "unicorn",
        vendor: None,
        seen: &[ZEN_3],
        what: "The floating-point operations do not add their exceptions to MXCSR.",
        why: "The functions that do the operations keep them in another place, and nothing \
              copies them. QEMU corrected it later.",
        link: STATUS,
        applies: |d| {
            uses_mxcsr(d.subject) && d.differences == [Difference::Mxcsr] && only_lacks_flags(d)
        },
    },
    Explanation {
        id: "flush-to-zero",
        processor: "unicorn",
        vendor: None,
        seen: &[ZEN_3],
        what: "A division gives a denormal result when MXCSR asks for zero.",
        why: "The bit is copied to the state of x87, and not to that of SSE. QEMU \
              corrected it later.",
        link: STATUS,
        applies: |d| {
            let smallest = if is_double(d.subject) {
                1 << 52
            } else {
                1 << 23
            };
            d.subject.operation == "divss"
                && d.subject.before.cpu.mxcsr & 1 << 15 != 0
                && (1..=smallest).contains(&magnitude(d.subject, &d.outcome.after))
                && magnitude(d.subject, &d.other.after) == 0
                && only_the_result(d)
        },
    },
    Explanation {
        id: "nan-of-two",
        processor: "unicorn",
        vendor: None,
        seen: &[ZEN_3],
        what: "A division of a NaN by another one can give the second.",
        why: "With SSE it is always the first. With x87 it is the one with the larger \
              fraction, and the function that chooses only knows that rule.",
        link: "https://github.com/unicorn-engine/unicorn/blob/\
               9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/fpu/\
               softfloat-specialize.inc.c#L437",
        applies: |d| {
            let quiet: u64 = if is_double(d.subject) {
                0x7ff8 << 48
            } else {
                0x7fc0 << 16
            };
            let first = magnitude(d.subject, d.subject.before);
            let (result, other) = (
                magnitude(d.subject, &d.outcome.after),
                magnitude(d.subject, &d.other.after),
            );
            d.subject.operation == "divss"
                && first > quiet & quiet << 1
                && other == first | quiet
                && result & quiet == quiet
                && only_the_result(d)
        },
    },
    Explanation {
        id: "scas-with-both-repeats",
        processor: "unicorn",
        vendor: None,
        seen: &[ZEN_3, XEON_6],
        what: "`scas` and `cmps` with the prefixes F2 and F3 are always `repne`.",
        why: "The last of the two decides. The translator looks for F2 first.",
        link: translator!(6974),
        applies: |d| {
            let prefixes = prefixes(d.subject);
            compares_strings(d.subject)
                && prefixes.contains(&0xf2)
                && prefixes.contains(&0xf3)
                && d.differences == [Difference::Rip]
        },
    },
    Explanation {
        id: "scas-flags-with-both-repeats",
        processor: "unicorn",
        vendor: Some(Vendor::Intel),
        seen: &[XEON_6],
        what: "The same where the processor stops after an iteration that is not the last. \
               Unicorn has ended and has set the flags, and the processor has not.",
        why: "It is the entry before this one together with \
              `scas-flags-between-iterations`. It was not observed with `cmps` either.",
        link: translator!(6974),
        applies: |d| {
            let (before, other) = (&d.subject.before.cpu, &d.other.after.cpu);
            let prefixes = prefixes(d.subject);
            compares_strings(d.subject)
                && prefixes.contains(&0xf2)
                && prefixes.contains(&0xf3)
                && d.other.end == End::Completed
                && other.rip == before.rip
                && other.rflags == before.rflags
                && matches!(d.differences, [Difference::Rip, Difference::Flags(_)])
        },
    },
    Explanation {
        id: "branch-operand-read",
        processor: "unicorn",
        vendor: Some(Vendor::Amd),
        seen: &[ZEN_3],
        what: "`call` and `jmp` with the prefix 66 read 8 bytes of memory, which can be a \
               page fault, and use 2 of them.",
        why: "A processor of AMD reads 2, and one of Intel uses the 8. The translator \
              does half of each.",
        link: translator!(5466),
        applies: |d| {
            has_operand_size(d.subject)
                && page_fault(d.outcome).is_some()
                && d.other.end == End::Completed
                && d.other.after.cpu.rip <= 0xffff
                && d.subject.instruction.op0_kind() == OpKind::Memory
        },
    },
    Explanation {
        id: "unicorn-branch-operand-size",
        processor: "unicorn",
        vendor: None,
        seen: &[ZEN_3, XEON_6],
        what: "The prefix 66 makes `call`, `jmp`, `jcc`, `loop` and `ret` use 16 bits of \
               the destination.",
        why: "AMD documents it, and its processors do it. Intel documents that the prefix \
              is ignored, and its processors do that. The decoder of the project follows \
              Intel, and so does the emulator.",
        link: AMD,
        applies: branch_with_operand_size,
    },
    Explanation {
        id: "native-branch-operand-size",
        processor: "native",
        vendor: Some(Vendor::Amd),
        seen: &[ZEN_3],
        what: "The same on a processor of AMD.",
        why: "It is needed to compare it with an implementation that follows Intel.",
        link: AMD,
        applies: branch_with_operand_size,
    },
    Explanation {
        id: "repeat-with-32-bit-registers",
        processor: "native",
        vendor: Some(Vendor::Intel),
        seen: &[XEON_6],
        what: "A repeat with the prefix 67 that does no iteration, because ECX is 0 or \
               because of an exception, clears the upper halves of RCX and of the \
               pointers of `movs` and `stos`.",
        why: "Nothing should change without an iteration, and with a processor of AMD \
              nothing does. For ECX = 0 it is known from KVM, which imitates it. After \
              an exception it was only measured. The emulator does what AMD does.",
        link: "https://github.com/torvalds/linux/commit/428e3d08574b",
        applies: |d| {
            let registers: &[usize] = match d.subject.operation {
                "movs" => &[1, 6, 7],
                "stos" => &[1, 7],
                _ => &[1],
            };
            let (before, after) = (&d.subject.before.cpu.gpr, &d.outcome.after.cpu.gpr);
            let nothing_done = before[1].trailing_zeros() >= 32 || d.outcome.end.is_fault();
            d.subject.repeats()
                && prefixes(d.subject).contains(&0x67)
                && nothing_done
                && d.differences.iter().all(|difference| {
                    matches!(difference, Difference::Register(number)
                        if registers.contains(number)
                            && after[*number] == before[*number] & 0xffff_ffff
                            && d.other.after.cpu.gpr[*number] == before[*number])
                })
        },
    },
    Explanation {
        id: "scas-flags-between-iterations",
        processor: "native",
        vendor: Some(Vendor::Intel),
        seen: &[XEON_6],
        what: "When a repeated `scas` or `cmps` stops after an iteration that is not the \
               last, the flags are still those from before the instruction.",
        why: "The manual says it of a fault in the middle (volume 2, REP): the flags are \
              restored, because the instruction does not read them when it continues. \
              The stop after each iteration shows the same. They are right when it ends. A \
              processor of AMD, and the emulator, update them in every iteration. It was \
              observed with `scas`. The manual says the same of `cmps`.",
        link: INTEL,
        applies: |d| {
            let (before, after) = (&d.subject.before.cpu, &d.outcome.after.cpu);
            compares_strings(d.subject)
                && d.subject.repeats()
                && d.outcome.end == End::Completed
                && after.rip == before.rip
                && after.rflags == before.rflags
                && matches!(d.differences, [Difference::Flags(_)])
        },
    },
    Explanation {
        id: "call-writes-before-it-fails",
        processor: "native",
        vendor: Some(Vendor::Intel),
        seen: &[XEON_6],
        what: "An indirect `call` to an address that is not canonical is #GP, with RSP \
               as it was, but the return address is already in the 8 bytes below it.",
        why: "The processor writes the return address and then checks the destination. \
              One of AMD leaves the memory alone, and so does the emulator.",
        link: INTEL,
        applies: |d| {
            let slot = d.subject.before.cpu.gpr[4].wrapping_sub(8);
            let length = d.subject.instruction.len() as u64;
            let next = d.subject.before.cpu.rip.wrapping_add(length);
            let written = d.outcome.after.memory.read(slot, 8);
            d.subject.operation == "call"
                && d.outcome.end == End::Exception(Exception::GeneralProtection)
                && d.subject.value(0).is_some_and(|to| !is_canonical(to, 48))
                && written.is_some_and(|bytes| bytes == next.to_le_bytes())
                && d.differences.iter().all(|difference| {
                    matches!(difference, Difference::Memory(address)
                        if address.wrapping_sub(slot) < 8)
                })
        },
    },
    Explanation {
        id: "native-movsxd-operand-read",
        processor: "native",
        vendor: Some(Vendor::Amd),
        seen: &[ZEN_3],
        what: "`movsxd` with a destination of 16 bits reads 4 bytes of memory, and a page \
               fault can be about the last two.",
        why: "The manual of Intel gives it an operand of 16 bits, and so do the decoder of \
              the project and the emulator. The result is the same.",
        link: INTEL,
        applies: movsxd_reads_four_bytes,
    },
    Explanation {
        id: "unicorn-movsxd-operand-read",
        processor: "unicorn",
        vendor: None,
        seen: &[ZEN_3, XEON_6],
        what: "The same in Unicorn.",
        why: "It is needed to compare it with an implementation that follows Intel.",
        link: translator!(8395),
        applies: movsxd_reads_four_bytes,
    },
    Explanation {
        id: "offset-not-canonical",
        processor: "native",
        vendor: Some(Vendor::Amd),
        seen: &[ZEN_3],
        what: "An access with FS or GS is #GP if the offset is not canonical, even if the \
               sum with the base is.",
        why: "The manual defines the check for the sum. It was measured on an AMD Zen 3: \
              with the base 6E81971F8D62 the offset FFFF777035EA19AB is #GP and \
              FFFF877035EA19AB is a page fault. The sum is an address of the kernel in \
              every case, so what changes is only the kind of exception.",
        link: INTEL,
        applies: |d| {
            let base = segment_base(d.subject);
            let operands = 0..d.subject.instruction.op_count();
            let mut addresses = operands.filter_map(|operand| bit_address(d.subject, operand));
            base != 0
                && d.outcome.end == End::Exception(Exception::GeneralProtection)
                && page_fault(d.other).is_some()
                && d.differences == [Difference::End]
                && addresses.any(|address| {
                    is_canonical(address, 48) && !is_canonical(address.wrapping_sub(base), 48)
                })
        },
    },
    Explanation {
        id: "cmps-operand-order",
        processor: "native",
        vendor: Some(Vendor::Amd),
        seen: &[ZEN_4, ZEN_5],
        what: "When neither operand of `cmps` can be read, the exception is about RSI and \
               not about RDI.",
        why: "The manuals do not say which operand is read first, and it depends on the \
              model. AMD Zen 3 (family 25, models 1 and 80) reports RDI in every form, and \
              so do Intel Xeon 6, Unicorn and the emulator. AMD Zen 4 reports RSI only in \
              `repe cmpsb`: in the 10,000 cases of the CI, in the 16 with that form and \
              two operands that fail in different ways, and in no other. AMD Zen 5 \
              reports RSI in `cmpsb` without a prefix, and its other forms were not seen \
              yet. The entry is for every form, because the model is not known here. The \
              machine where the tests were written is a Zen 3, so they use the results \
              of the reports.",
        link: AMD,
        applies: |d| {
            let reports = |outcome: &Outcome, operand| {
                read_fault(d.subject, operand).is_some_and(|end| outcome.end.agrees(end))
            };
            d.subject.operation == "cmps"
                && !d.subject.too_long
                && d.differences == [Difference::End]
                && reports(d.outcome, 0)
                && reports(d.other, 1)
        },
    },
    Explanation {
        id: "wide-addresses",
        processor: "native",
        vendor: None,
        seen: &[],
        what: "Addresses that need more than 48 bits are canonical.",
        why: "The processor and the kernel use five levels of page tables, with addresses \
              of 57 bits. The first line of the report says so. The other implementations \
              have 48.",
        link: INTEL,
        applies: |d| {
            let wide = |address| is_canonical(address, 57) && !is_canonical(address, 48);
            let refused = matches!(
                d.other.end,
                End::Exception(Exception::GeneralProtection | Exception::StackFault)
            );
            refused
                && (page_fault(d.outcome).is_some_and(wide)
                    || d.outcome.end == End::Completed && wide(d.outcome.after.cpu.rip))
        },
    },
];

/// @brief Tells whether an instruction is a floating-point operation.
///
/// @param subject The instruction.
///
/// @return Whether it reads MXCSR. A copy does not.
fn uses_mxcsr(subject: &Subject<'_>) -> bool {
    matches!(subject.operation, "cvtsi2ss" | "divss" | "ucomiss")
}

/// @brief Tells whether the numbers of a scalar instruction have 64 bits.
///
/// @param subject The instruction, which has F2 or F3 in its opcode.
///
/// @return Whether they do.
fn is_double(subject: &Subject<'_>) -> bool {
    let prefixes = prefixes(subject);
    prefixes.iter().rfind(|byte| matches!(byte, 0xf2 | 0xf3)) == Some(&0xf2)
}

/// @brief The number in the first operand of a scalar instruction, without its
/// sign.
///
/// @param subject The instruction. The operand is a vector register.
///
/// @param state Where to read it.
///
/// @return The bits.
fn magnitude(subject: &Subject<'_>, state: &MachineState) -> u64 {
    let number = subject.instruction.op0_register().number();
    let value = state.cpu.xmm.get(number).copied().unwrap_or_default();
    let unused = if is_double(subject) { 65 } else { 97 };
    u64::try_from(value << unused >> unused).unwrap_or_default()
}

/// @brief Tells whether the first operand is different, and nothing else but the
/// exceptions in MXCSR.
///
/// @param d The disagreement.
///
/// @return Whether it is so.
fn only_the_result(d: &Disagreement<'_>) -> bool {
    let to = d.subject.instruction.op0_register().number();
    d.differences.iter().all(|difference| match difference {
        Difference::Vector(number) => *number == to,
        Difference::Mxcsr => only_lacks_flags(d),
        _ => false,
    })
}

/// @brief Tells whether MXCSR is as before the instruction, and the other
/// processor only added exceptions.
///
/// @param d The disagreement.
///
/// @return Whether it is so.
fn only_lacks_flags(d: &Disagreement<'_>) -> bool {
    let before = d.subject.before.cpu.mxcsr;
    let other = d.other.after.cpu.mxcsr;
    d.outcome.after.cpu.mxcsr == before && other & before == before && (other ^ before) & !0x3f == 0
}

/// @brief The exception of reading an operand.
///
/// @param subject The instruction.
///
/// @param operand Index of the operand.
///
/// @return The exception, or `None` if it can be read or is not in memory. A
/// page fault is about the first byte that cannot be read.
fn read_fault(subject: &Subject<'_>, operand: u32) -> Option<End> {
    let start = subject.address(operand)?;
    let bytes = (0..u64::from(subject.width() / 8)).map(|offset| start.wrapping_add(offset));
    let address = bytes
        .clone()
        .find(|address| subject.before.memory.read(*address, 1).is_none())?;
    let exception = if bytes.clone().all(|address| is_canonical(address, 48)) {
        Exception::PageFault {
            address,
            access: Some(Access::Read),
        }
    } else {
        Exception::GeneralProtection
    };
    Some(End::Exception(exception))
}

/// @brief The base that is added to the address of an operand.
///
/// @param subject The instruction.
///
/// @return The base of FS or GS, or 0.
fn segment_base(subject: &Subject<'_>) -> u64 {
    match subject.instruction.memory_segment() {
        Register::FS => subject.before.cpu.fs_base,
        Register::GS => subject.before.cpu.gs_base,
        _ => 0,
    }
}

/// @brief The address of an operand, with what a bit offset adds to it.
///
/// @param subject The instruction.
///
/// @param operand Number of the operand.
///
/// @return The address, or `None` if the operand is not in memory. With the
/// prefix 67 the sum has 32 bits, before the base of the segment.
fn bit_address(subject: &Subject<'_>, operand: u32) -> Option<u64> {
    let address = subject.address(operand)?;
    let distance = bit_displacement(subject);
    if distance == 0 {
        return Some(address);
    }
    let base = segment_base(subject);
    let offset = address.wrapping_sub(base).wrapping_add(distance);
    let short = prefixes(subject).contains(&0x67);
    Some(base.wrapping_add(if short { offset & 0xffff_ffff } else { offset }))
}

/// @brief The distance that `bt`, `btr` and `bts` add to the address of its operand.
///
/// @param subject The instruction.
///
/// @return The bytes, or 0 if the bit offset is not in a register.
fn bit_displacement(subject: &Subject<'_>) -> u64 {
    let width = subject.width();
    let tests_bits = matches!(subject.operation, "bt" | "btr" | "bts");
    if !tests_bits || subject.instruction.op1_kind() != OpKind::Register {
        return 0;
    }
    let unused = 64 - width;
    let bit = subject.value(1).unwrap_or_default() << unused;
    let units = (bit.cast_signed() >> unused) >> width.trailing_zeros();
    units.cast_unsigned().wrapping_mul(u64::from(width / 8))
}

/// @brief Tells whether a branch did what AMD documents for the prefix 66, and
/// the other processor something else.
///
/// @param d The disagreement.
///
/// @return Whether the destination has 16 bits, the immediate two bytes less, or
/// the return address, which `call` could not write, another size.
fn branch_with_operand_size(d: &Disagreement<'_>) -> bool {
    let (rip, other) = (d.outcome.after.cpu.rip, d.other.after.cpu.rip);
    let pushes = |outcome| {
        page_fault(outcome).is_some_and(|address| {
            (1..=8).contains(&d.subject.before.cpu.gpr[4].wrapping_sub(address))
        })
    };
    let start = d.subject.before.cpu.rip;
    let length = d.subject.instruction.len() as u64;
    let fetches_past = |outcome| {
        page_fault(outcome).is_some_and(|address| {
            address.is_multiple_of(layout::PAGE) && address.wrapping_sub(start) < length
        })
    };
    has_operand_size(d.subject)
        && (rip <= 0xffff
            || rip.wrapping_add(2) == other
            // The immediate has two bytes less, so it can be short enough.
            || d.subject.too_long
                && d.outcome.end != End::Exception(Exception::GeneralProtection)
            // The same, in the last bytes of a page: the other one needs the next.
            || d.outcome.end == End::Completed && fetches_past(d.other)
            || d.subject.operation == "call" && (pushes(d.outcome) || pushes(d.other)))
}

/// @brief Tells whether `movsxd` failed because of two bytes that the other
/// processor did not read.
///
/// @param d The disagreement.
///
/// @return Whether the destination has 16 bits and the page fault is about the
/// third or the fourth byte of the source.
fn movsxd_reads_four_bytes(d: &Disagreement<'_>) -> bool {
    let start = d.subject.address(1);
    let fault = page_fault(d.outcome);
    matches!(opcode(d.subject)[..], [0x63, ..])
        && d.subject.width() == 16
        && d.other.end == End::Completed
        && start
            .zip(fault)
            .is_some_and(|(start, address)| matches!(address.wrapping_sub(start), 2 | 3))
}

/// @brief Tells whether the prefix 66 of a branch means something for AMD.
///
/// @param subject The instruction.
///
/// @return Whether it is a near branch with the prefix and without REX.W.
fn has_operand_size(subject: &Subject<'_>) -> bool {
    let prefixes = prefixes(subject);
    let wide = prefixes.last().is_some_and(|byte| byte & 0xf8 == 0x48);
    let branches = matches!(subject.operation, "call" | "jcc" | "jmp" | "loop" | "ret");
    branches && prefixes.contains(&0x66) && !wide
}

/// @brief Tells whether a repeat of the instruction depends on ZF.
///
/// @param subject The instruction.
///
/// @return Whether it is one of the two string instructions that compare.
fn compares_strings(subject: &Subject<'_>) -> bool {
    matches!(subject.operation, "cmps" | "scas")
}

/// @brief The bytes of the instruction, divided.
///
/// @param subject The instruction.
///
/// @return The prefixes, REX among them, and the rest from the opcode on.
fn split(subject: &Subject<'_>) -> (Vec<u8>, Vec<u8>) {
    let is_prefix = |byte: &u8| {
        is_segment(*byte) || matches!(byte, 0x40..=0x4f | 0x66 | 0x67 | 0xf0 | 0xf2 | 0xf3)
    };
    // The instruction can continue in a page that is not mapped.
    let bytes = (0..subject.instruction.len() as u64).map_while(|offset| {
        let address = subject.before.cpu.rip.wrapping_add(offset);
        subject.before.memory.read(address, 1)?.first().copied()
    });
    let mut prefixes: Vec<u8> = bytes.collect();
    let end = prefixes.iter().position(|byte| !is_prefix(byte));
    let rest = prefixes.split_off(end.unwrap_or(prefixes.len()));
    (prefixes, rest)
}

/// @brief The prefixes of the instruction.
///
/// @param subject The instruction.
///
/// @return All of them, in order, REX among them.
fn prefixes(subject: &Subject<'_>) -> Vec<u8> {
    split(subject).0
}

/// @brief The instruction without its prefixes.
///
/// @param subject The instruction.
///
/// @return The bytes from the opcode on.
fn opcode(subject: &Subject<'_>) -> Vec<u8> {
    split(subject).1
}

/// @brief Tells whether a byte is a segment prefix.
///
/// @param byte The byte.
///
/// @return Whether it is one of the six.
const fn is_segment(byte: u8) -> bool {
    matches!(byte, 0x26 | 0x2e | 0x36 | 0x3e | 0x64 | 0x65)
}

/// @brief The address of a page fault.
///
/// @param outcome How the step ended.
///
/// @return The address, or `None` if it was not a page fault.
const fn page_fault(outcome: &Outcome) -> Option<u64> {
    match outcome.end {
        End::Exception(Exception::PageFault { address, .. }) => Some(address),
        _ => None,
    }
}

/// @brief Tells whether the high bits of an address are all equal.
///
/// @param address The address.
///
/// @param bits How many bits addresses have.
///
/// @return Whether it is canonical.
const fn is_canonical(address: u64, bits: u32) -> bool {
    let unused = 64 - bits;
    (address << unused).cast_signed() >> unused == address.cast_signed()
}

/// @brief Looks for the reason of a disagreement.
///
/// @param vendor The vendor of the processor of the machine, if it takes part.
///
/// @param sides The name of each processor, with the disagreement seen from it.
///
/// @return The first entry that applies to one of the two.
#[must_use]
pub fn explain(
    vendor: Option<Vendor>,
    sides: &[(&str, Disagreement<'_>); 2],
) -> Option<&'static Explanation> {
    let here = |entry: &&Explanation| entry.vendor.is_none() || entry.vendor == vendor;
    EXPLANATIONS.iter().filter(here).find(|entry| {
        let mut sides = sides.iter();
        sides.any(|(name, seen)| *name == entry.processor && (entry.applies)(seen))
    })
}
