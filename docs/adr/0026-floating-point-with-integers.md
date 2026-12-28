---
status: accepted
date: 2026-12-27
---

# Compute floating-point numbers with integers, and only those that programs were seen to use

## Context and Problem Statement

The announced processor has SSE2, and with it floating-point numbers ([ADR 0021](0021-cpuid-as-a-contract.md)). The programs of UPX since 4.2.4 calculate their progress with them, so they stopped there, and with them the proof that an unpacked program also runs in the emulator.

How is a floating-point operation executed so that its result, its rounding and its exceptions are those of the processor? And which ones?

## Decision Drivers

* A wrong bit in a result is as bad as a wrong flag of an addition: nothing stops, and the program goes another way later.
* The result must not depend on the machine where the emulator runs, or on how it was compiled.
* MXCSR is part of the state: four ways to round, six exceptions that stay noted, and a mask for each one.
* The engine is `no_std`, and forbids the arithmetic that can overflow and the conversions that lose bits.
* What is announced and not executed ends the run with a clear message. It is a gap and not an error.

## Considered Options

1. Integer arithmetic, written here
2. The types `f32` and `f64` of Rust
3. A library of floating-point arithmetic in software
4. The instruction of the host

## Decision Outcome

Chosen option: "Integer arithmetic, written here", for the instructions that the samples were measured to execute.

### What was measured

Each program was executed on the processor one instruction at a time, to its end or to its first instruction of x87. Copies and logic between whole registers were already supported.

| Programs | Floating-point instructions | Then |
| --- | --- | --- |
| UPX 4.2.4, 5.0.0 and 5.3.1, unpacked, without arguments and with three | `cvtsi2ss`, `cvtsi2sd`, `divss`, `divsd`, `ucomiss`, `ucomisd`, `movss` | They end. None uses x87 |
| `float.c` with musl, which prints a number | `movsd` | `fld` |
| `float.c` with glibc | `movsd`, `ucomisd` | `fnstcw` |

So the engine has four operations, `movss`, `divss`, `ucomiss` and `cvtsi2ss`, each one with 32 and 64 bits. There is no addition, no square root and no conversion to an integer, because nothing that was measured uses one. `ldmxcsr` is not there either: a program cannot change MXCSR, and the state that the harness or a caller gives can have any value.

### What the operations do

* They round as MXCSR says, and add to it the exceptions that they find.
* An exception that is not masked is #XM. The destination stays as it was, the exceptions are in MXCSR, and Linux sends `SIGFPE`. With #BP it is the other exception that changes something ([ADR 0013](0013-one-instruction-per-call-complete-or-not-at-all.md)).
* The operands are looked at first. If one of their exceptions is not masked, those of the result are not known.
* The result of two NaNs is the first one, made quiet.
* The bits FTZ and DAZ work. The manual lets a processor lack DAZ, and says to look in the mask that `fxsave` writes. GCC sets it without asking when it compiles for 64 bits, because all those processors have it, so the emulated one has it too. `fxsave` is not executed.

x87 stays out of 1.0 ([ADR 0001](0001-scope-of-1-0.md)). A program that gets to it ends with exit code 6.

### Consequences

* Good, because UPX's own programs run to their end, packed, and also as the emulator unpacked them.
* Good, because the result is the same on every machine, and has no `unsafe` and no new dependency.
* Bad, because a program with an addition of two numbers stops. The next one that matters has to be measured and added.
* Bad, because a division takes a division of 128 bits, which is slow. What it costs was not measured.

### Confirmation

The differential compares the numbers, the flags and MXCSR with the processor, with operands and masks chosen at the edges. `testing/emulated/tests/suite/main.rs` checks that the divisions of a campaign find each exception, with its mask and without it, and round in the four ways. `crates/tailjump-core/tests/suite/float.rs` has each rule with its numbers. `samples/run.sh` runs the programs of UPX to their end.

## Pros and Cons of the Options

### The types of Rust

* Good, because it is one line for each operation, and fast.
* Bad, because they only round to the nearest, and do not say which exceptions there were. Both would have to be found out again with integers.
* Bad, because the language does not promise which NaN is the result.

### A library

* Good, because somebody else has tested it.
* Bad, because it is a dependency in the innermost crate, for four operations.
* Bad, because the libraries follow IEEE 754, and what is left is what each processor adds: which NaN, when a number is too small, which exceptions hide the others.

### The instruction of the host

* Good, because it is the reference itself.
* Bad, because it needs `unsafe`, and changing MXCSR behind the compiler is undefined behavior in Rust.
* Bad, because it only works on x86-64.
