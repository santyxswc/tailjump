---
status: accepted
date: 2026-12-27
---

# Describe each system call from memory when it is made, and end the run at `execve`

## Context and Problem Statement

What shellcode does is what it asks the kernel for. A list with numbers and registers does not say that it connects to an address and starts a shell. Many of those calls do not exist in the emulator, or end in another program.

Where are the arguments decoded, how many calls does the report keep, and what happens when the program calls `execve`?

## Decision Drivers

* What a call asks for is worth knowing also if the emulator does not have it.
* A program can make millions of calls, and can choose the size of each string.
* A program should not be able to hide a call behind many others.
* `execve` replaces the program. The emulator has no other one to run.
* The codes of [ADR 0015](0015-exit-codes-and-escaped-output.md) keep their meaning.

## Considered Options

For the arguments:

1. A table of the calls with the kind of each argument, read before the call is answered
2. Each call that the emulator has describes itself when it runs

For `execve`:

1. The run ends with an outcome of its own, `executed`, and code 0
2. The run ends as with a call that the emulator does not have, with code 6
3. It returns an error to the program, which goes on

## Decision Outcome

Chosen options: "A table of the calls", and "The run ends with an outcome of its own, `executed`, and code 0".

* `tailjump-linux` has the table, for about 110 calls: the name of each argument in the manual of Linux, and whether it is a number, flags, a path, a list of strings, bytes or the address of a socket. The memory is read just before the call is answered.
* The report has the first 64 calls with each number, up to 1024, and how many there were. Text has a limit: 512 bytes of a path, 32 strings of 256 bytes, 64 bytes of data.
* The fields are new in `tailjump.run/1`: `format`, `os`, `arch`, `system_calls`, `trace` and `coverage`. No other one changed, so the number of the schema is the same. `executed` is a new value of `kind`.
* `execve` and `execveat` check the path, the lists and the descriptor, with the errors of Linux. They do not look at whether the file exists: the files of the machine that the sample was made for are not known. If nothing is wrong, the run ends.
* The code is 0. The program did everything that it does by itself, and the emulator did not lack anything for it.

### Consequences

* Good, because the address of a `connect` is in the report whether the emulator has the call or not.
* Good, because a million calls to `write` do not push out the `connect` that comes after them.
* Good, because the trace has the same descriptions.
* Bad, because a call can be in the table and not in the emulator, or the opposite. A test checks that each one that is answered has a description.
* Bad, because a program that tries several shells in a row, as if the first ones did not exist, ends at the first one.
* Bad, because what follows a `fork` is not seen: the emulator does not have that call.

### Confirmation

`crates/tailjump-linux/tests/suite/description.rs` has each kind of argument, with what cannot be read, and any call with any argument. The values of the flags were compared with the headers of a real system by a program in C. `crates/tailjump/tests/suite/observing.rs` has the limits and the shape of a reverse shell.

## Pros and Cons of the Options

### Each call describes itself

* Good, because the two cannot disagree.
* Bad, because the calls that matter in shellcode are those that the emulator does not have yet.

### Code 6

* Good, because the emulator does stop there.
* Bad, because 6 asks for a better emulator, and none would change this answer.

### An error for the program

* Good, because more of the program is seen, such as the other shells that it tries.
* Bad, because after an error most programs give up, and the report would end in an exit that never happens on a real machine.
