---
status: accepted
date: 2026-12-24
---

# Check fidelity against two reference CPUs that never leave the tests

## Context and Problem Statement

An emulator that computes a flag wrongly still runs. The error shows much later, as a branch taken the wrong way in a sample nobody has seen before. Tests written by hand from the manual repeat the misunderstandings of the person who read it. An independent reference is needed.

The candidates bring their own problems. Driving the real processor one instruction at a time takes `ptrace` and `unsafe` code. Unicorn is written in C and licensed under GPL-2.0, while this project is published under Apache-2.0.

What are the semantics checked against, and how is the reference kept out of what users receive?

## Decision Drivers

* The reference must be independent of the code under test.
* When two references disagree, there must be a way to decide.
* The published crates have no `unsafe` code of their own and bring no C code.
* The license of a test tool must not reach the published artifacts.
* The tests must run on ordinary CI machines.

## Considered Options

1. The real CPU through `ptrace` and Unicorn, both in unpublished test crates
2. The real CPU only
3. Unicorn only
4. Tables of cases written from the manual

## Decision Outcome

Chosen option: "The real CPU through `ptrace` and Unicorn, both in unpublished test crates".

Each supported instruction is executed with random registers, flags and memory in the emulator and in both references, and the resulting states are compared. The real CPU has the last word. The native reference executes generated instructions, never a sample.

Some results are undefined by the architecture, such as certain flags after a multiplication, and differ between vendors. The instruction table declares them for each instruction and the comparison leaves them out. The model of the CPU is recorded with each native result.

Both references implement one trait and live in crates marked `publish = false`. No published crate depends on them, not even as a development dependency.

The project is licensed under Apache-2.0. The licenses of its dependencies are restricted to an allow-list of permissive licenses. Unicorn is an explicit exception, limited to the test crate that uses it.

### Consequences

* Good, because an error has to be present in the emulator and in two unrelated implementations to pass unnoticed.
* Good, because the published artifacts contain no code from Unicorn, so its license does not extend to them.
* Good, because either reference can be missing: on an arm64 machine Unicorn still works, and if Unicorn does not build the real CPU still works.
* Bad, because building the full test suite needs a C toolchain and takes longer. Unicorn is behind a feature that is off by default, so everything else still builds without one.
* Bad, because the native reference needs `unsafe` code. It is confined to its test crate, with the reason written next to each use.
* Bad, because the native reference only knows the instructions of the machine it runs on, and Unicorn has errors of its own. Each difference has to be investigated before it can be explained.

### Confirmation

The differential tests will run in CI with a fixed minimum of cases per instruction, and a difference without a written explanation will fail them. A license check in CI will reject any dependency outside the allow-list. The project check on the dependency graph will fail if a published crate depends on a test crate.

## Pros and Cons of the Options

### Both references

* Good, because they fail in different ways and one can settle doubts about the other.
* Bad, because there are two harnesses to maintain.

### The real CPU only

* Good, because it is the definition of correct behavior and has no license.
* Bad, because the tests would only run on x86-64 machines.
* Bad, because the behavior of one processor model could be taken for that of the architecture.

### Unicorn only

* Good, because it is easy to drive and runs on any host.
* Bad, because it is another emulator. Copying one of its errors would look like success.

### Tables written from the manual

* Good, because they need no reference, and they document the edge cases. They are kept as unit tests.
* Bad, because the same person reads the manual for the code and for the test.

## More Information

* Unicorn: <https://github.com/unicorn-engine/unicorn>
* [ADR 0004](0004-no-std-and-no-unsafe-for-what-touches-the-sample.md), on `unsafe` code in the published crates.
