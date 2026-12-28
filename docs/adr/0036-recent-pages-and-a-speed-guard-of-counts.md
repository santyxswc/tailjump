---
status: accepted
date: 2026-12-28
---

# Remember where the recent pages are, and guard the speed with counts and not with time

## Context and Problem Statement

The aim was to execute 20 million instructions per second while the unpacker follows the program, and 15 to 18 million was what there was. A profile showed where the time went, on the program of UPX 3.96:

| Part | Share of the time |
| --- | ---: |
| Taking the next instruction: copying it from the cache, comparing the versions of its pages, and searching for its page again after each write | 35% |
| Memory: the mapping, its permissions and the page of each access | about 30% |
| Everything about the flags | less than 5% |
| The tracker, when it unpacks | about 8% |

What is worth changing, and how is it known later that nobody made it slow again?

## Decision Drivers

* The results do not change: with or without the cache, with or without hooks, and against the real processor.
* The crates that touch the sample have no `unsafe` and no standard library ([ADR 0004](0004-no-std-and-no-unsafe-for-what-touches-the-sample.md)).
* Only what the profile shows is changed, one thing at a time, with its measurement.
* The computers of the CI are shared, and their time differs more than most changes do.

## Considered Options

About the speed:

1. Remember where the recent pages are, and use the decoded instruction where it is
2. Compute the flags only when somebody reads them
3. Blocks of instructions
4. Compile to the code of the processor

About the guard:

1. Counts that do not depend on the computer fail, and the time only warns
2. A limit of time
3. A service that keeps the history of the measurements

## Decision Outcome

Chosen options: "Remember where the recent pages are, and use the decoded instruction where it is" and "Counts that do not depend on the computer fail, and the time only warns".

### The decoded instruction

This changes a part of [ADR 0014](0014-cache-by-page-version-and-hooks-that-stop.md), and the rest of it stays. An entry of the cache had the identity and the generation of its two pages. Now it has the two generations, and the instruction is used in the cache and not copied.

**The generation is enough** because the number that a write gives to its page was never given to another page before, in that history. So, while the cache is not emptied, an address with a generation is one content. What joins two histories, a snapshot, needs the memory to be taken for changes, and that empties the cache, as before.

### The recent pages

Each address space remembers where 256 pages are, in the place that the low bits of the page number choose. An entry has the permissions of the mapping and the position of the page in its table. An access that is all in one remembered page does not search for anything.

It is a second way to the same answer, so it has to be impossible that it says yes when the search says no:

* A page is remembered only after a search found it and allowed the access.
* Every change of the mappings, of the permissions or of the size of an object forgets everything.
* A page that is still shared, with a snapshot or with the object behind a private mapping, is remembered without the permission to write. The write searches, makes the copy, and remembers the copy.
* A page that was never written is not remembered, because it does not exist yet.

The random operations of `crates/tailjump-core/tests/suite/model.rs` compare each access with a simple model of the memory, now also for the accesses of instructions.

### The guard

`cargo xtask bench` counts the instructions that were decoded and the accesses that searched for their page. They are the same on every computer, and they are what the two changes save. The CI fails if there are a quarter more than what is recorded. It also measures the time of the change and of its base on the same computer, and only warns.

### Consequences

* Good, because `run` is between 1.7 and 2.5 times as fast, and `unpack` between 1.6 and 2 times. The aim is met. [The document about the speed](../performance.md) has each step.
* Good, because a loss of the cache or of the recent pages fails the CI with an exact number.
* Bad, because there is another thing that has to be forgotten on time. A mistake there is an access to a page that is not at that address any more.
* Bad, because code that gets slower without more decoding or searching only gives a warning, which can be noise.
* Bad, because it is still an interpreter: Unicorn, QEMU and blink compile the code, and are several times faster in long programs.

### Confirmation

The tests about the cache, the hooks and the slices of ADR 0014, the random operations against the model, the comparison with the processor and with Unicorn, and the job `samples-bench` of the CI.

## Pros and Cons of the Options

### Flags only when somebody reads them

* Good, because most flags are never read.
* Bad, because everything about them was less than 5% of the time. It would add a state that each instruction has to keep right, for less than that.

### Blocks of instructions

* Good, because one check is enough for several instructions. It is what would help most now.
* Bad, for the reasons of ADR 0014: an instruction can change the next one of its block, and the budget and the hooks can stop in the middle. The aim was met without it.

### Compile to the code of the processor

* Good, because it is what the fast emulators do.
* Bad, because executing code that was just made needs `unsafe`, and the sample would decide what that code is. That is the risk that ADR 0004 removes.

### A limit of time

* Good, because it is what people notice.
* Bad, because two runs of one binary differ by up to 10% on a computer with other work. A limit above the noise lets most losses pass, and one below it fails for nothing.

### A service with the history

* Good, because a slow drift is seen.
* Bad, because it needs permission to write somewhere, and the numbers of different computers are not comparable.
