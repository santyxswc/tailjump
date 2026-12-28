---
status: accepted
date: 2026-12-27
---

# Run bare code as a process that Linux started, without what comes from an ELF file

## Context and Problem Statement

Shellcode is code without a file format. It is meant to run in a process that somebody else started, in memory that it can usually write and execute. Nothing in it says where it goes, where it starts or what the registers have.

What does the emulator give it, and who says that a file is bare code?

## Decision Drivers

* Any file can be decoded as x86-64, so a guess would run damaged executables and texts as code.
* Shellcode that decrypts itself writes over its own bytes.
* It has to be repeatable, and what is made up has to be written down.
* The unpacker, the traces and the coverage should work with it without rules of their own.

## Considered Options

1. An option, `--raw`, and a process as `execve` makes it with everything that does not come from an ELF file
2. The same, when the file is not an ELF file, without an option
3. Wrap the code in an ELF file in memory, and run that one

## Decision Outcome

Chosen option: "An option, `--raw`, and a process as `execve` makes it".

* The code is mapped at `--base`, `0x400000` unless it is given, a multiple of 4096. It can be read, written and executed. It starts at its first byte, or at `--entry` bytes from there.
* The stack is the one of a program, with the arguments, the environment and the auxiliary vector, and it can be executed. `AT_PHDR` is 0 and `AT_ENTRY` is the first instruction. The general registers are zero.
* The file that the program sees as itself has the bytes of the code.
* `unpack` and `disasm` have the option too. An address that is not valid, or a file without a byte, is an error of usage, with code 2.
* The reports say `raw` in `format`.

### Consequences

* Good, because a file is only run as code if somebody says so.
* Good, because shellcode that decrypts itself is a layer as any other, and `unpack --raw` finds the code that it hides. The new file is an ELF file that can be run.
* Bad, because shellcode that expects something of the process where it is injected does not find it: a register with its address, an open socket, a library.
* Bad, because the memory has more permissions than some targets give, so a sample that only works because of that is not noticed.

### Confirmation

`samples/raw.sh` runs four pieces of shellcode written for it. Three of them also run on the processor when they are built. `crates/tailjump-linux/tests/suite/description.rs` has the addresses that are refused.

## Pros and Cons of the Options

### Without an option

* Good, because there is nothing to remember.
* Bad, because an executable with one wrong byte in its header would be run from that header.

### Wrap the code in an ELF file

* Good, because there would be one way to start a program.
* Bad, because the headers would be in the memory and in `/proc/self/exe`, and the report would talk about a file that nobody has.
