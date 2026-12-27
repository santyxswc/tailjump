---
status: accepted
date: 2026-12-27
---

# Rebuild a file only for an entry point that is confirmed or chosen, and create it private

## Context and Problem Statement

`tailjump unpack` ends with a verdict about the original entry point: confirmed, inconclusive or none. It can make a file from the memory at any candidate. The file is the program that somebody hid, often malware.

When is a file written, how is it created, and what does a script learn from the exit code?

## Decision Drivers

* A file on the disk looks like an answer, also to whoever did not read the report.
* An analyst who knows more than the tool must be able to go on.
* Nobody should run the result by accident, and it must not replace something else.
* A script decides with the exit code ([ADR 0015](0015-exit-codes-and-escaped-output.md)).
* The program often fails after it was unpacked, because the emulator lacks a system call that the program needs and the packer does not.

## Considered Options

1. A file only for a confirmed entry point, or for the one that the analyst chooses with `--oep`
2. Always a file, from the best candidate, with an exit code that says how good it is
3. A file from the best candidate with another name, such as `OUT.inconclusive`

## Decision Outcome

Chosen option: "A file only for a confirmed entry point, or for the one that the analyst chooses".

| Exit code | Meaning in `unpack` |
| --- | --- |
| 0 | The entry point was confirmed or chosen, and the program was rebuilt |
| 5 | The same, and the program does not fit in the limits of a file |
| 8 | No entry point was confirmed, or execution did not arrive at the one that was chosen. There is a report and no file |

1 to 4 are as in `run`, and so is 6 for a program that needs an interpreter. How the run ended is in the report and not in the code: a program that crashes after it was unpacked was unpacked.

An inconclusive verdict names its best candidate. `--oep` with that address accepts it. If there is an `--oep`, no other candidate gives a file, even a confirmed one.

The file is created with `O_CREAT | O_EXCL`, mode 0600. An existing destination is refused, and also a symbolic link, wherever it leads: POSIX makes `O_EXCL` fail on one, so `O_NOFOLLOW` would add nothing. The destination is looked at before the analysis too, because that can take a minute. If the file cannot be written to the end, what was written is removed. The path is only what the analyst typed. The report has a warning about what the file is.

### Consequences

* Good, because a file that exists is an answer that has reasons.
* Good, because the result cannot be executed without a `chmod`.
* Good, because the library has the same rule, so other tools get it too.
* Bad, because accepting an inconclusive candidate takes a second run. It is the same run, since they are deterministic.
* Bad, because a script that only wants whatever there is needs the report to find the address.

### Confirmation

`crates/tailjump-cli/tests/suite/unpack.rs` checks the mode of both files, an existing destination, a link that leads nowhere and one that leads to a file, and the codes 0, 1, 3, 6 and 8. `crates/tailjump/tests/suite/unpacking.rs` checks which candidates give a file.

## Pros and Cons of the Options

### Always a file

* Good, because there is always something to look at.
* Bad, because in the samples of UPX the best candidate of a dynamic program is the stub, and the file would be the stub.
* Bad, because whoever ignores the exit code takes a guess for an answer.

### A file with another name

* Good, because the name says what it is.
* Bad, because the tool writes to a path that the analyst did not give.
