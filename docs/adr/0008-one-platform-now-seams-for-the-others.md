---
status: accepted, superseded in part by ADR 0041 (the `Platform` trait and its contract tests)
date: 2026-12-24
---

# Support Linux only in 1.0 and keep the seams open for other platforms

## Context and Problem Statement

1.0 analyzes Linux samples on Linux hosts ([ADR 0001](0001-scope-of-1-0.md)). Windows and macOS are reasonable directions for later, in two separate senses: as hosts where the tool runs, and as the origin of the samples it analyzes. Code written without thinking about them tends to assume Linux in places where that is expensive to undo. Code written for them in advance is abstraction that nobody uses and nobody tests.

How much of the design should account for platforms that 1.0 does not support?

## Decision Drivers

* 1.0 must not carry features for platforms it does not support.
* Adding a file format later should not change the CPU or the unpacking engine.
* An abstraction needs at least two real uses, or its shape is a guess.
* A seam that nothing checks closes without anyone noticing.
* The tool must not become less safe on a host where its defenses are missing.

## Considered Options

1. One platform, with a few seams that 1.0 uses and CI checks
2. One platform, with no provision for others
3. Linux and Windows samples in 1.0

## Decision Outcome

Chosen option: "One platform, with a few seams that 1.0 uses and CI checks".

The only operating system and executable format of 1.0 are Linux and ELF. These are the seams:

* **The core knows no file format and no operating system.** It does not name ELF, Linux or the auxiliary vector, and it has no function that reads the arguments of a call. It reports that a `syscall` instruction was executed and does not know what the numbers mean.
* **The unpacking engine is format-neutral.** Tracking of written bytes, layers, entry point candidates, the verdict and the strategies that make sense on any system live in one crate. The strategies that rely on ELF, and the rebuilder that writes the unpacked file, live in another.
* **A `Platform` bundles what belongs together:** loader, simulated operating system, unpacking profile and rebuilder. 1.0 has two implementations, Linux ELF files and raw Linux shellcode, so the trait has two real uses from the start.
* **Host-dependent code lives in two places:** the self-confinement crate and the creation of the output file in the command line.
* **Without self-confinement there is no analysis.** On a host where the tool cannot confine its own process, whether another system or a kernel without the needed features, commands that execute a sample refuse to start. The analyst can override this with an explicit option, and the report records it.

None of the following is in 1.0. It is written down so that the cost is not underestimated.

**Windows and macOS as hosts** are the cheapest step, because the emulator is portable Rust and never runs the sample natively. Each needs its own implementation of self-confinement, and release binaries.

**Windows samples** are a large project:

* A Windows program calls functions in system libraries, not system calls. The simulation has to work at the level of the API, which has thousands of functions.
* The process needs believable internal structures, because malware walks them to find functions without importing them.
* The unpacked file is not usable until its import table is reconstructed, which is the hardest part.

**macOS samples** cost the most and return the least:

* Current Macs are ARM64. The x86-64 core would only cover programs built for Intel Macs, and the rest would need a second CPU core.
* Apple does not support static executables. Every program goes through the dynamic loader and the system libraries, so the API has to be simulated here too.
* There is less to unpack. UPX disabled its macOS support in version 4.2.0, according to its release notes.

### Consequences

* Good, because a new platform is a new set of crates and an entry in the facade, without changes to the engine.
* Good, because the separation also helps 1.0: the core can be tested without a file format, and the engine without Linux.
* Good, because library calls need no new mechanism in the core. A hook at the address of an imported function will produce the same exit that the unpacker uses ([ADR 0003](0003-exits-instead-of-callbacks.md)).
* Bad, because there is one more crate and one more trait than Linux alone would need.
* Bad, because the seams are designed without a Windows implementation to test them. Some of them will turn out to be in the wrong place.
* Bad, because refusing to run without confinement will annoy users on hosts where it is not available, and an option to override it can be used without thought.

### Confirmation

A project check on the dependency graph will fail if the core depends on any other crate of the project, or if the unpacking engine depends on the ELF or Linux crates. A CI job will type-check the facade and the command line for `x86_64-pc-windows-msvc` and `aarch64-apple-darwin`. That will show that the code compiles there, not that it works. One set of contract tests will run against both platforms of 1.0. A test will check the exit code of the refusal when confinement is not available.

## Pros and Cons of the Options

### One platform with checked seams

* Good, because the cost is small and paid once.
* Bad, because some of it may never be used.

### One platform with no provision

* Good, because it is the least code for 1.0.
* Bad, because knowledge of ELF would spread into the unpacking engine, where it is convenient, and separating it later would mean rewriting the part that is hardest to get right.

### Linux and Windows samples in 1.0

* Good, because the seams would be tested by a real second system.
* Bad, because of the cost described above, spent before the first platform is reliable.
* Bad, because other emulators already handle PE files, so it is not where this project adds the most.

## More Information

* UPX release notes, version 4.2.0: <https://github.com/upx/upx/blob/devel/NEWS>
* [Threat model](../threat-model.md), on self-confinement.
