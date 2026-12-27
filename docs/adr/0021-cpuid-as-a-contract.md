---
status: accepted
date: 2026-12-27
---

# Announce an old processor, and hold the program to it

## Context and Problem Statement

A program asks the processor what it has, with `cpuid`, and the kernel tells it the same in the auxiliary vector. The C library chooses its functions with the answer, and hostile programs look in it for an emulator.

The emulator executes a small part of x86-64. Which processor does it say that it is, and what happens when a program executes an instruction that this processor does not have?

## Decision Drivers

* What is announced decides which instructions a program uses. Each extension more is work, and a place for errors.
* An answer that contradicts another one is a sign of an emulator that costs nothing to look for.
* If the emulator lacks an instruction, the analyst has to know. If the processor lacks it, the program has to receive `SIGILL`, because that can be what it is testing.

## Considered Options

1. A real processor with SSE2 and nothing later, and three classes of instruction
2. A current processor, and stop at what is missing
3. Exactly the list of what the emulator executes, without a model behind it

## Decision Outcome

Chosen option: "A real processor with SSE2 and nothing later". It is the first generation of the AMD Athlon 64: family 15, model 4, stepping 8. `cpuid` gives the vendor, the name, the caches and the features of that model. No bit says that there is a hypervisor. Two features are left out, 3DNow! and its extensions, which later processors do not have either.

An instruction is in one of three classes:

| Class | What happens |
| --- | --- |
| The emulator executes it | It is executed |
| The announced processor does not have it: AVX, BMI, `rdrand`, `xgetbv` | `#UD`, and Linux sends `SIGILL` |
| The announced processor has it and the emulator does not: floating point | The run stops with exit code 6 |

The decoder knows the extension of each instruction, so it decides the class. Two encodings do something else in an old processor instead of failing, and here too: `tzcnt` and `lzcnt` are `bsf` and `bsr`, and the instructions of shadow stacks are `nop`.

`AT_HWCAP` is EDX of leaf 1, as in Linux, `AT_HWCAP2` is 0 and `AT_PLATFORM` is `x86_64`.

### What was measured

The hypothesis was that announcing little reduces what a C library needs. It holds:

* musl does not ask. Its static programs use SSE2 because every x86-64 processor has it.
* glibc asks, and in a current processor its static programs use AVX2 and BMI. With this one they need nothing beyond SSE2: 11 instructions more than those of musl, such as `pmovmskb` and `xadd`. With them, the static programs of glibc that were tried run to their end.

### Consequences

* Good, because what a program can use without a warning is a closed list, and small.
* Good, because a program that tests for AVX by executing it gets the same answer as from `cpuid`.
* Bad, because a program compiled for a newer processor ends with `SIGILL`, as in the old one. The report has the address and `invalid_opcode`.
* Bad, because a processor of 2004 under Linux 6.18 is unusual, and a sample can refuse to run there. It cannot be told from a real one by contradictions between the answers, but it can by its age.
* Bad, because the processor is one of AMD in a detail where it is not imitated: a near branch with the prefix 66 is read as the processors of Intel do. Compilers do not write it.

### Confirmation

`crates/tailjump-core/tests/suite/processor.rs` has the leaves, and `crates/tailjump-decode-iced/tests/suite` the class of each extension. `crates/tailjump/tests/suite/execution.rs` executes three instructions that are not announced and expects `SIGILL`. `docs/support/x86-64-linux.md` is made from the same constants. `samples/run.sh` runs static programs of glibc.

## Pros and Cons of the Options

### A current processor

* Good, because it looks like the machine of a victim.
* Bad, because the C library would choose AVX2 at once, and every program would stop there.

### Exactly what the emulator executes

* Good, because nothing that is announced is missing.
* Bad, because no such processor exists: one with SSE2 has floating point. A single comparison finds it.
