---
status: accepted
date: 2026-12-25
---

# Model memory as objects and the mappings that point at them

## Context and Problem Statement

A packed program unpacks itself in memory, and the way it does so depends on details of virtual memory. UPX 3.96 writes the original program over a private mapping of its own file. UPX 5 writes it to a file that exists only in memory (a memfd) through one mapping, removes that mapping, and maps the same file again somewhere else to execute it. In the first case the file must not change. In the second one the bytes must be there although nothing was ever written at the address that executes them.

The sample decides how much memory it asks for, how it is divided and how often it changes. The unpacker goes back to earlier states of the machine, and later it will record which code wrote each byte.

How is the memory of the emulated program represented?

## Decision Drivers

* Private copies, shared memory and aliases must behave as on Linux, or packed programs do not run.
* A record about a page must still be found when the page is mapped at another address.
* A snapshot must freeze everything, and there will be many of them.
* A sample must not exhaust the memory of the host, and the result of trying must be a typed value.
* An instruction either happens or does not.
* The core does not know what a file or a system call is ([ADR 0008](0008-one-platform-now-seams-for-the-others.md)), and cannot use `unsafe` ([ADR 0004](0004-no-std-and-no-unsafe-for-what-touches-the-sample.md)).

## Considered Options

1. A table of objects and a table of mappings that point at them
2. One table from page of the address space to memory, where two addresses can share an entry
3. A flat array for each mapping, with the content of a file copied when it is mapped

## Decision Outcome

Chosen option: "A table of objects and a table of mappings that point at them".

An object is a sequence of bytes with a size. The sample file, a memfd and a file of the virtual file system are objects. A mapping is a range of addresses with permissions and one of three backings: anonymous, private over an object, or shared with an object. The address space has both tables, and a third one with the pages that anonymous and private mappings have written. All of them are ordered maps, and a page that was never written is in none of them.

**Anonymous memory is not an object.** Private anonymous memory needs no name, because nothing else can refer to it. Shared anonymous memory is an object that nobody holds.

**A page has an identity that is not its address.** It is one of three: the common page of zeros, a page of an object (the object and the page number), or a private copy (a number that is never used again). Each page also has a generation, which grows with each write. Identity and generation together say that the content has not changed. The write that makes a private copy reports which page it was copied from, because what was known about the original bytes is still true for those that were not written.

**An operation is done completely or not at all.** A write checks every byte, then reserves the pages that it needs, and then changes something. A fault is about the first byte that fails. A kernel does copy a part of a buffer before a bad address, so the length of the accessible part can be asked for.

**A snapshot is a clone of the tables.** Pages are reference-counted, and whoever writes to a page that somebody else also has makes a copy first. Objects are in the state, so a snapshot freezes shared memory too.

**The budget of pages is common to all the clones.** Each page is counted when it is made and discounted when the last clone that has it is dropped. A separate budget for each clone would limit nothing, because the number of clones multiplies it.

**Faults and limits are different types.** A fault happened to the sample, which may handle it. An exhausted limit ends the analysis. [ADR 0003](0003-exits-instead-of-callbacks.md) makes the same distinction between the exits of the CPU.

**Mappings that continue each other are joined.** The limit on their number then does not depend on how a program came to its layout, and a program that changes the permissions of one page back and forth does not approach it.

**Where to put a mapping is not decided here.** The core finds the highest or the lowest free range inside a window. The window is the policy, and it belongs to the simulated system.

Two rules follow Linux in cases that are easy to miss:

* When an object shrinks, private copies of the pages past its new end disappear, as in `truncate_pagecache`.
* A page that is completely past the end of the object faults. The rest of the last page can be read and written, and does not belong to the object.

There is one known difference. The bytes that a shared mapping wrote after the end of an object are cleared when it grows, which is what POSIX asks for. In Linux 6.18 a memfd keeps them.

### Consequences

* Good, because both mechanisms of UPX are ordinary uses of the model and need no special case.
* Good, because a mapping of a terabyte costs one entry in a table.
* Good, because the record of who wrote each byte can use the identity as its key, and a cache of decoded instructions can use the identity and the generation.
* Bad, because every access searches ordered maps several times. This is slower than a page table or a cache of translations. Either can be added behind the same interface if measurements ask for it.
* Bad, because identities and generations can repeat in two histories that start from one snapshot. A cache that uses them as a key has to be emptied when a snapshot is restored.
* Bad, because the tables are outside the budget of pages. Their size is limited by the other limits for one state, and each snapshot adds its own. Whoever takes snapshots has to limit their number.
* Bad, because a write can fail for lack of pages only because a snapshot is alive.
* Bad, because if the host has less memory than the budget, the allocator ends the process. The stable `alloc` crate has no way to report that failure for these types.

### Confirmation

Tests in `crates/tailjump-core/tests/suite/` reproduce the two mechanisms of UPX, restore a snapshot through a shared alias, map a terabyte and exhaust each limit. Another one runs random sequences of operations on the address space and on a reference model made of flat arrays, and compares results, content, mappings, identities and the count of pages. The crate is built for a target without an operating system, and its lints deny panics, unchecked indexing and unchecked arithmetic.

## Pros and Cons of the Options

### Objects and mappings

* Good, because it is the structure of the system that is being simulated, so its rules can be compared one by one.
* Bad, because an access goes through two or three tables.

### One table of pages with shared entries

* Good, because an access is one search.
* Bad, because a mapping that goes past the end of a file, or a file that grows after it was mapped, has no place in the table.
* Bad, because a terabyte of memory that nobody touched needs either an entry for each page or a second structure, which is the table of mappings again.
* Bad, because cloning it separates two addresses that share memory, unless the clone finds out which ones did.

### A flat array for each mapping

* Good, because it is the simplest one, and enough for a program that only uses private memory.
* Bad, because it has no aliases, so the output of UPX 5 is lost when the first mapping is removed.
* Bad, because its cost is the size that the sample asks for.

## More Information

* `truncate_pagecache` in `mm/truncate.c`, and `shmem_setattr` in `mm/shmem.c`, in the Linux kernel tree. They were read from the tag `v6.18`.
* `mmap` in POSIX.1-2024, about references past the end of an object: <https://pubs.opengroup.org/onlinepubs/9799919799/functions/mmap.html>
* [Threat model](../threat-model.md), on memory exhaustion.
