# Threat model

tailjump processes data written by an adversary, and an analyst reads the result in a terminal. This document says what is protected, from whom, and with which controls. The controls are design decisions. The Status column says which are in place, with the test that shows it, and the version in which the others are planned.

## What is protected

* **The host of the analyst:** its files, its network, its processes and its memory.
* **The availability of the analysis:** the tool ends, within limits the analyst knows, whatever the input is.
* **The terminal and the tools that read the output:** text from the sample is shown as text and never interpreted.
* **The honesty of the result:** what the tool could not do is reported, and is not presented as success.
* **The released artifacts:** what a user downloads is what the source produces.

## Who the attacker is

The author of the sample. This attacker controls every byte of the input file and everything the sample does while it is emulated: its instructions, its system calls and their arguments, its memory and its output. The attacker knows the source code of tailjump and can prepare a sample for it.

A second attacker, considered only in the last row of the table, controls a dependency of the project.

The analyst is trusted, and so are the command line arguments, the host kernel and the hardware.

## Trust boundaries

| Boundary | What crosses it | Rule |
| --- | --- | --- |
| Input file to parser | Bytes of the sample | Every value is hostile until it is checked. A malformed file gives a typed error |
| Emulated program to simulated Linux | System calls and their arguments | Answered from virtual state. No argument reaches the host kernel |
| Analyst's files to virtual file system | Files the analyst names | Only the facade adds files, and only those that were named with `--file`. They are read once, before the sample starts, and their size has a limit |
| Tool to terminal, report and trace | Strings and data from the sample | Escaped for the terminal, serialized for files |
| Tool to output file | The rebuilt program, which is live malware | The path comes from the analyst. The file is new, private and not executable |
| Process to host kernel | The system calls of the tool itself | Reduced by self-confinement before the sample is analyzed. Without it there is no analysis, unless the analyst says `--no-sandbox` |

The first two boundaries are held by crates built without the standard library and without `unsafe` code. See [ADR 0004](adr/0004-no-std-and-no-unsafe-for-what-touches-the-sample.md).

## Threats and controls

A control that is not in place has the version in which it is planned in the Status column, and until then the threat has no such control. When a row says both, the control arrived in part.

| Threat | Control | How it is tested | Status |
| --- | --- | --- | --- |
| A malformed ELF file crashes or hangs the parser | Strict parser with checked arithmetic and bounds; lints that deny code paths that can panic | Continuous fuzzing, mutated files, and bounded proofs of the address arithmetic | in place: the parser, the lints, mutated files (`crates/tailjump-elf/tests/suite/mutation.rs`), fuzzing in CI (`fuzz/`) and a comparison with the running kernel (`cargo xtask kernel-diff`, `cargo xtask load-diff`), mutation testing (`cargo xtask mutants`) and proofs with Kani (`crates/tailjump-elf/src/bytes/proofs.rs`, `crates/tailjump-core/src/mem/range/proofs.rs`) |
| The sample reads or writes host files, or opens connections | The crates that serve it are `no_std`; the file system is virtual and holds only files the analyst names; network calls are refused and recorded | Build for a target without an operating system; a sample that opens `/etc/passwd` and a socket, with a canary file that must stay intact; a check that the facade opens nothing outside the arguments | in place: the `no_std` build (`no-std` job of `.github/workflows/ci.yml`), and system calls that only change the state of the emulator, with any argument (`crates/tailjump-linux/tests/suite/syscalls.rs`, `fuzz/fuzz_targets/syscall.rs`). A program opens only itself and the files that the analyst gave as bytes; any other path returns `ENOENT` and is recorded, also with `../`, and a file of the machine that a sample tries to read and to truncate stays intact (`crates/tailjump-linux/tests/suite/file_calls.rs`, `crates/tailjump-cli/tests/suite/run.rs`). A file given with `--file` exists only with the name that it was given, and the stand-in that `unpack` serves for a dynamic linker is made in memory ([ADR 0031](adr/0031-hand-off-to-a-dynamic-linker-is-an-end.md)). A program can make a socket, which is only a number: `connect` and `sendto` fail as in a machine without a network, and the report has the address and the port (`crates/tailjump-linux/tests/suite/process_calls.rs`, `samples/raw.sh`). Any other call about the network returns `ENOSYS`, and is in the report too. `execve` ends the run and starts nothing. That the tool opens nothing for the sample is also held by the kernel: opening a file after the confinement ends the process, and every sample is analyzed in that way (`samples/run.sh`, `cargo xtask matrix`, `testing/confined/tests/kernel.rs`) |
| Memory exhaustion: a huge `mmap`, a `.bss` of terabytes, endless decompression, many snapshots of many modified pages | One host memory budget for pages, tracking data, snapshots, virtual files and traces; a shared zero page; a limit per mapping | A sample that asks for a terabyte, and one that rewrites its pages between transitions: typed result, and process memory below the limit | in place for the listing of `tailjump disasm`, which is never stored and has a limit of instructions (`crates/tailjump/tests/suite/disassembly.rs`, `fuzz/fuzz_targets/disassemble.rs`); in place for a program that runs: its memory, with a terabyte in one `mmap` and mappings without end (`crates/tailjump/tests/suite/execution.rs`, `crates/tailjump-linux/tests/suite/memory_calls.rs`), its virtual files (`crates/tailjump-linux/tests/suite/file_calls.rs`), its output (`crates/tailjump-cli/tests/suite/run.rs`) and the lists of its unknown system calls and missing files (`crates/tailjump-linux/tests/suite/syscalls.rs`, `file_calls.rs`); in place for the unpacker: tracking data, layers, candidates, snapshots and the dump, in the engine (`crates/tailjump-unpack/tests/suite/limits.rs`, `fuzz/fuzz_targets/unpack.rs`) and in `tailjump unpack`, with code that rewrites its pages without end, thousands of candidates, snapshots of many modified pages and a program that is too large for a file (`crates/tailjump/tests/suite/unpacking.rs`). The tracking data has a budget of its own, 256 MiB, and each of the four snapshots can keep another copy of what changed. A trace goes to its file as it is made, and the blocks, the modules and the described system calls have limits (`crates/tailjump-trace/tests/suite/limits.rs`, `crates/tailjump/tests/suite/observing.rs`) |
| An infinite loop or an endless computation | Instruction limit that counts each iteration of a `rep`, and a wall-clock limit | `jmp $` and a `rep movsb` with a huge RCX end with the limit result | in place: the engine (`crates/tailjump-decode-iced/tests/suite/machine.rs`, `fuzz/fuzz_targets/run.rs`) and both limits in `tailjump run` (`crates/tailjump-cli/tests/suite/run.rs`) |
| The sample measures time to notice that it is analyzed, or sleeps to outlast it | A virtual clock that advances with the instructions, and with a sleep without waiting ([ADR 0022](adr/0022-determinism-and-the-virtual-clock.md)) | The difference between two `rdtsc`, a sleep of days, and two runs whose reports have to be the same | in place: `crates/tailjump/tests/suite/execution.rs`, `crates/tailjump-cli/tests/suite/run.rs`. It is not a disguise: a sample that measures what a cache or `cpuid` costs notices that they cost nothing |
| The sample lies about its entry point: a false ELF header or `AT_ENTRY` in memory, or a stack like that of the start, at a step of the packer | What was seen outweighs what the sample says: a step that comes before the program was written is ruled out, two places that look like a start give no confirmed answer ([ADR 0027](adr/0027-what-was-seen-outweighs-what-the-sample-says.md)), and neither does a step that leaves the stack as it found it ([ADR 0042](adr/0042-a-step-leaves-the-stack-as-it-found-it.md)) | A packer of this repository that tells each lie, alone and with the others, in 800 files | in place, and not complete: `cargo xtask matrix` and `crates/tailjump-unpack/tests/suite/scenarios.rs`. 60 of the 800 are still wrong and confirmed, all of them with the stack of the program moved. [`unpacking.md`](unpacking.md#who-can-forge-each-signal) says who can forge each signal |
| The sample finds out that it is emulated and does something else | None in general. Each technique is measured and published, and those that are cheap to answer are answered | A program of this repository for each technique, on a real processor and in the emulator | in place as a measurement: `cargo xtask redpills` and [`anti-emulation.md`](anti-emulation.md). Many techniques find it |
| Escape sequences in the output of the sample, or in strings it controls | Everything that goes to a terminal is escaped | A file whose strings carry ANSI sequences, and a sample that prints them: they appear escaped | in place for strings read from the file (`crates/tailjump-cli/tests/suite/hostile.rs`, `crates/tailjump-cli/tests/suite/disasm.rs`) and for what the emulated program writes (`crates/tailjump-cli/tests/suite/run.rs`) |
| File names or paths controlled by the sample | Output paths come only from the analyst's arguments | A sample whose `argv[0]` and virtual files contain `../` | in place for the name and the arguments of the program, which are only bytes in its memory and escaped text in the report (`crates/tailjump-cli/tests/suite/run.rs`), for the paths of its virtual files, which are only compared with those that exist for it (`crates/tailjump-linux/tests/suite/file_calls.rs`), and for the files that `tailjump unpack` writes, whose paths are only those of `--output`, `--report`, `--trace` and `--cov` (`crates/tailjump-cli/tests/suite/unpack.rs`, `crates/tailjump-cli/tests/suite/observing.rs`) |
| The unpacked file is live malware, or the output path already exists or is a link | A file without a name that gets it at the end with `linkat`, which fails on anything that exists and on any symbolic link, as `O_EXCL` does with `--no-sandbox`; mode 0600, no execute permission, and a warning in the report | Checks of the mode, of an existing destination and of a symbolic link | in place: `crates/tailjump-cli/tests/suite/unpack.rs`, and `observing.rs` next to it for the trace and the coverage, which are created in the same way ([ADR 0020](adr/0020-only-an-accepted-entry-point-gives-a-file.md)). A name that somebody takes during the analysis is not replaced either (`crates/tailjump-cli/tests/suite/sandbox.rs`) |
| Injected content in the report or the trace | Structured serialization; no output is built by joining strings | A sample with quotes and line breaks in its strings: the JSON validates against its schema | in place for the inspection report (`crates/tailjump-cli/tests/suite/mutation.rs`), the listing (`crates/tailjump-cli/tests/suite/disasm.rs`) the report of a run (`crates/tailjump-cli/tests/suite/run.rs`) that of the unpacker (`crates/tailjump-cli/tests/suite/unpack.rs`), and the trace: every record and every report is checked against its schema (`crates/tailjump-cli/tests/suite/schema.rs`), a trace only has printable ASCII whatever the sample writes (`crates/tailjump/tests/suite/observing.rs`, `fuzz/fuzz_targets/trace.rs`), and the names in the coverage have no separators (`crates/tailjump-trace/tests/suite/drcov.rs`) |
| A trace that fills the disk, or one that was cut and looks whole | A limit of bytes with room for the last record, which says how the trace ended; by default each block of code is only once; the blocks and the modules of the coverage have a limit too | An endless loop with every level, and a trace that reaches its limit | in place: `crates/tailjump-cli/tests/suite/observing.rs`, `crates/tailjump-trace/tests/suite/limits.rs`, `fuzz/fuzz_targets/trace.rs` ([ADR 0023](adr/0023-bounded-traces-by-level-and-coverage-as-drcov-2.md)) |
| A sample hides what it asks for behind many system calls, or fills the report with them | The report keeps the first calls with each number, and how many there were; each text in it has a limit | A sample with thousands of calls before the last one, and calls with any argument | in place: `crates/tailjump/tests/suite/observing.rs`, `crates/tailjump-linux/tests/suite/description.rs`. A sample can still use up the 64 calls that are kept with one number before the one that matters; the trace has all of them |
| The sample exploits an error in the emulator itself | No `unsafe` code in the published crates; the process confines itself with Landlock and seccomp after it reads the input, and refuses to analyze when it cannot, unless `--no-sandbox` is given | With the process confined, a test makes real attempts to open a file and a socket, and the kernel must deny them; a check of the refusal | in place: `unsafe` is forbidden (`unsafe_code` in `Cargo.toml`). A confined process tries to read, change, create, rename and remove files, to use TCP and UDP, to start a program and a thread and to end another process, with each of the two layers alone and with both, and the kernel refuses all of it (`testing/confined/tests/kernel.rs`). Every system call and the arguments that matter are checked against the filter (`crates/tailjump-sandbox/src/calls.rs`). The command does not look at a file if Landlock or seccomp is missing, and its process is confined while a sample runs (`crates/tailjump-cli/tests/suite/sandbox.rs`). What is left is [below](#what-is-left-to-a-sample-that-takes-control) |
| A compromised dependency | Admission rules for dependencies, no C code among the dependencies of the published crates, releases with signed provenance | Checks of advisories, licenses, sources and audits in CI; verification of each release after it is published | in place for the admission rules (`Dependencies` job of `.github/workflows/ci.yml`) and for the release pipeline (`.github/workflows/release.yml`), which every release goes through, starting with v0.1. What it does not cover is in [the supply chain document](supply-chain.md) |

Self-confinement arrived late in this list. In the versions from 0.3 to 0.6, samples are emulated with the guarantees of the language as the main defense, and there is no option to ask for more.

## What is left to a sample that takes control

A sample that finds an error in the emulator and executes its own code in the process, after it was confined, can still:

* **write to what is open:** the standard output and the standard error, and the new files. So it can put control sequences in the terminal and lie in the report. If the output matters, send it to a file and look at it as hostile.
* **add new files,** with a name that it chooses, to the directories of `-o`, `--report`, `--trace` and `--cov` and those beneath them. It can also give a second name to a file that is in one of them. It cannot read, change, replace or remove one that is there, and it cannot make a new one executable. Without those options, it cannot add any.
* **use the processor and the memory** without the limits of the emulator, until somebody ends it.
* **attack the kernel** through the system calls of the list.

It also knows what was in the memory of the process: the sample, the files of `--file`, the arguments and the environment. It has no way to send them, except in that output.

The parser of the command line and the reading of the files are before the confinement. They do not look at what the files say. For real malware, use a virtual machine without network access anyway.

## What is not promised

tailjump is an emulator with declared limits and not a malware sandbox. Unpacking a sample says nothing about whether it is benign. In addition, a sample can:

* **detect the emulator.** Timing, the announced CPU features and unimplemented behavior are all visible to it. [`anti-emulation.md`](anti-emulation.md) has the list.
* **make the entry point come out wrong.** The entry point is a verdict based on evidence, and evidence can be forged.
* **use an instruction or a system call that is not supported.** The analysis stops there and says so.

These are limitations or bugs. They are not vulnerabilities, and they can be reported in public.

## What counts as a vulnerability

A sample, or any other hostile input, that achieves one of these:

* touching the host: a file, a connection, a process or memory outside the emulated machine;
* escaping the self-confinement, which is to do more than [what is left](#what-is-left-to-a-sample-that-takes-control);
* exceeding a limit, in instructions, memory, time or output size;
* causing a panic or a hang;
* injecting control sequences into the terminal, or structure into a report or a trace.

The scope of 1.0 and the reasons for its limits are in [ADR 0001](adr/0001-scope-of-1-0.md).
