---
status: accepted
date: 2026-12-27
---

# Write traces by level with a limit of bytes, and the coverage as drcov version 2

## Context and Problem Statement

An analyst wants to see what a program did after the run, and to compare two runs. The number of instructions of a stub goes from thousands to more than a hundred million. The coverage has to open in the tools that an analyst already uses.

What does a trace have by default, how is it bounded, what is its hash, and how is code that is in no file shown as coverage?

## Decision Drivers

* A trace that nobody can open is of no use, and an adversary decides how long the program runs.
* A trace that was cut must not look like a whole one.
* Two runs have to be comparable in one line, also between versions that write the JSON in another way.
* When nobody asks for a trace, the emulator must not be slower.
* The two plugins for coverage that are used most have to read the same thing.

## Considered Options

For the detail:

1. Three levels, `calls`, `blocks` and `instructions`, with each block only once
2. Every instruction, always
3. Every block every time

For the coverage:

1. drcov version 2, with modules made for the memory that the program maps
2. drcov version 3, what DynamoRIO writes today
3. Only the program, without the code that it generated

## Decision Outcome

Chosen options: "Three levels, with each block only once", and "drcov version 2, with modules made for the memory that the program maps".

* The default is `blocks`. Its size depends on the size of the program: 45 kB for a stub of 44 million instructions, whose complete trace would have more than 4 GB.
* A trace has a limit of bytes, 64 MiB unless another one is given. When it is reached, the last record is `cut`, and the run goes on. The room for that record is kept from the start.
* The hash is of the contents in a fixed binary form, and not of the text. The limits are not in it.
* A level is a type. The machine is compiled once for each one, so a level that does not look at instructions has no code for it.
* The memory that a program maps at an address that the kernel chose is a module, and what it later maps over it belongs to it. `unpack` adds a module with the name of the rebuilt file.

### Consequences

* Good, because the default is always a small file that says which code ran, in which order it appeared and what it asked for.
* Good, because both plugins compute the same places from version 2, and disagree about version 3.
* Good, because the rebuilt file and its coverage can be opened together.
* Bad, because the default does not say how many times a block ran, or the path of the second round of a loop.
* Bad, because version 2 is old. If a plugin stops reading it, the writer has to change.
* Bad, because the names of the modules for generated code are made up, and the analyst has to choose one by hand.
* Bad, because the trace of instructions is about 20 times slower than the emulator alone.

### Confirmation

`crates/tailjump/examples/run_speed.rs` measures each level. On a real stub of 44 million instructions, `blocks` took 7 % more time than no trace; on a shorter one the difference was within the noise. The tests are listed in [`tracing.md`](../tracing.md#how-it-is-checked).

## Pros and Cons of the Options

### Every instruction, always

* Good, because nothing is missing.
* Bad, because a limit would cut almost every real stub before its interesting part.

### Every block every time

* Good, because the whole path can be followed.
* Bad, because its size depends on how long the program runs, as with instructions: the loops of a decompressor have a few instructions in each block.

### drcov version 3

* Good, because it is the current one.
* Bad, because its distances are from each segment. Lighthouse adds the distance of the segment, and Cartographer the offset in the file. They agree only if both are equal, which is false for memory that is in no file.

### Only the program

* Good, because each module is a file, as the format expects.
* Bad, because the code that was hidden is the one that matters, and it would not be there.
