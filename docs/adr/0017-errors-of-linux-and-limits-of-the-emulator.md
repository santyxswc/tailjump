---
status: accepted
date: 2026-12-27
---

# Return ENOMEM only when Linux would, and end the run at the limits of the emulator

## Context and Problem Statement

A program asks the simulated kernel for memory. The kernel of Linux refuses some requests: an address that is not valid, or more memory than the machine has. The emulator has limits of its own that are much lower: the pages that a run can fill, the number of mappings and the number of objects. They exist so that a sample cannot exhaust the host.

What does a system call do when it reaches one of them?

## Decision Drivers

* A sample must not exhaust the memory of the host, whatever it asks for.
* A result must not mislead. If the program takes another path because the emulator is small, the analyst has to know.
* The stubs of UPX end with `SIGTRAP` or with an exit code if a call fails. That looks like a broken file.
* A sample must not learn the limits of the emulator from an error.

## Considered Options

1. Two different answers: the error of Linux when Linux would fail, and the end of the run at a limit of the emulator
2. `ENOMEM` in every case
3. The end of the run in every case

## Decision Outcome

Chosen option: "Two different answers".

| What the program does | Answer |
| --- | --- |
| It asks for addresses that do not exist, or there is no hole of that size | `ENOMEM` for the program |
| It asks in one call for more than 8 GiB of memory that it can write, without `MAP_NORESERVE` | `ENOMEM`. It is what Linux does with its default configuration in a machine of that size |
| It reserves a terabyte that it cannot write, or with `MAP_NORESERVE` | It gets it. It takes no memory until it is written |
| It fills more pages than `max_memory` | The run ends with the limit `memory` |
| It divides its memory in more than 4096 mappings, or has more objects than descriptors | The run ends with the limit `mappings`. Linux allows 65,530 mappings |
| It opens more than 1024 descriptors | `EMFILE`, as in Linux |

In the code, a system call returns `Failure::Error` for the program or `Failure::End` for the run. A limit of the memory becomes the second one by its type, so a new system call cannot turn it into an error by accident.

### Consequences

* Good, because every error that a program receives is one that Linux gives. `cargo xtask syscall-diff` can compare them without exceptions.
* Good, because exit code 5 always means that the emulator stopped, and never that the program gave up.
* Bad, because a program that would handle the error well does not get the chance.
* Bad, because the 8 GiB are the memory of an imaginary machine. A real one with another size, or with another value of `vm.overcommit_memory`, answers otherwise.
* Bad, because a program can still notice: Linux would let it have more mappings.

### Confirmation

`crates/tailjump-linux/tests/suite/memory_calls.rs` tests a terabyte in each form and each limit. `crates/tailjump-cli/tests/suite/run.rs` has a program that asks for a terabyte and another that makes mappings without end. The fuzz target `syscall` checks that the memory stays below its limits after any sequence of calls.

## Pros and Cons of the Options

### ENOMEM in every case

* Good, because the program always goes on, as in a small machine.
* Bad, because a packed file whose stub gives up looks broken, and nothing in the report says that a higher limit would have been enough.
* Bad, because a sample can measure the limits and recognize the emulator.

### The end of the run in every case

* Good, because it is one rule.
* Bad, because programs use these errors on purpose. `MAP_FIXED` over the end of the addresses must return, or the result is wrong.
