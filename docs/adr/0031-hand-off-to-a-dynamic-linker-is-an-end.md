---
status: accepted
date: 2026-12-27
---

# End the analysis when a dynamic linker is about to start, and serve a stand-in for it

## Context and Problem Statement

The stub of a packed dynamic program does not jump to the program. It maps the dynamic linker that the program asks for, and jumps there. The scope of 1.0 ends at that moment ([ADR 0001](0001-scope-of-1-0.md)). Until 0.5.0 there was no linker in the emulator, so the stub gave up, and the 72 dynamic samples were inconclusive.

How is that moment recognized, what does the report say, and where does the linker come from?

## Decision Drivers

* The program never executes an instruction, so the evidence about an entry point does not apply to it.
* A sample can put any header and any stack in its memory. A wrong answer must not be a confident one.
* The analyst often does not have the linker of the machine where the sample ran.
* There are no binaries in the repository.

## Considered Options

1. An end of its own, at the start of a file that the sample did not write, with a stand-in for the linker
2. One more piece of evidence for a candidate
3. Execute the linker
4. Look for the program in memory when the stub gives up

## Decision Outcome

Chosen option: "An end of its own, with a stand-in for the linker".

### What was measured

The kernel ran the samples of UPX 4.2.4, 5.0.0 and 5.3.1 under a tracer. The stub opens the path of `PT_INTERP`, reads its first 0x400 bytes (0x1000 in 5.3.1), reserves the memory of all its segments, maps each one from the file, and closes it. A trampoline next to the program unmaps the stub and jumps to the entry point of the linker, with `ret` in 4.2.4 and `jmp rax` in the others. At that moment the program is complete and none of its relocations has been applied. The stack is the one that the kernel would give: `AT_PHDR` and `AT_ENTRY` are those of the program, and `AT_BASE` is where the linker is.

### The rule

The run ends when control arrives at the entry point of a file that the system served, and both of these are true:

* the page is backed by that file, at the offset of its `e_entry`;
* the bytes from there to the end of the page are those of the file.

The engine only asks the system whether that is so, with `System::is_hand_off`. It knows nothing about linkers.

Then the stack has to lead to a dynamic program: a valid auxiliary vector, a header at `AT_PHDR`, an entry point that is the one in `AT_ENTRY`, and a `PT_INTERP`. If it does, the verdict is `hand_off`. It has the entry point of the program, and the report has that of the linker apart. If it does not, there is no file, and the report says why.

The file is made only with the header of the program. A new header would have the linker in it.

### The stand-in

`tailjump unpack --file GUEST=HOST` gives the program a file with the name that it expects. If it asks for a dynamic linker that nobody gave, it gets a stand-in: a library of one segment and 8192 bytes that is made in memory, whose entry point would end the process. It never does, because the run ends before. It is not a linker, and the report says `stand_in`. It has 8192 bytes because the stubs read the first ones with one call and give up if there are fewer.

Only a name such as `ld-linux-x86-64.so.2` or `ld-musl-x86_64.so.1` gets it. `tailjump run` does not have it, because there it would be a wrong answer to the program.

### Consequences

* Good, because all the dynamic samples are unpacked, with every byte of the original segments, and nobody has to look for a linker.
* Good, because the evidence and the verdict about entry points did not change.
* Bad, because a sample can ask for a linker to see whether it is a real one. The stand-in is easy to recognize. With `--file` it is a real one.
* Bad, because a sample that changes its copy of the linker before jumping to it is not seen as a hand-off. That code is then code that the sample generated, as it is.
* Bad, because a file that the analyst gives and the sample starts ends the run too, whatever it is.
* Libraries are not covered. Their stub is called by the linker, from `DT_INIT`, and there is no linker to call it.

### Confirmation

`crates/tailjump/tests/suite/hand_off.rs` packs a dynamic program and forges each part of the answer. `cargo xtask matrix` compares the rebuilt files with the originals and runs both.

## Pros and Cons of the Options

### One more piece of evidence

* Good, because there would be one kind of answer.
* Bad, because the candidate would be the linker. In a first version, when the stack was not right, the linker was confirmed as if it were the program.

### Execute the linker

* Good, because the program would start, and be a candidate as any other.
* Bad, because the linker needs AVX, `cpuid` and `rdtsc`, and it would apply the relocations before the dump. The file would not be the original.

### Look for the program when the stub gives up

* Good, because it needs no linker.
* Bad, because the stub gives up before it corrects the stack and unmaps itself, and what is in memory then depends on the version.
