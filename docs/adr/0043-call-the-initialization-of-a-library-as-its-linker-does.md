---
status: accepted
date: 2026-12-29
---

# Call the initialization of a library as its dynamic linker does, and judge it with rules of its own

## Context and Problem Statement

A shared library is not started by the kernel. A dynamic linker maps it, and calls the function that `DT_INIT` names. UPX puts its stub there. Until 1.0.0 the emulator started every file at `e_entry`, so the 13 packed libraries of the samples crashed and none was unpacked ([ADR 0031](0031-hand-off-to-a-dynamic-linker-is-an-end.md)).

How much of a dynamic linker is needed, how is a library recognized, and what says that its original initialization was found?

## Decision Drivers

* The smallest model that is true. What is not modelled has to be written down.
* A wrong answer must not be a confident one ([ADR 0027](0027-what-was-seen-outweighs-what-the-sample-says.md)).
* The rules for programs, and their results, do not change.
* The rebuilt file has only what was in memory, and what was seen.

## Considered Options

1. Call `DT_INIT` as a linker does, with a page without access where it returns, and use evidence about that call
2. Execute a real dynamic linker with a program that loads the library
3. Start at `DT_INIT` as if it were the entry point of a program
4. Take the original `DT_INIT` from the data of UPX

## Decision Outcome

Chosen option: "Call `DT_INIT` as a linker does".

### What was measured

The 13 libraries were loaded by musl on a real processor, one instruction at a time. In all of them:

* musl gives no arguments to the function. glibc gives the number of arguments, the arguments and the environment. The stub of UPX keeps those three registers and gives them to the original initialization, whatever they are.
* The stub reads the size of a page from `/proc/self/auxv`: in its second stage in 4.2.4, and in both in 5.0.0 and 5.3.1.
* It maps the code of the library again in its place, from a file in memory. The rest of the segments was never packed.
* It **calls** the original initialization, and does not jump to it. When that returns, a few instructions after the end of the code of the library unmap the stub and return to the linker.
* At the moment of that call the code and the constants are those of the original. The data differ only in what the linker did before, and in `DT_INIT`. The headers in memory are still those of the packed file: 17 bytes are different.
* The original ELF header and program headers are whole in the stack of the stub, 200 bytes above RSP in 5.0.0 and 216 in the others.

### How it is loaded

The segments are mapped where the kernel would put them, and the pages between them are taken without access, because a linker keeps the whole range of a library. RDI, RSI and RDX have what glibc gives. The return address is in a page without access that stands for the linker, and arriving there ends the run. `/proc/self/auxv` exists now for every program, with the vector that the kernel made. For a library, `AT_PHDR` and `AT_ENTRY` are zero in it, and there is no `/proc/self/exe`, because the program that wanted the library is not there.

**The relocations are not applied**, `PT_GNU_RELRO` is not protected, and the other libraries are not loaded. The memory is then the one of the file, which is what the rebuilt file needs. An initialization that calls another library crashes after it started, which is after what the analysis needs.

### How it is recognized

A file starts as a library if it is `ET_DYN`, has no `PT_INTERP`, does not say `DF_1_PIE`, has `DT_NEEDED` or `DT_SONAME`, has `DT_INIT`, and its entry point is zero or that same address. Then there is no other place where it could start, and a static position-independent program is not taken for one. `--as library` and `--as program` are for the analyst who knows better, and the report says who decided.

`DT_INIT` of the packed file is believed for one thing: where to start. So is `e_entry` in a program.

### The evidence

The strategies for a program are not used with a library, and those for a library are not used with a program.

* `library_call`, of the group `start`, weight 2: the three registers have the number of arguments, their addresses and those of the environment, in a valid stack of a program. It never counts at the address where the analysis started.
* `library_header`, of the group `memory`, weight 3: the stack above RSP has an ELF header that is not the one of the packed file, with the dynamic section in the same place, and with executable code at the address. It counts only with `library_call`. It says that the address is of the library, and not that the library starts there. That is why it is not `declared`.
* `overtaken`, which is never confirmed: after the candidate, execution entered another layer, or executed code that was written later, or arrived somewhere else with the arguments.

The last rule is stricter than the one for programs, and has one exception. The code that unmaps a packer has to be somewhere else, and UPX goes there at the end. A later place is only the way out if execution was back in older code before, its code was already there when the candidate was reached, it does not have the arguments, and the run ended 16 instructions after it or sooner.

`last_transition` and `incomplete` are not used. They look for the place that execution enters for good, and in a library that is the way out of the packer.

`passed_on` ([ADR 0042](0042-a-step-leaves-the-stack-as-it-found-it.md)) is not used either. It is about a program, which never returns, so RSP is not again as it was at the start. An initialization is called and returns, and from then on RSP is above. In the samples of UPX 4.2.4 and 5.0.0 that were looked at, the packer then goes to its way out with a `ret`, and by that rule the true start would have `passed_on`. The stub of 5.3.1 calls and returns in the same way. It would not stop a packer either, which only has to call the original initialization, as an honest one does.

### The file

It is made with the headers that are in the stack, and only if they describe the memory. The bytes of the headers go over the ones of the packed file. `DT_INIT` becomes the address where the call was seen, and only if it had the address of the stub. Nothing else changes. If there are no headers, or two that are different, there is no file: a library with a header made for it could not be loaded by anybody.

### Consequences

* Good, because the 13 libraries are unpacked, with the bytes of the original up to the end of the last segment, and a real linker loads them.
* Good, because no result of a program changed.
* Bad, because the samples are one small library in C with musl, packed in 13 ways. They say less than the 576 programs.
* Bad, because a file can only be made for a packer that keeps the headers in its stack. That was seen in UPX, and nothing says that others do it.
* Bad, because a library whose initialization writes code and executes it, or calls through a pointer with the arguments still in the registers, is inconclusive.
* Bad, because a library that only has `DT_INIT_ARRAY` is not started. No sample is like that.
* Bad, because the evidence can be forged. A packer that has the library complete, calls a function of its own layer with the arguments and a false header, and goes from there to the original one with other registers, with a jump or with a call, is believed. No sample does it, so it was not measured.
* Bad, because a library can see that no linker loaded it: its relocations are missing, and the auxiliary vector says so.

### Confirmation

`crates/tailjump/tests/suite/library.rs` packs a library and takes away or forges each part. `cargo xtask matrix` compares the 13 rebuilt libraries with the original, loads them with the linker of musl, calls their function, and fails if one is not right.

## Pros and Cons of the Options

### Execute a real dynamic linker

* Good, because nothing about the linker would be a model.
* Bad, because the one of glibc needs instructions that the emulator does not have ([ADR 0031](0031-hand-off-to-a-dynamic-linker-is-an-end.md)), and there are no binaries in the repository.
* Bad, because the relocations would be applied before the dump, and the data would not be those of the file.

### Start at `DT_INIT` as if it were a program

* Good, because it needs almost no code.
* Bad, because there is no address to return to, and the end of the initialization would be a crash.
* Bad, because the evidence about the stack of a program is not true of a function that is called.

### Take the original `DT_INIT` from the data of UPX

* Good, because it would be exact.
* Bad, because tailjump would then know a packer, and an edited file could say anything there.
