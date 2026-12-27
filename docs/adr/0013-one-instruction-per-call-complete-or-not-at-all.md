---
status: accepted
date: 2026-12-27
---

# Execute one instruction per call, completely or not at all

## Context and Problem Statement

[ADR 0002](0002-own-instruction-representation.md) decided what the engine executes and [ADR 0003](0003-exits-instead-of-callbacks.md) how it returns. Between the two there is the function that applies one instruction to the registers and the memory. The run loop, the hooks, the tracking of written bytes and the comparison with a real processor will all be built on it, so what it promises matters more than how it computes.

What is one step of the engine, what is left after a step that fails, and what does it do where the architecture says nothing?

## Decision Drivers

* The processor makes faults restartable. A sample can install a handler, repair the cause and return to the same instruction.
* A `rep movsb` with a count chosen by the sample must not escape the limits of the run loop.
* What the sample did wrong and what the emulator cannot do are different answers, and an analyst must not mistake one for the other.
* The semantics will be compared with a real processor that is stopped after each instruction ([ADR 0005](0005-reference-cpus-are-test-only.md)).
* Some results are undefined, and they differ between processors.

## Considered Options

About the size of a step:

1. One instruction, and one iteration of a repeated string instruction
2. One instruction, with all of its iterations
3. A block of instructions

About a step that fails:

1. The instruction is ordered so that nothing changes before the last thing that can fail
2. The state is copied before each instruction, and restored after a failure
3. What had changed stays changed

About undefined results:

1. They are declared by a function, and the emulator produces what a real processor was measured to produce
2. They are left out of the documentation, and produce whatever is easiest
3. An undefined result ends the analysis

## Decision Outcome

Chosen options: "One instruction, and one iteration of a repeated string instruction", "The instruction is ordered so that nothing changes before the last thing that can fail" and "They are declared by a function, and the emulator produces what a real processor was measured to produce".

**A step.** `step` fetches, decodes and executes the instruction at RIP. `fetch` and `execute` are its halves, and a cache of decoded instructions will replace the first. The result says whether the instruction finished, is still repeating or was a system call. While it repeats, RIP stays on it and the registers are those after the iteration, as in a processor that is traced. A run loop counts iterations without knowing about them, and it can stop between two.

**A system call** sets RCX, R11 and RIP as the processor does, and is returned to the caller.

**Failures.** No instruction of the list writes to two places of memory. So each one reads and checks everything, does its only write, which the memory makes complete or not at all ([ADR 0010](0010-memory-as-objects-and-mappings.md)), and changes the registers at the end. An operand that is read and written asks for the permission to write first, as the processor does, so the fault is about the write. Shifts by zero do it too.

**Three kinds of error** are kept apart:

| Error | Meaning | Whose it is |
| --- | --- | --- |
| Exception | A divide error, an invalid opcode, a stack fault, a general protection fault or a page fault | The sample's. A simulated system can turn it into a signal |
| Unsupported | A valid instruction without semantics here | The emulator's. It ends the analysis |
| Limit | A write needs more pages than were granted | The host's. It ends the analysis |

A non-canonical address is a stack fault when the access goes through the stack segment and a general protection fault otherwise. The difference is visible to a program, because Linux sends `SIGBUS` for the first and `SIGSEGV` for the second. A branch to such an address faults at the branch, and changes nothing.

**Undefined results.** `undefined` takes an instruction and the state before it and returns the flags that the Intel manual leaves undefined, and whether the destination is. It depends on the state because the manual does: a shift leaves OF undefined unless the count is one. The table of what is produced instead is in its documentation. The values are those of an AMD Zen 3 processor, measured with random operands. They are one consistent processor, and not a mixture.

**Every operation is in one `match` without a catch-all arm**, in `execute` and in `undefined`. Adding one to the list does not compile until both have an answer.

### Consequences

* Good, because after any error the state is the one before the instruction, and it can be shown, saved or resumed.
* Good, because a comparison with a processor that is stepped needs no translation of states.
* Good, because registers are not copied for each instruction, which would cost more once the vector registers exist.
* Bad, because the order inside each instruction is a rule that the compiler does not check. An instruction that writes to two places would need another mechanism.
* Bad, because a long `rep` costs a decoding and a call for each element until there is a faster path.
* Bad, because an undefined flag can reveal the processor that is being imitated, and the values were not measured on Intel.
* Bad, because an encoding of more than 15 bytes is reported as an invalid opcode, and a processor raises a general protection fault. The decoder does not tell one from the other.

Intel and AMD also differ in results that are not declared as undefined. The one that was found is a `rep` with the prefix 67 and ECX at zero: the commit that added `string_registers_quirk` to KVM says that Intel processors clear the upper half of RCX, and that recent ones also update the upper halves of the pointer registers. The AMD processor that was measured leaves all of them, and so does the emulator. No Intel processor was measured here.

### Confirmation

Tests in `crates/tailjump-core/tests/suite/` have a case for every instruction with memory that fails, and assert that registers, flags, memory and the generation of each page are the same. Sums and differences of 8 bits are checked for every pair of operands against their definition, and shifts against moving one bit at a time. Random bytes are executed in random states in `crates/tailjump-decode-iced/tests/suite/execution.rs`, and the fuzz target `step` checks the same properties. The differential tests of ADR 0005 will use `undefined` to leave out what cannot be compared.

## Pros and Cons of the Options

### One iteration in each step

* Good, because the limits and the hooks see every element that is written.
* Bad, because of its cost.

### All the iterations in one step

* Good, because it can be a copy of memory.
* Bad, because the sample chooses how long a step takes.
* Bad, because a fault in the middle leaves the state of a part of the instruction, so this would be the exception to the rule about failures.

### A block of instructions

* Good, because it is the fastest one.
* Bad, because it is a run loop, with its limits and its hooks, and not a definition of what an instruction does. It can be built on top.

### Copying the state before each instruction

* Good, because no instruction can break the rule for registers.
* Bad, because memory would still need the same care, or a snapshot for each instruction.

### Leaving what had changed

* Good, because it is the simplest one.
* Bad, because a `push` that faults would move RSP twice when it is executed again.

### Not documenting the undefined results

* Good, because there is nothing to maintain.
* Bad, because the comparison with a processor would find differences that nobody can explain.

### Ending the analysis at an undefined result

* Good, because the emulator would never invent anything.
* Bad, because almost every `xor` leaves AF undefined, and no program looks at it.

## More Information

* Intel 64 and IA-32 Architectures Software Developer's Manual, volume 2, the section "Flags Affected" of each instruction. It was read in the copy at <https://www.felixcloutier.com/x86/>.
* Linux kernel, commit 428e3d08574b ("KVM: x86: Fix zero iterations REP-string"), which added `string_registers_quirk` to `arch/x86/kvm/emulate.c`.
