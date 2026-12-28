---
status: accepted
date: 2026-12-28
---

# Keep the boundary between crates as the seam, and write no `Platform` trait before there is a second platform

## Context and Problem Statement

[ADR 0008](0008-one-platform-now-seams-for-the-others.md) decided to support only Linux and to leave some seams open for other systems. One of them was a trait, `Platform`, to bundle the loader, the simulated system, the evidence and the rebuilder. It counted two implementations, ELF files and shellcode, and one set of contract tests for both.

Neither the trait nor those tests were written. When shellcode arrived it was not a second platform: it is another way to start a process of the same simulated Linux ([ADR 0024](0024-raw-code-as-a-process-without-an-elf-file.md)). So the trait would have one implementation.

Is `Platform` written now, or is the seam what exists today?

## Decision Drivers

* An abstraction needs at least two real uses, or its shape is a guess. ADR 0008 says so, and it counted shellcode as the second.
* A decision record that describes code that does not exist misleads who reads it.
* What keeps a seam open has to be checked by a program.

## Considered Options

1. The seam is the boundary between the crates, and there is no `Platform`
2. Write `Platform` now, with Linux as its only implementation
3. Write it with ELF files and shellcode as two implementations, as ADR 0008 says

## Decision Outcome

Chosen option: "The seam is the boundary between the crates". This replaces the point about `Platform` in ADR 0008, and the contract tests of its confirmation. The rest of that record stands.

The seam is made of these parts:

* **`tailjump-core` knows no file format and no operating system.** It depends on no other crate.
* **`tailjump-unpack` has the engine, and `tailjump-unpack-elf` has what depends on ELF:** its evidence and its rebuilders.
* **`System`, a trait of the engine, is all that it asks of an operating system.** It answers a system call, and says whether a dynamic linker is about to start.

`tailjump`, the library that joins the parts, names the crates of Linux directly. A second system will have to change it, and that is when the common part can be seen instead of imagined.

The contract tests come with the second platform. For Windows or macOS as a host, that is a later version 1.x, and what has two implementations there is the confinement. For Windows samples it is a version 2.0, and only then is there something for a `Platform` to bundle.

### Consequences

* Good, because there is no layer that only passes calls on.
* Good, because the records say again what the code does.
* Bad, because the second system will need changes in `tailjump`, and perhaps in `System`, which has had only Linux to serve.
* Bad, because until then nobody knows whether the seam is in the right place. The checks say that it is open, and not that it is enough.

### Confirmation

`cargo xtask layers` fails if `tailjump-core` depends on another crate of the project, or `tailjump-unpack` on those of ELF or Linux. The CI type-checks the workspace for `x86_64-pc-windows-msvc` and `aarch64-apple-darwin`, which shows that it compiles there and not that it works. The tests of the engine give it a small kernel of their own, so `System` does not need `tailjump-linux`.

## Pros and Cons of the Options

### The boundary between the crates

* Good, because it exists and is checked in every change.
* Bad, because the parts that belong to one system are bundled only by the code of `tailjump`.

### `Platform` with one implementation

* Good, because the place for a second one would be visible.
* Bad, because its methods would be those that Linux needs. A Windows program calls functions of libraries and not the kernel, and its file needs a new import table.

### `Platform` with ELF files and shellcode

* Good, because there would be two implementations.
* Bad, because both have the same system, and shellcode has no file to rebuild. They would show how two ways to start differ, and not two platforms.

## More Information

* [`architecture.md`](../architecture.md#where-another-system-would-fit) has what was looked at in the code, and how to repeat it.
