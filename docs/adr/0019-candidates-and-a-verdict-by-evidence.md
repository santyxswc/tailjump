---
status: accepted
date: 2026-12-27
---

# Keep every candidate for the entry point and decide with evidence

## Context and Problem Statement

A packer ends with a jump to the original entry point. Unpackers find it with a rule: the first jump into memory that was written, the last one, the moment in which the stack pointer has the value of the start, or a jump to another section.

The measurements of UPX on Linux contradict all of them. The first jump goes to the second stage of the stub. The stack pointer is another one. The section table is not there. And "the last one" can only be known when the program has ended, when its memory is not that of the start any more. It is also wrong for a program that generates code of its own.

How does the engine choose, and what does it say when it is not sure?

## Decision Drivers

* The dump has to be of the instant before the first instruction of the program.
* An analyst needs to know why an address was chosen, and what the others were.
* An answer that is wrong and looks right is worse than no answer.
* Rules for one format cannot be in the engine ([ADR 0008](0008-one-platform-now-seams-for-the-others.md)).
* A sample can produce as many false candidates as it wants.

## Considered Options

1. Many candidates, snapshots of the best ones, and a verdict with evidence when the run is over
2. The first jump into generated code that fulfils a list of conditions
3. Run twice: once to find the last jump, and again to stop there

## Decision Outcome

Chosen option: "Many candidates, snapshots of the best ones, and a verdict with evidence when the run is over".

**A candidate** is an arrival at generated code that was not executed since it was written, if it comes from another layer, is an indirect branch or is a jump of 4096 bytes or more. The rule is generous on purpose: a missed entry point cannot be recovered, and a false one is only one more line in the report.

**A snapshot** is taken before the instruction is executed, for the candidates that look best at that moment. The run goes on until the program ends or nothing new happens for a number of instructions. A run that is cut by a fault, a limit or an instruction that the emulator does not have is not proof of anything, so the evidence about what came after only counts if there were 10,000 instructions or more.

**Evidence** has a name, a weight and a group. Pieces of one group can have one cause: UPX takes `AT_ENTRY` from the header, so the two are one opinion. The verdict is *confirmed* if the best candidate has evidence of two groups, no other has the same score, and its snapshot is there. Otherwise it is *inconclusive*, with the reason. The rest are *superseded*. All the evidence of all of them is in the report.

**The strategies** are objects behind a trait. Those of the engine look at the memory and at the order of execution. Those that know ELF are in another crate. The weights are a table that can be changed.

### Consequences

* Good, because a decoy, a second stage, a trampoline and a program that generates code are cases of one rule.
* Good, because "inconclusive" is an answer, and the program can be dumped all the same.
* Good, because a new format adds evidence and changes nothing.
* Bad, because the program runs for a while after it was found, inside the emulator.
* Bad, because the snapshots keep memory alive that the program has replaced.
* Bad, because the weights are an opinion until they are measured with many packers.
* Bad, because when the program is unpacked in pieces while it runs, the last piece has the evidence of the last transition. Only evidence about the start of a program can speak for the right one, and then the dump has only the first piece.

### Confirmation

`samples/src/unpacking` has programs that unpack themselves, with one, two and three layers, a decoy, a program that generates code, a trampoline in its page, a copy that is moved, and the steps of UPX. `crates/tailjump-unpack-elf/tests/suite/samples.rs` asserts the candidates, the evidence, the layers and the verdict of each one, and that the dump is what was hidden. The results do not change with the cache of instructions nor with the slices.

## Pros and Cons of the Options

### The first jump that fulfils the conditions

* Good, because it is simple, and the program does not run.
* Bad, because the evidence that decides most cases is about what happens later.
* Bad, because a decoy that fulfils the conditions wins, and nobody finds out.

### Run twice

* Good, because it needs no snapshots.
* Bad, because the last jump is not always the right one.
* Bad, because it takes twice as long, and needs that both runs are equal also with whatever the user gives to the program.
