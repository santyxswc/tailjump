---
status: accepted
date: 2026-12-28
---

# Make a file of /proc only when what it says is true in the emulator

## Context and Problem Statement

[ADR 0016](0016-virtual-files-and-own-path.md) gives the program its own file and those that the analyst named. Anything else does not exist. Programs that look for a debugger read `TracerPid` in `/proc/self/status`, and a machine without that file is a stranger thing than one with a debugger.

May the emulator make up a file that nobody named?

## Decision Drivers

* No path that the program gives may reach the file system of the host.
* Two runs with the same options give the same report.
* A file that contradicts the rest of the emulator gives it away as much as one that is missing.
* The analyst has to know which files are made up.

## Considered Options

1. Make the files whose contents follow from the state of the process, one by one
2. None, as until now
3. Text that looks like that of a common machine, for everything that programs read in `/proc`

## Decision Outcome

Chosen option: "Make the files whose contents follow from the state of the process". It completes ADR 0016, which stays as it is. These are all of them:

| Path | What it is |
| --- | --- |
| `/proc/self/exe` | The link to the program, from ADR 0016 |
| `/proc/self/status`, and the same with the number of the process | Made each time that it is opened: the name, the numbers of the process and of the user, one thread, and who traces it. `TracerPid` is 0, or the parent after `PTRACE_TRACEME` |

The numbers are the ones that `getpid`, `getppid` and `getuid` give. The lines about memory, signals and processors are left out, because the emulator would have to invent them.

A file that the analyst gives with the same path goes first. The file can be read and not written, and `readlink` says that it is not a link.

### Consequences

* Good, because the most common question about a debugger has the answer of a normal machine.
* Good, because nothing is read from the host.
* Bad, because the file is shorter than that of Linux, and a program that looks for `VmRSS` notices.
* Bad, because `/proc/self/maps`, `/proc/cpuinfo` and `/proc/version` still do not exist, and [a program finds the emulator that way](../anti-emulation.md). The first one follows from the memory and could be added under this rule.

### Confirmation

`crates/tailjump-linux/tests/suite/file_calls.rs` opens, reads and describes the file, and gives another one in its place. `samples/redpills/tracer-pid.c` reads it here and on a real kernel.

## Pros and Cons of the Options

### None

* Good, because there is one rule less.
* Bad, because the first thing that a program asks about a debugger gives the emulator away.

### Text of a common machine

* Good, because more programs would go on.
* Bad, because each text has to agree with `cpuid`, `uname`, the memory and the clocks, and nobody would check that it does.
