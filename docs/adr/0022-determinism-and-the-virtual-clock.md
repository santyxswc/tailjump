---
status: accepted
date: 2026-12-27
---

# Count time in instructions, and take random bytes from a seed

## Context and Problem Statement

A program can ask what time it is, wait, and ask for random bytes. The answers of the host would make each run different, and tell a sample about the machine of the analyst. Where do they come from?

## Decision Drivers

* Two runs of a file with the same options give the same report, byte by byte. A report that cannot be repeated is weak evidence.
* The crates that serve the program have no access to the host ([ADR 0004](0004-no-std-and-no-unsafe-for-what-touches-the-sample.md)).
* Samples measure time to find an emulator, and sleep to outlast an analysis.

## Considered Options

1. A virtual clock that advances with the instructions, and a generator with a seed
2. The clock and the random bytes of the host
3. Constants

## Decision Outcome

Chosen option: "A virtual clock that advances with the instructions, and a generator with a seed".

* **There is one clock**, the time-stamp counter. It advances by one with each instruction, and with each iteration of a repeated one. `rdtsc` reads it. `clock_gettime`, `gettimeofday` and `time` count it as nanoseconds, so they never contradict each other.
* **It starts at three hours**, in a machine that was turned on at the start of 2026. Both are arbitrary. A machine that has just started is one of the things that samples look for.
* **Sleeping moves the clock** and returns at once. A sample that sleeps for a month finds that a month has passed. The time of the processor does not count it, as in Linux.
* **Random bytes come from a seed**, 0 unless `--seed` gives another. The first 16 are those of `AT_RANDOM`, and the next ones are for `getrandom`.
* The numbers of the process, the user, the names of `uname` and the dates of the files are constants.

### Consequences

* Good, because a run can be repeated, also in another machine, and compared.
* Good, because a long sleep costs nothing to the analyst, and the sample cannot notice it with any clock.
* Good, because the time between two `rdtsc` is small and even. The tests that look for an emulator by its slowness do not find this one.
* Bad, because it is too even. An instruction never takes one cycle always, and a cache miss, a system call or `cpuid` costs hundreds. A sample that measures those finds the emulator. Imitating them would be another model to defend, and it would not be true either.
* Bad, because the bytes of `getrandom` can be predicted by who knows the seed. A key that a sample makes in the emulator is not a secret. It never was, for who runs it here.
* Bad, because a program that waits for a date runs until the limit of instructions if it does so without sleeping.

### Confirmation

`crates/tailjump-cli/tests/suite/run.rs` runs twice a program that writes its clocks and its random bytes, and compares the reports. `crates/tailjump/tests/suite/execution.rs` measures the time around `rdtsc` and around a sleep of eleven days. `samples/run.sh` compares two reports of every program that it runs to the end. `cargo xtask syscall-diff` has the time and the random bytes among its named differences.

## Pros and Cons of the Options

### The clock and the random bytes of the host

* Good, because every measure is plausible for a slow machine.
* Bad, because the emulator is slow, and `rdtsc` shows it at once.
* Bad, because no run can be repeated, and a report has the time of the analyst in it.

### Constants

* Good, because nothing is simpler.
* Bad, because a program that waits for the time to pass never ends, and a clock that has stopped is the easiest sign to find.
