---
status: accepted
date: 2026-12-24
---

# Build every crate that interprets the sample without the standard library and without unsafe code

## Context and Problem Statement

The tool interprets files written by an adversary. The sample asks for files, sockets and memory, and the emulator answers in its place. One handler that passes a path from the sample to the real `open` would break the main promise of the project, and in review that line would look like any other.

How is it guaranteed that the code serving the sample does not reach the host?

## Decision Drivers

* The guarantee should come from the compiler and not from the attention of a reviewer.
* A memory error in the emulator would let the sample run code in the analyst's process.
* The rule must be simple enough to check automatically in every change.
* The tool still has to read its input, write its output and look at the clock somewhere.

## Considered Options

1. `no_std` with `alloc` and `unsafe_code = "forbid"` in every crate that interprets the sample
2. The standard library everywhere, with lints and review against its use for I/O
3. The standard library everywhere, relying on process confinement alone

## Decision Outcome

Chosen option: "`no_std` with `alloc` and `unsafe_code = "forbid"`".

| Part | Standard library | `unsafe` |
| --- | --- | --- |
| Core, ELF parser and writer, decoder adapter, simulated Linux, unpacking engine, ELF unpacking profile, traces | No, `no_std` with `alloc` | Forbidden |
| Facade, command line, self-confinement | Yes | Forbidden |

Without the standard library a crate has no function that opens a file, creates a socket or starts a process. Without `unsafe` it cannot make a system call by itself, because inline assembly and foreign functions both need it. The simulated Linux serves files from a virtual file system in memory, and only the facade puts files there: the ones the analyst names.

The command line reads the input and writes the output. The facade looks at the clock between slices of execution ([ADR 0003](0003-exits-instead-of-callbacks.md)).

There is no just-in-time compiler, and this follows from the rule. A compiler of that kind writes machine code into memory, makes it executable and jumps to it. The jump needs `unsafe`, and an error in the generated code would run natively with bytes the sample influences.

### Consequences

* Good, because opening a host file from a system call handler is a compile error.
* Good, because the parser and the engine can be reused where there is no operating system.
* Good, because a memory error in the project's own code requires an error in the compiler or in a dependency.
* Bad, because an interpreter is slower than a compiler, and the unpacking of a large sample has to fit within the instruction budget at that speed.
* Bad, because dependencies of these crates must support `no_std`, which rules out useful libraries.
* Bad, because the rule covers the project's own code. A dependency may contain `unsafe`, and that risk is handled by admitting few dependencies and reviewing them.
* Bad, because it does not stop a crate with access to the host from passing that access inwards through a trait. The facade is small so that this can be reviewed.

### Confirmation

A CI job will build these crates for `x86_64-unknown-none`, a target that has no standard library, so a dependency that needs it will fail the build. The lint configuration will forbid `unsafe_code` in every published crate. A project check will read the dependency graph and fail on an edge from one of these crates to the facade, the command line or the self-confinement crate. A test sample will try to open a file and a socket of the host.

## Pros and Cons of the Options

### `no_std` and no `unsafe`

* Good, because the property is checked on every build.
* Bad, because of the restrictions on speed and dependencies.

### The standard library with lints and review

* Good, because development is easier and every library is available.
* Bad, because a list of forbidden functions is never complete, and a dependency can call them without the lint noticing.

### Relying on confinement alone

* Good, because the kernel enforces it, whatever the code does.
* Bad, because confinement depends on the kernel and the configuration of each host, and can be missing.
* Bad, because it would be the only defense. The project uses it as a second one, after the guarantee of the compiler.

## More Information

* `x86_64-unknown-none` in the rustc book: <https://doc.rust-lang.org/rustc/platform-support/x86_64-unknown-none.html>
* [Threat model](../threat-model.md).
