---
status: accepted
date: 2026-12-27
---

# Track generated code for each byte of the physical page

## Context and Problem Statement

An unpacker has to know which code was written by the program itself, and by which part of it. Every generic unpacker answers this somehow, usually with a set of written addresses or of written pages.

The stubs of UPX were measured before choosing. In UPX 5 the program is written through one mapping of a memory file and executed through another. In all four versions the last trampoline can be in the same page as the entry point of the program, and it was written by other code.

What is the unit, and what is its key?

## Decision Drivers

* A wrong answer has to be impossible, not unlikely: the sample is hostile.
* The trampoline and the entry point have to be two things.
* It is on the path of every write and of every instruction.
* A sample can write as much memory as it is given.
* A snapshot has to include it.

## Considered Options

1. A byte of shadow for each byte of the pages that were written, by the identity of the physical page
2. The same by virtual address
3. A mark for each page

## Decision Outcome

Chosen option: "A byte of shadow for each byte of the pages that were written, by the identity of the physical page".

The memory already gives every page an identity that does not depend on its address, and says which page each write reached ([ADR 0010](0010-memory-as-objects-and-mappings.md)). The shadow uses it as its key. Two mappings of one object have one shadow. A private copy starts with the shadow of the page that it was copied from, and then has its own.

**What a byte has.** Six bits for the layer of what is there, one for whether it was executed since it was written, and one for whether it was written since the last frame of its layer. When something of a page is executed, the page also gets two bytes for each one, with the candidate that was the last one at that moment.

**What counts as a write.** The instructions of the sample, what the kernel writes for it, and the files that it maps. For the last ones there is one number for the whole object, and the shadow of a page is made when the page is used.

**Finding the shadow fast.** A table of 256 entries by virtual page remembers the last answers. It is forgotten after each system call, which can change the mappings, and when a page gets a shadow, because another address could lead to it.

**Memory.** It has a budget. When it is full, the shadow of pages that no longer exist is dropped. If less than a quarter is free after that, or not enough for one page, the analysis ends with a result that says so.

### Consequences

* Good, because aliases, private copies and pages that are mapped again need no special case.
* Good, because the trampoline and the program are told apart in one page and in one layer.
* Good, because the snapshots share the pages that have not changed.
* Bad, because the stack is tracked too, and most writes go there.
* Bad, because it takes as much memory as the program writes, and three times that for what is executed.
* Bad, because there can only be 62 layers.
* Neutral, because it costs speed: between 8% and 13% on the decompressors of UPX 4.2.4. [`unpacking.md`](../unpacking.md) has the figures.

### Confirmation

`crates/tailjump-unpack/src/tracker/tests.rs` compares the tracker with a model after random mappings, writes, executions and snapshots. The model is another address space with the same mappings, where each byte is the number of its layer. So what an alias or a copy is, is decided by the memory and not by a second tracker. `cargo test` runs it, and the fuzz target `unpack` runs any program with small budgets.

## Pros and Cons of the Options

### By virtual address

* Good, because the hooks receive addresses, and nothing has to be looked for.
* Bad, because UPX 5 writes the program at one address and executes it at another, which would never have been written.
* Bad, because every change of the mappings would have to be repeated in it.

### A mark for each page

* Good, because it is small and fast, and the permissions of a real system can be used to do it.
* Bad, because after the trampoline is executed the page is not new, and the entry point next to it is never seen.
* Bad, because a page that has data and code looks like code that is written again and again.
