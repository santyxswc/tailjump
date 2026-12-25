---
status: accepted
date: 2026-12-25
---

# Decode with iced-x86, behind an adapter that also writes the text

## Context and Problem Statement

[ADR 0002](0002-own-instruction-representation.md) decided that the engine executes a representation of its own, and named iced-x86 as the library that reads the bytes. This record is about admitting that library: whether it is the right one, how much of the project may know about it, and where the text of a disassembly comes from. The engine executes 42 operations, and a program contains many more. A disassembler that stopped at the first instruction the engine lacks would be of little use.

Which decoder is admitted, and what does each part of the project take from it?

## Decision Drivers

* The decoder reads hostile bytes, so it should be written in Rust, without C ([ADR 0004](0004-no-std-and-no-unsafe-for-what-touches-the-sample.md)).
* It must build without an operating system and pass the admission rules for dependencies.
* A wrong length makes everything after it wrong, so its lengths have to be right for every instruction, and not only for those that the engine executes.
* The tests need instructions that nobody wrote by hand.
* An instruction must never be executed as something that it is not.

## Considered Options

1. iced-x86
2. Capstone or Zydis, through their bindings
3. yaxpeax-x86
4. An own decoder for the supported subset

And for the text of an instruction:

1. The formatter of iced-x86
2. A formatter of the own representation

## Decision Outcome

Chosen options: "iced-x86" and "The formatter of iced-x86".

The crate `tailjump-decode-iced` is the only one that may depend on the library, and `cargo xtask layers` checks it. No type of iced-x86 is in its interface. It gives two things for the same decoded instruction:

| What | Where it comes from | Covers |
| --- | --- | --- |
| The instruction to execute | Translated into the representation of `tailjump-core` | The operations of the engine |
| The text | The Intel formatter of iced-x86 | Every instruction that the library knows |

Both have to come from one decoding, so that the text of a line cannot be about another instruction than the one that is executed. The text is for people. Nothing in the engine reads it.

The translation has no default case. A register, an operand kind or a size of memory access that it does not list makes the instruction unsupported. This matters because the names of the library are not enough: `movsd` is a string instruction and an SSE2 one, and `mov` also reaches the control registers.

Bytes are decoded as an Intel processor reads them. The prefix 66 before a near branch, call or return is ignored by Intel and not by AMD, and the option of the library for the second behavior is not used.

The library is compiled with the features `decoder`, `intel` and `no_std`. It brings two more crates, `lazy_static` and `spin`. The encoder is enabled for tests only.

### Consequences

* Good, because the lengths and the texts of the whole architecture are there from the first day.
* Good, because the encoder produces instructions for the tests from the opcode table, in every form that the supported operations have.
* Good, because a second decoder has to pass the same tests, which only name types of the core.
* Bad, because the library is large and contains several hundred `unsafe` blocks. `unsafe_code = "forbid"` does not reach dependencies, and no organization whose audits are imported has audited it. It is recorded as an exemption, and fuzzing exercises it with every input.
* Bad, because the tests that use the encoder share the opcode table with the decoder, and an error there would not be seen. The cases written by hand from the manual, and a comparison with `objdump`, do not depend on it.
* Bad, because the library knows an instruction only after somebody adds it. Version 1.22 does not know APX, and those encodings are reported as invalid. A processor without APX agrees.

### Confirmation

A battery of tests that is generic over `Decoder` holds the encodings written by hand and the properties that every input must keep: the length is exact, fewer bytes are incomplete, more bytes change nothing. A fuzz target checks the same properties. What the project relies on in iced-x86 has a case in those tables, so a new version that behaves differently fails the tests.

Two behaviors were found to differ from a processor while writing them:

* The library asks for one more byte after some invalid opcodes, such as `06`. At the end of the mapped memory that would be a page fault instead of an invalid instruction. The adapter corrects it.
* It reads `f3 41 90` as `pause`, and an AMD Zen 3 processor executes it as an exchange of R8 and RAX. The adapter does not translate `pause`, so nothing is executed wrongly, but the text is misleading.

## Pros and Cons of the Options

### iced-x86

* Good, because it is Rust without C and without build scripts, licensed under MIT, and supports `no_std`.
* Good, because the decoder, the formatter and the encoder come from the same project.
* Bad, because of its size and its `unsafe` code.

### Capstone or Zydis

* Good, because they are the most used disassemblers.
* Bad, because both are written in C. A memory error in them would be an error in the process of the analyst, and `deny.toml` does not admit a crate that compiles C.

### yaxpeax-x86

* Good, because it is also Rust without C and supports `no_std`.
* Bad, because it has no encoder, and the generated tests would need another library.
* Bad, because its license, 0BSD, is not in the allow-list, and it depends on a crate with a build script.
* It is still the first candidate for a second adapter, as an independent opinion in tests.

### An own decoder

* Good, because it would only contain what the engine executes.
* Bad, because the length of every other instruction is needed too, and that is most of the work of a decoder.
* Bad, because it would have no text for what it does not know.

### A formatter of the own representation

* Good, because the text would show exactly what is executed.
* Bad, because the instructions that are not supported, which are the ones that the reader has to find, would have no text.
* Bad, because the representation drops what does not change the result, such as `notrack` and the operand of a long `nop`, and a disassembly should show it.

## More Information

* iced-x86: <https://github.com/icedland/iced>
* The numbers of the dependencies are in [supply chain](../supply-chain.md).
