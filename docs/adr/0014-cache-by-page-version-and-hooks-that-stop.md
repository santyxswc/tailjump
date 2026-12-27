---
status: accepted
date: 2026-12-27
---

# Key decoded instructions by the version of their page, and deliver each event once

## Context and Problem Statement

[ADR 0003](0003-exits-instead-of-callbacks.md) decided that a run returns a reason, and that hooks observe it without touching the machine. [ADR 0013](0013-one-instruction-per-call-complete-or-not-at-all.md) defined one instruction. The run loop joins them, and two things were left open.

Decoding takes more time than most instructions, so decoded instructions have to be kept. The programs that this emulator exists for write their own code, so what is kept becomes wrong all the time, sometimes through another address.

A hook can ask for a stop. The run ends, somebody looks at the machine, and the run continues. If the instruction that caused the stop is announced again, it stops again, forever.

When is a decoded instruction still valid, and what exactly happens when a hook asks for a stop?

## Decision Drivers

* Executing an old instruction is a wrong result that nothing reports.
* The result must not depend on the cache, on the hooks or on how the run is cut. Otherwise a finding cannot be reproduced.
* The unpacker will stop at events, take a snapshot, and go back to it.
* A run that nobody observes should not pay for observation.
* The sample chooses which addresses it executes, so the cache has to be bounded.

## Considered Options

About the cache:

1. Each instruction by its address, checked against the identity and generation of its pages when it is used
2. Each instruction by its address, removed when somebody writes to that address
3. Blocks of instructions

About a stop:

1. A stop before an instruction happens at once and is remembered. The other stops wait until the instruction is complete
2. Every stop happens after the instruction
3. The caller says, when it continues, whether to skip the first event

## Decision Outcome

Chosen options: "Each instruction by its address, checked against the identity and generation of its pages when it is used" and "A stop before an instruction happens at once and is remembered. The other stops wait until the instruction is complete".

### The cache

The place of an instruction is chosen by its address, and the entry has the address and the `PageVersion` of the pages of its first and last byte ([ADR 0010](0010-memory-as-objects-and-mappings.md)). It is used only if the pages that are at that address now have the same versions.

**The key is the page and not the address** because the write may come through another address. UPX 5 writes its output through one mapping of a memfd and executes it through another. The write changes the generation of the page, and the page is the same from both sides. Nobody has to look for the addresses that lead to it.

**The check is made for every instruction, and for every iteration of a `rep`.** An instruction can write over the next one, or over itself while it repeats. To make the check cheap, the cache remembers the last page it looked for, and trusts it while the memory has had no write and execution stays in that page.

**What is not an instruction empties the cache.** `space_mut` and `parts_mut` give the memory to the caller, who can change the mappings or put a snapshot in its place. Two histories that start from one snapshot can give the same version to different bytes. So taking the memory to change it forgets every entry, by incrementing a number. It happens at each system call that needs the memory, and it is much cheaper than a rule that the caller has to remember.

**A clone starts with an empty cache.** Most snapshots are never run, and copying the cache would cost more than the rest of the snapshot.

The cache has 4096 places by default and 65536 at most. A sample that executes more addresses replaces entries, and runs as if there were no cache. Zero places turn it off.

### The events

There are four, in this order for each instruction or iteration: about to execute, wrote to memory, branch taken, executed. An associated constant says which ones a hook wants, and the code for the others is not compiled.

**A stop asked before an instruction takes effect at once.** Nothing has been executed and nothing changed. The machine remembers the instruction that it announced and its address. When it continues, it executes it without announcing it again. If the bytes at that address are now another instruction, or something else was executed in between, it is announced as usual.

**A stop asked by any other event takes effect when the instruction is complete.** Its remaining events are delivered first, so a stop never makes a hook miss one. If several ask for a stop, the exit has the first answer, and the hook, which is one object, knows about all of them.

**A system call at which a hook stops is not lost.** The exit is the one of the hook, and the next run returns the system call before it executes anything.

What is remembered belongs to the machine, so a clone continues in the same way.

### The limits

The budget of instructions is not in the machine: it is an argument that decreases. Going back to a snapshot restores the count of executed instructions, which belongs to the state, and does not give back the budget. If it did, an analysis that goes back many times would have no limit.

An instruction that fails is not counted. A caller that continues after an exception without changing anything gets the same exception, so it is the caller who has to end that loop.

There is no "halt" exit, which ADR 0003 had in its table. A program ends when the kernel says so in answer to a system call or an exception, and the core has nothing to add.

### Measurements

Millions of instructions per second on an AMD Ryzen 7 5700G, in a release build, with other work on the machine:

| Program | With the cache | Without it | With it, and a hook for every event |
| --- | ---: | ---: | ---: |
| Loop of three instructions | 30 | 10 | 16 |
| `rep movsb` of 4096 bytes | 6 | 5 | 6 |
| UPX 4.2.4 stub, NRV2E | 19 | 7 | 13 |
| UPX 4.2.4 stub, LZMA | 20 | 6 | 14 |

The stubs are real. The measurement is the part in which they decompress the rest of themselves. `crates/tailjump/examples/run_speed.rs` repeats it.

### Consequences

* Good, because self-modifying code, aliases and changes of the mappings need no special case.
* Good, because the same run gives the same events with any cache, any slices and any stops, so traces can be compared.
* Good, because decompressing runs about three times faster than without the cache.
* Bad, because a page that has code and data that changes is decoded again after each write to it. The result is right and the cache does not help.
* Bad, because every system call that takes the memory starts again with an empty cache.
* Bad, because a hook that is changed for another one while an instruction is announced does not see that announcement.
* Bad, because copying with `rep` is slow, and the cache cannot help: the time goes to finding the pages of each byte.

### Confirmation

`crates/tailjump-decode-iced/tests/suite/running.rs` runs from one state with caches of several sizes, in slices of several lengths, with hooks, without them and with hooks that stop at every event. It asserts that the state is the one of a loop over `step`, and that the events are the same. It is applied to programs that change themselves, to random programs, and by the fuzz target `run`. `machine.rs`, next to it, has aliases, instructions that cross pages, and two histories that give one version to different bytes. `crates/tailjump-core/tests/suite/run.rs` has the rules about stops and budgets.

## Pros and Cons of the Options

### Checked when it is used

* Good, because it is correct without anybody telling the cache what happened.
* Bad, because each instruction pays for the check.

### Removed when it is written

* Good, because an instruction in the cache is used without a check.
* Bad, because a write to a page has to find every address where it is mapped.
* Bad, because every write pays, and almost none is to code.

### Blocks of instructions

* Good, because one check is enough for several instructions.
* Bad, because an instruction can change a later one of its block, so there has to be a check after each write anyway.
* Bad, because the budget and the slices have to be able to end in the middle of a block. It can be built on this when a measurement asks for it.

### Every stop after the instruction

* Good, because there is nothing to remember.
* Bad, because the unpacker could not look at the memory before the first instruction of the unpacked program is executed.

### The caller says whether to skip

* Good, because the machine has no hidden state.
* Bad, because the caller has to know which event caused the last stop, and a mistake is either an endless loop or an event that is lost in silence.
