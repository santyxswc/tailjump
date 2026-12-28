---
status: accepted
date: 2026-12-27
---

# Let what was seen outweigh what the sample says about its entry point

## Context and Problem Statement

[ADR 0019](0019-candidates-and-a-verdict-by-evidence.md) decides with evidence, and says that the weights are an opinion until they are measured with many packers. UPX does not lie. The packer of this repository does, when it is told to: a step of it writes its own address in the ELF header and in `AT_ENTRY`, leaves the stack as at the start, and begins with the instruction that programs begin with. A sample can write all of that, because all of it is its own memory and its own registers.

With 640 files packed that way, the engine confirmed the wrong address in 289. There was a second problem that needed no lies. In 52 of the 370 samples of UPX `last_transition` was at a function of the program, and only the header, `AT_ENTRY` and the stack kept the answer right.

What makes a wrong answer that is confirmed harder to get, without rules for one packer?

## Decision Drivers

* An answer that is wrong and looks right is worse than no answer.
* What the engine sees, which is who wrote each byte, when, and what was executed after it, is not something that the sample says. The sample has to do it.
* The 370 samples of UPX stay right.
* The weights are not fitted to the packer that measures them.

## Considered Options

1. Use the order of the writes and of the starts against a candidate, and ask for evidence about starting
2. Lower the weights of what a sample can write
3. Do not count a header or an auxiliary vector that the sample wrote
4. Ask for evidence of three groups

## Decision Outcome

Chosen option: "Use the order of the writes and of the starts against a candidate, and ask for evidence about starting". Each part is a reason that holds for any packer:

* **A step that comes before the program was written is not the program.** The engine keeps when the code of each candidate was written. If execution ended up in code that was written after a candidate was reached, that candidate has `incomplete`, with a weight of −10. That is more than everything that can be said for it.
* **Two starts contradict each other.** If execution leaves a candidate for good to another place where a program could start, it has `overtaken`. It has no weight, and the verdict cannot be `Confirmed`: it is `Inconclusive`, with the reason `Contradicted`.
* **Layers that call each other are one program.** A call, or going on to the next instruction, enters nothing if the code was already there. Neither does a jump, after a place that had the state of a start, to one that does not.
* **A program can start with a jump to the rest of it.** Those of Go do. If a place with the state of a start jumps after a few instructions to another one that has it too, in its layer or in an older one, both are the program and the first one is its start. This was added with the samples of Go: UPX 3.96 and 4.2.4 leave a program in two layers, the jump went from one to the other, and the true start was contradicted in four files. The layer matters because the last jump of a packer goes to newer code.
* **That execution never came back does not say that a program starts.** `last_transition` and `writer_gone` are true of every function that runs late. A verdict needs one more group, about the start, what is declared or the code. This is what was done with `sealed` for the same reason.
* **A header counts only with the stack of a start**, as `AT_ENTRY` already did. The kernel gives both at once.

### Consequences

* Good, because no sample of UPX changed, and `last_transition` is at the entry point of 368 of them, and not of 318.
* Good, because of the 640 files with lies 60 are wrong, and not 289, and 484 are right, and not 274.
* Good, because a step that lies before the program is written is never confirmed, whatever it says.
* Bad, because a lie can still turn an answer into "inconclusive". The candidates are in the report, and `--oep` takes one.
* Bad, because a program that writes code, jumps to it and never goes back looks like a step of a packer, and its true entry point has `incomplete`. The verdict is then inconclusive. What a just-in-time compiler does, which is to call what it wrote, is not affected.
* Bad, because a program that has no sign of a start at all, not even in its stack, is not confirmed any more by the order alone.
* Bad, because a step that a packer wrote after the program, that leaves the stack as at the start and only jumps to the program is taken for its start. That address works, and is not the original one. No sample measures it.
* Bad, because a packer that has the program complete, takes all the signs away from it and then lies is still believed. Those are the 60. [`unpacking.md`](../unpacking.md#who-can-forge-each-signal) says who can forge each signal.

### Confirmation

`cargo xtask matrix` measures the samples of UPX and those of toypack, and fails if one that was right is not, or if more than 60 are wrong. `crates/tailjump-unpack/tests/suite/scenarios.rs` has a step that lies before the program is written, another one after it, with a jump and with a call, and layers that call each other.

The first version of this change was wrong, and the matrix said so. It took the second instruction of a program for another start, because a packer had written it again and the stack was still untouched, and 50 samples of UPX became inconclusive. The rule was corrected and no weight was.

## Pros and Cons of the Options

### Lower the weights

* Good, because it is one number.
* Bad, because the number that is right for one packer is wrong for the next one, and a sample can add up other lies.

### Do not count what the sample wrote

* Good, because it is exact about who can lie.
* Bad, because everything in the memory of an unpacked program was written by the sample. UPX writes the header and `AT_ENTRY` too, and it tells the truth.

### Three groups

* Good, because more has to be forged.
* Bad, because the sample can forge three as well as two: the stack, the header and the first instruction are three groups.
