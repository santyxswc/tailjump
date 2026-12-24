---
status: accepted
date: 2026-12-24
---

# Execute an instruction representation owned by the engine

## Context and Problem Statement

Between the bytes of a sample and their effect there is a decoder. x86-64 has variable-length instructions, prefixes that change meaning by position and several encodings for the same operation, so decoding is a large problem that mature libraries already solve. Those libraries describe the whole architecture: thousands of instruction forms, of which the engine will execute a small part.

What data type does the engine execute, and who defines it?

## Decision Drivers

* The compiler should point out every place that has to change when an instruction is added.
* An instruction that the engine does not support must be an explicit error, found before execution starts to change state.
* The list of supported instructions must come from the code, so that the documentation cannot drift from it.
* The code that handles the sample must be Rust without `unsafe` of its own, and must build without an operating system ([ADR 0004](0004-no-std-and-no-unsafe-for-what-touches-the-sample.md)).
* The decoder should be replaceable without touching the semantics.

## Considered Options

1. An own closed representation, with iced-x86 behind an adapter that translates into it
2. Execute the types of iced-x86 directly
3. Use Capstone or Zydis
4. Write a decoder by hand

## Decision Outcome

Chosen option: "An own closed representation, with iced-x86 behind an adapter that translates into it".

The core crate defines the representation: a mnemonic, its operands and the operand size. The mnemonic is a closed `enum` and execution is a `match` over it. A memory operand is an expression (segment base, base register, scaled index, displacement) that is evaluated against the state of the CPU.

The core also defines a `Decoder` trait. A separate crate implements it with iced-x86 and translates what iced-x86 returns. The core does not depend on that crate and names none of its types.

An instruction that iced-x86 can decode and the engine cannot execute has no translation. The adapter returns a typed error that carries the address and the bytes. This is different from an invalid encoding, which raises a fault in the sample as it would on a processor.

### Consequences

* Good, because every `match` over the mnemonic is exhaustive. Adding an instruction without its semantics does not compile.
* Good, because the table of supported instructions is a listing of the `enum`.
* Good, because a new version of iced-x86 can only affect the adapter.
* Bad, because every instruction is decoded and then translated. The cost is reduced by caching decoded blocks, and the cache has to be invalidated when the sample rewrites its code.
* Bad, because the translation is one more place for a mistake, and a wrong operand size there looks like wrong semantics.
* Bad, because the set is closed for users of the library as well: they cannot add an instruction from outside.

### Confirmation

The project check on the dependency graph will fail if the core crate gains a dependency on a decoder. The same generic set of tests will run against every implementation of `Decoder`. The translation will be a fuzzing target: no sequence of bytes may cause a panic. The differential tests of [ADR 0005](0005-reference-cpus-are-test-only.md) will start from encoded bytes, so they will cover the adapter together with the semantics.

## Pros and Cons of the Options

### Own representation with an adapter

* Good, because the engine states exactly what it executes.
* Bad, because of the translation step and its cost.

### Execute the types of iced-x86 directly

* Good, because there is no translation to write or to get wrong.
* Good, because it is the fastest route from bytes to execution.
* Bad, because its enumeration covers the whole architecture. The `match` would need a catch-all arm, and the compiler could no longer say what is missing.
* Bad, because a type of a third party would be part of the domain, and replacing the decoder would mean rewriting the semantics.

### Capstone or Zydis

* Good, because both are widely used and well tested.
* Bad, because both are written in C. Hostile bytes would be parsed by code without the guarantees that motivated the choice of Rust.
* Bad, because the bindings bring a C toolchain into the build.

### A decoder written by hand

* Good, because there would be no dependency, and it could cover the supported subset only.
* Bad, because decoding errors are subtle, and a decoder that gets a length wrong misreads everything that follows.
* Bad, because the effort would go into a solved problem. The `Decoder` trait leaves the option open for later.

## More Information

* iced-x86: <https://github.com/icedland/iced>. It is written in Rust, licensed under MIT, and supports `no_std` with `alloc`.
