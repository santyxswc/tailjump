---
status: accepted
date: 2026-12-24
---

# Limit 1.0 to 64-bit Linux ELF files and raw shellcode on x86-64

## Context and Problem Statement

An emulator has no natural end. There is always another instruction set extension, another system call, another file format and another packer. A tool that accepts everything and handles part of it badly is worse than one that says no, because its user cannot tell a result from an accident.

The first target is known in some detail. Measured on 2026-12-24 on the author's own sample programs, packed with UPX 3.96, 4.2.4, 5.0.0 and 5.3.1:

* All the unpacking stubs together use 69 distinct mnemonics, and all of them are integer instructions: no SSE, no x87, no `cpuid`, no `rdtsc`.
* A stub makes 16 to 25 system calls in a static binary and 27 to 36 in a dynamic one.
* A "hello world" linked statically with glibc executed `cpuid`, `xgetbv`, AVX2 and BMI instructions, and the dynamic loader makes heavy use of `rdtsc`, `xsavec` and `cpuid`.
* musl uses x87 to print a floating-point number.

Unpacking therefore needs far less of the processor than running the program that comes out.

What does 1.0 analyze, and what does it refuse?

## Decision Drivers

* Every supported feature has to be checked against a reference, so each one has a lasting cost.
* The limits must be stated before a user meets them, and meeting one must produce a specific answer.
* The scope should follow what was measured, not what seems common.
* Supporting a feature must not require giving up the safety properties of the tool, such as having no `unsafe` code.

## Considered Options

1. 64-bit Linux ELF files and raw shellcode for x86-64, with named non-goals
2. ELF and PE files from the first stable version
3. A general malware sandbox that runs whole programs with their libraries

## Decision Outcome

Chosen option: "64-bit Linux ELF files and raw shellcode for x86-64, with named non-goals".

1.0 analyzes:

* **Static 64-bit ELF files for Linux x86-64**, position-independent or not. Unpacking only needs the stub to be emulated, so a static program can be unpacked even when the emulator cannot run the program itself to its end.
* **Dynamic ELF files, up to the hand-over to the dynamic loader.** At that instant the original image is in memory, and the analysis stops there.
* **Raw x86-64 Linux shellcode**, with a report of the system calls it makes and their decoded arguments.

The tool itself runs on Linux, on x86-64 and arm64. No instruction of the sample is executed natively, so the host does not have to be an x86-64 machine.

These are not goals of 1.0:

| Not in 1.0 | Reason |
| --- | --- |
| PE files for Windows and Mach-O files for macOS | Each needs its own loader and its own simulated system. See [ADR 0008](0008-one-platform-now-seams-for-the-others.md) |
| 32-bit code and `int 0x80` | A second decoding mode and a second system call table |
| Threads, `fork` and signal delivery | They need a scheduler and more than one execution context |
| x87 and AVX | The stubs do not use them. A program that does stops with "unsupported instruction" |
| Running dynamic programs past the loader | The loader depends on instructions outside the supported set |
| Packers of types IV to VI of the taxonomy in "SoK: Deep Packer Inspection" (2015) | Their unpacking code is interleaved with the program, or the program is revealed in fragments, so no single instant has the whole image in memory |
| Protectors based on virtualization | The original instructions never exist in memory |
| A just-in-time compiler | It needs memory that is writable and executable, and `unsafe` code. See [ADR 0004](0004-no-std-and-no-unsafe-for-what-touches-the-sample.md) |

The tool is an emulator with declared limits. It is not a malware sandbox. Unpacking a sample says nothing about whether the sample is benign, and emulating a subset of the system calls is not a proven security boundary. The defenses around that boundary are described in the [threat model](../threat-model.md).

### Consequences

* Good, because the set of instructions and system calls to implement is finite and comes from measurements.
* Good, because a refusal is an answer: the user learns which instruction or system call stopped the analysis.
* Good, because no feature in scope requires `unsafe` code in the published crates.
* Bad, because most Linux programs are dynamic, and for those the tool gives the unpacked image but not the behavior of the program.
* Bad, because a sample can stop the analysis on purpose by using something from the list of non-goals.
* Bad, because Windows, where most packed malware lives, is not covered.

### Confirmation

The tables of supported instructions and system calls will be generated from the code, and a CI job will fail when the committed tables differ from it. Each limit that a sample can reach will have a test that checks the specific result. An unsupported instruction, an unsupported system call and an exhausted limit will have different exit codes.

## Pros and Cons of the Options

### 64-bit Linux ELF and raw shellcode

* Good, because one format and one system can be done with care and compared with the real kernel.
* Bad, because of the samples it leaves out.

### ELF and PE from the first stable version

* Good, because it covers the samples analysts meet most often.
* Bad, because a PE file calls library functions, not system calls. Simulating them and rebuilding the import table is more work than the whole of the ELF side.
* Bad, because two half-finished platforms would delay any claim about either.

### A general malware sandbox

* Good, because it would report the behavior of whole programs.
* Bad, because it needs threads, processes, signals, a network and a complete C library, all of them faithful.
* Bad, because it promises containment and a verdict, and this design can offer neither.

## More Information

* X. Ugarte-Pedrero, D. Balzarotti, I. Santos, P. G. Bringas, "SoK: Deep Packer Inspection: A Longitudinal Study of the Complexity of Run-Time Packers", IEEE Symposium on Security and Privacy, 2015.
* [Threat model](../threat-model.md), "What is not promised".
