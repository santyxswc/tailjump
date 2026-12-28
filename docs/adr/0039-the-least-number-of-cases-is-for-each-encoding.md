---
status: accepted
date: 2026-12-28
---

# Ask for a least number of cases for each encoding, and not for each instruction

## Context and Problem Statement

The comparison with the processor and with Unicorn made 10,000 cases of each instruction. `mov` is one instruction there, with all its encodings, and `cmovcc` is one with its sixteen conditions. The report had almost a million cases and did not say how many the encoding with the fewest had. The aim is 10,000 for each one. How is that known?

## Decision Drivers

* An encoding that is almost never made is an encoding that is not tested, and nobody notices.
* A case that one side cannot answer is not a comparison.
* It has to fit in the job that runs on every change.

## Considered Options

1. Count the cases that both sides answered for each encoding, and go on until each one has enough
2. More cases for each instruction, until the average is high enough
3. Ten thousand cases for each encoding in a job once a week

## Decision Outcome

Chosen option: "Count the cases that both sides answered for each encoding, and go on until each one has enough".

An encoding is a `Code` of iced-x86, which is a line of the manual: an operation with the kind and the size of its operands. The encodings of an instruction take turns, and the instruction goes on after its cases until each one has the least number. The command fails if one does not get there after a limit of attempts, and the report says which one has the fewest.

One encoding is left out by name, `loop` with the prefix 67. The emulator refuses it.

On the machine of the author it is 626 encodings, 6.9 million cases for each pair and two and a half minutes with four threads, so it runs on every change.

### Consequences

* Good, because "10,000 for each encoding" is something that the command checks, and not a sentence.
* Good, because an encoding that is added to the engine has its cases without anybody asking for them.
* Bad, because the job takes several times as long as before.
* Bad, because a number of cases is not a proof. The values are chosen at the edges, and a mistake with one value in 2^64 can still be there.

### Confirmation

The job `difftest` of the CI, with `--least 10000`. The recorded result is in [the document about fidelity](../fidelity.md).

## Pros and Cons of the Options

### More cases for each instruction

* Good, because it changes one number.
* Bad, because the encodings are chosen at random, so the ones with little chance still have few, and nothing says how many.

### A job once a week

* Good, because the changes wait less.
* Bad, because a mistake is found days later. It is not needed: it fits.
