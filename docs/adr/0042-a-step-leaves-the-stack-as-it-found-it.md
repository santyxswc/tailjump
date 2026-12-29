---
status: accepted
date: 2026-12-29
---

# Do not confirm a step that leaves the stack as it found it

## Context and Problem Statement

After [ADR 0027](0027-what-was-seen-outweighs-what-the-sample-says.md), 60 of the 640 files that the packer of this repository makes with lies still got a wrong entry point that was confirmed. All of them are one case: the program is complete, the packer takes away its header, `AT_ENTRY` and `AT_PAGESZ`, and then runs a step that has the signs of a start. This is what is known of one of them:

| Candidate | Layer | Reached by | RSP | Evidence |
| --- | ---: | --- | --- | --- |
| The step that lies, `0x10000638` | 3 | a jump | `0x7fffffffed70` | `start_stack`, `last_transition`. Confirmed |
| The program, `0x4010ae` | 3 | a jump | `0x7fffffffed70` | `start_code` |
| A function of the program, `0x4013ea` | 3 | a jump | `0x7fffffffed68` | nothing |

The loader writes the step and the program, so both are in one layer. The program has no state of a start, so its arrival did not count as a transition.

What did the step do that a program does not?

## Decision Drivers

* An answer that is wrong and looks right is worse than no answer.
* The 576 programs of UPX and the 132 files of toypack without lies stay right, and so do the 484 with lies that are right.
* The rule is a reason that holds for any packer, and not a description of ours.
* A rule that only takes confirmations away can be wrong without doing much harm.

## Considered Options

1. Look at the stack: a step leaves it as it found it, and a program keeps it
2. Do not confirm a candidate that goes for good, with a jump, to code that was complete before it
3. Recognize the stack of a start without `AT_PAGESZ`
4. Look for an address to come back to in the stack, whatever RSP is

## Decision Outcome

Chosen option: "Look at the stack". If execution arrives at new code after a candidate, with a branch that is not a call, with RSP equal to its value at the candidate or higher, and without the stack of a start, the candidate has `passed_on`. It weighs nothing, and the verdict cannot be `Confirmed`.

* **A program that starts keeps what it was given.** It calls a function, and from then on RSP is below the value that it had at the start. A step of a packer ends with a jump to a program that needs its arguments where they are.
* **If the place does have the stack of a start**, ADR 0027 already compares the two. A program in Go starts with a jump of this kind.
* **Going on to the next instruction does not count.** In the programs of UPX 3.96 and 4.2.4 that are in two layers, an instruction next to the first one is in the other layer.
* **It is written down when it happens**, in each candidate that is before. The place where execution went has little evidence, so it can be dropped from the list, and a packer could make it be.
* **It does not matter if older code was executed afterwards**, or who wrote the code. A packer controls both.

**A conditional branch that goes far makes a candidate**, as a jump does. Without this one instruction got around the rule: a step in the layer of the program that ended in a `jz` that was always taken. The program was not a candidate, and the step was confirmed also if the program had all of its signs. That was so before this decision too, and no document said it.

### Consequences

* Good, because of the 640 files none is wrong and confirmed, and the 60 are inconclusive. The 484 that were right still are.
* Good, because nothing else changed: the 576 programs of UPX and the 132 files without lies are right, and so are the answers when a part of the evidence is taken away.
* Good, because the signal adds nothing to the score. The best candidate is the one that it was, and its verdict can only go from confirmed to inconclusive.
* Bad, because the program is not confirmed in those 60. The report has both places.
* Bad, because a packer that leaves something in the stack is still believed. toypack does it with `--move-stack`: a copy of the stack one page lower, with a few instructions, and 60 of 160 files are wrong and confirmed.
* Bad, because a step that calls the program is believed too, if the program does not read its arguments. What was seen is then the same as a program that calls its first function.
* Bad, because a step next to the start of the program, in its layer, that goes there with a direct branch of less than 4096 bytes, is believed whatever the program has. Every function goes on inside itself in that way, so the program is not a candidate.
* Bad, because a program that takes its arguments off the stack and then jumps far is not confirmed. No sample does it.
* Bad, because there are more candidates: 7126 functions of the programs of UPX are in the lists, and not 6918.

### Confirmation

`cargo xtask matrix` fails if a file with lies is wrong and confirmed, unless its stack was moved, or if there are more than 60 of those. `crates/tailjump-unpack/tests/suite/scenarios.rs` has the step that leaves its stack, with a jump and with a conditional branch, a program whose first function ends in a jump, and the three things that a step can still do to be believed.

The 468 static samples of UPX, with the engine of 1.0.0:

| What the true start does later | Samples |
| --- | ---: |
| It goes, without a call and for good, to code that was complete before it | 290 |
| The same, also if older code is executed afterwards | 311 |
| It goes, with a branch that is not a call and with RSP as it was or higher, to code with the stack of a start: Go | 18 |
| The same, to code without the stack of a start | 0 |

In toypack with lies, the last row is the 60 that were wrong, and no other candidate that was confirmed.

## Pros and Cons of the Options

### A jump to code that was complete

* Good, because it does not depend on the stack.
* Bad, because 290 true starts of 468 do it. In a program with musl, the function that the start calls ends in a jump to `__libc_start_main`, and that one ends in a jump too.

### The stack of a start without `AT_PAGESZ`

* Good, because it would find a stack that was moved.
* Bad, because an auxiliary vector can be left without anything that a small program misses, and then there is little to recognize.

### An address to come back to

* Good, because it would find a stack that was moved.
* Bad, because a `call` to the next instruction leaves one, and it is one instruction more for the packer.
* Bad, because a program in Go changes to the stacks of its goroutines, where the outermost address was not left by a call.
