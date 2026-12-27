---
status: accepted
date: 2026-12-27
---

# Give each way of stopping its own exit code, and write the output of the sample as escaped text

## Context and Problem Statement

`tailjump run` executes a program that belongs to an adversary. A script that runs it over many files has to know what happened without reading the report: the program ended, the emulator lacks something, or a limit was reached. The exit codes 0 to 5 already have a meaning in `info` and `disasm`.

The program also writes bytes, any bytes. They go to a terminal in the text format and into a string in the JSON report. JSON strings cannot hold bytes that are not Unicode.

Which exit code does each ending have, and how are the bytes of the program written?

## Decision Drivers

* A script must be able to tell "the emulator is not good enough" from "the program is broken", because the answer to each one is different.
* A sample must not be able to choose the exit code of the tool, or it could pretend that the analysis failed.
* The codes that exist keep their meaning.
* No byte of the output may be lost, and none may reach a terminal as it is.
* An analyst reads the JSON report too.

## Considered Options

About the exit code:

1. A code for each kind of ending. The code of the program is only in the report
2. The exit code of the program, as `env` or `timeout` do
3. 0 whenever there is a report

About the output:

1. Text with `\xNN` escapes, the form that the reports already use
2. Base64
3. A string if it is UTF-8, and Base64 if it is not

## Decision Outcome

Chosen options: "A code for each kind of ending" and "Text with `\xNN` escapes".

| Code | Meaning in `run` |
| --- | --- |
| 0 | The program ended by itself, with any code |
| 5 | A limit was reached |
| 6 | The emulator lacks an instruction, a system call or the interpreter |
| 7 | Linux would have killed the program |
| 8 | Not used yet. It is for an unpacker that finds no original entry point |

1 to 4 are the same as in the other commands. 6 is also the code of a dynamically linked program, which does not start. It is a limit of the emulator and not a defect of the file, so 3 would be wrong.

The output is a list of pieces with their stream. Each one is the text that `escape_data` gives: printable characters stay, and every other byte and the backslash become `\xNN`. The backslash is escaped, so the original bytes can always be recovered.

### Consequences

* Good, because a script decides with the exit code alone, and a sample cannot imitate a failure of the tool.
* Good, because one rule covers every string that comes from a sample, in every report.
* Good, because most output can be read directly in the JSON report.
* Bad, because the exit code of the program needs the report. Whoever wants to use `tailjump run` in the place of the program cannot.
* Bad, because a reader has to undo the escapes, and binary output takes up to five times its size. The limit of output bounds it.
* Bad, because a program that crashes after an unknown system call gets 7 and not 6. The emulator cannot know whether one caused the other. The report has the unknown calls, and `--strict-syscalls` stops at the first.

### Confirmation

`crates/tailjump-cli/tests/suite/run.rs` has a test for each code and for hostile output. `mutation.rs`, next to it, runs a thousand mutated files and accepts only documented codes. `samples/run.sh` does the same with every sample.

## Pros and Cons of the Options

### The exit code of the program

* Good, because it is what a user of `qemu-x86_64` expects.
* Bad, because the sample chooses it, and all the values are taken: nothing is left for the endings of the emulator.

### 0 whenever there is a report

* Good, because it is the simplest rule.
* Bad, because every script has to parse the report to find out that nothing was analyzed.

### Base64

* Good, because every language decodes it, and its size is known.
* Bad, because nobody can read it, and what most programs write is text.

### A string or Base64

* Good, because text is readable and bytes are compact.
* Bad, because the sample chooses the form with one byte, and every reader has to handle both.
* Bad, because the string form would still need escapes for what a terminal interprets.
