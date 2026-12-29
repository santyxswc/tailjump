# Changelog

All notable changes to tailjump are recorded in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `./dev.sh fetch --suggest` prints which crates are left to audit, the closest version that an imported audit covers, and the size of the difference.

### Changed

- Six of the 21 third-party crates in the program are fully audited by the organizations whose audits are imported, and none was in 1.0.0. `bitflags`, `itoa`, `lazy_static`, `serde`, `serde_core` and `zmij`, and `serde_derive` and `unicode-ident`, which only run during the build, went back to the closest version that has an audit. There are 40 exemptions, and there were 48. `docs/supply-chain.md` has the numbers.
- The documents say that `unpack` ends with 5 also when the start of a library is accepted and its original headers were not found or contradict each other, so no file can be made. It did so in 1.1.0, and they only named the program that does not fit in a file.
- The CI fails when line coverage of the shipped crates is below 97%, and it was 95%. It is 98.2% now, and was 97.5%. The new tests are about refusals and limits: a library with headers that contradict each other, a trace that is cut or has a member of the wrong type, a disk that is full, and each limit of memory by its name.
- The packages in the images that build the samples, the tools and the comparison do not change by themselves any more: those of Debian come from the snapshot of the base image, and the compiler of the samples from an image with a digest. The samples are the same, byte by byte. `docs/adr/0044-packages-of-the-images-by-digest-and-by-snapshot.md` has the reasons.

## [1.1.0] - 2026-12-29

### Added

- `tailjump unpack` unpacks shared libraries packed by UPX. It calls their `DT_INIT` as a dynamic linker does, and judges them with rules of their own. The 13 of the samples are right, where none was ([ADR 0043](docs/adr/0043-call-the-initialization-of-a-library-as-its-linker-does.md)).
- `tailjump unpack --as library` and `--as program` say how to start a file. Without it the file says so. In the crate `tailjump` it is the function `unpack_as`.
- `library` and `file.init` in the report `tailjump.unpack/1`: who decided that the file is a library, where it was loaded, where its initialization was called, and that of the new file.
- `/proc/self/auxv` exists for the program that is analysed, with the auxiliary vector that it got.
- The signal `passed_on` in the reports of `unpack`. A candidate that went on to other new code without a call, with nothing of its own left in the stack, is not confirmed. `docs/adr/0042-a-step-leaves-the-stack-as-it-found-it.md` has the reasons and the measurements.
- `toypack --move-stack`, which starts the program with a copy of its stack somewhere else. It is the lie that still works against that signal, and the tables have 160 files with it.
- The CI compares the public items of the published crates with the last release, with `cargo semver-checks`, and fails if a change needs a new major version.

### Changed

- The matrix and the comparison judge libraries too: their `DT_INIT` and their segments have to be those of the original, and the linker of musl has to load them. Before, they were only counted.
- Of the 640 files packed with lies, none gets a wrong answer that is confirmed, and 60 did in 1.0.0. Those are inconclusive now, and the 484 that were right still are. Of the 160 new files, 60 are wrong and confirmed.

### Fixed

- A step of a packer in the layer of the program that ended in a conditional branch hid the program, which was not even in the list of candidates. A conditional branch of 4096 bytes or more leads to a candidate now, as a jump does.

## [1.0.0] - 2026-12-28

### Added

- `docs/evaluation.md`: tailjump next to `upx -d`, upx-recovery-tool, upx-unpacker and Qiling, on the same samples and with the same judge, with the reason of each kind of failure and what the others do better. `sh samples/compare/run.sh` repeats it, in an image apart that has the tools pinned, and a workflow does it once a week.
- Rules of YARA over the programs of the samples, `samples/compare/rules.yar`, and a table of what they find before and after unpacking.
- `cargo xtask bench --rivals`, which measures whole processes of tailjump, QEMU and blink. The table in `docs/performance.md` was made by hand before.
- `cargo xtask difftest --least N` fails if an encoding has fewer than N cases that both sides answered. The CI asks for 10,000. Before, it made 10,000 cases of each instruction, and those of its encodings were not counted.
- A ledger of the fuzzing: the processor time, the executions and the last failure of each target, added up over the campaigns. A campaign can be started by hand with a length, and has a job for each target with several processes.
- `docs/architecture.md`: the parts of tailjump, which one can know which, and where another system would fit.
- `docs/writeup`: why "write, then execute" does not find the entry point of UPX, and what does, in English and in Spanish.
- `docs/labbook.md`: every group of the results as solved, not solved with its cause, or out of scope. `cargo xtask labbook` makes it from the tables, and fails if a gap has no cause.
- `demo/demo.sh`, two demonstrations that print their commands: a file that `upx -d` refuses, and a YARA rule before and after. The CI repeats them and compares what they print.
- `cargo xtask links` checks the links between the documents, without network.
- Each of the twelve fuzz targets had over 25 hours of processor time before this version, counted by the ledger, without a failure.
- The ten crates are on crates.io, from 0.7.0 on: `cargo install tailjump-cli --locked`. The registry accepts new versions only from the publishing workflow.

### Changed

- The README, in both languages, says what tailjump does, what it was tried against and what it does not do.

## [0.7.0] - 2026-12-28

tailjump now confines its own process with Landlock and seccomp before it looks at a file, and `tailjump doctor` says what a machine can do. It is two to three times as fast. There is a container image, the tests run on arm64, and the checks are deeper: mutation testing, bounded proofs and a weekly fuzzing campaign.

### Added

- The command confines its own process before it looks at a file, with Landlock and seccomp. From there it cannot open a file, use the network or start a program, and a system call that it does not need ends it. `info`, `disasm`, `run` and `unpack` do it, on x86-64 and arm64. `docs/adr/0033-confine-the-process-before-the-analysis.md` has the reasons and the measurements.
- `tailjump doctor` says whether this machine can confine the command, and what is missing. `--json` writes it with the schema `tailjump.doctor/1`, which is in `docs/schema/`.
- `--no-sandbox`, in the same four commands, looks at the file without any confinement.
- `confinement` in the reports of `run` and `unpack`, in JSON and in the text, says which one there was.
- `tailjump-sandbox`, a crate with the confinement and with files that have no name until they are complete.
- `testing/confined`, a program that confines itself and then tries what is forbidden. The tests see the kernel refuse it, with each of the two layers alone.
- A container image, `ghcr.io/santyxswc/tailjump`, for amd64 and arm64. It is made from the archives of the release and has the program, the licenses and nothing else. Its provenance and its bills of materials are signed. `docs/supply-chain.md` says how to run it and how to verify it.
- The CI runs all the tests on arm64 too, except for the comparison with the processor of the machine.
- `cargo xtask layers` fails if a crate that ships cannot be published, or if a tool can. `builder/publish.sh` takes the order of publication from the manifests.
- `cargo xtask bench` and `docs/performance.md`: how many instructions per second `run` and `unpack` execute, with four fixed programs, the method and the noise, and the same programs in Unicorn, QEMU and blink. The CI fails if a program costs more decoding or more searches for a page, and warns if it takes longer than before the change.
- `Machine::effort` in `tailjump-core`, which tells how many instructions were decoded and how many accesses searched for their page.
- Mutation testing of the instructions and of the parser once a week. A change that no test notices fails it, unless it is in `xtask/mutants/survivors.txt` with the reason.
- Bounded proofs with Kani of the arithmetic of ranges, pages and parts of a file, for every value of 64 bits.
- A long fuzzing campaign once a week, half an hour for each of the twelve targets, that starts from the corpus of the week before.

### Changed

- **Without Landlock or seccomp there is no analysis.** The exit code is 9, which is new. That includes every system that is not Linux, and Linux before 5.13. `--no-sandbox` is the way to go on.
- The files of `-o`, `--report`, `--trace` and `--cov` get their name when they are complete. A trace cannot be read while the program runs, and nothing is left if tailjump is killed. They need a file system with `O_TMPFILE`; NFS does not have it, and the command says so. With `--no-sandbox` they are created as before.
- `run` is between 1.7 and 2.5 times as fast, and `unpack` between 1.6 and 2 times: about 50 and 35 million instructions per second. Decoded instructions are not copied, and each address space remembers where its recent pages are. The results do not change. `docs/adr/0036-recent-pages-and-a-speed-guard-of-counts.md` has the profile and the reasons.

## [0.6.0] - 2026-12-28

tailjump now unpacks dynamically linked programs up to the hand-off to their dynamic linker, and static programs of Go, Rust and glibc. It is measured against a packer of its own that lies about the entry point, against UPX with a changed stub, and against 35 techniques that find an emulator.

### Added

- `toypack`, a packer of this repository to measure the unpacker with: one to three encrypted layers, a decoy, and a loader that can lie about where the program starts. It is a tool for the tests and is not published. `docs/toypack.md` has its format.
- `cargo xtask matrix` also unpacks what `toypack` packs. The 132 combinations without lies are right, and they were before the unpacker was changed. `docs/unpacking.md` has the results, and who can forge each piece of evidence.
- `cargo xtask redpills` and `docs/anti-emulation.md`: 35 techniques that a sample can use to find out that it is emulated, each one a program that runs on a real processor and in the emulator, with the result and what closing the gap would cost.
- `lfence`, `mfence`, `sfence`, `pslld` and `psrld`. The first ones are next to almost every `rdtsc`.
- `/proc/self/status`, which says that nobody traces the program, and `ptrace(PTRACE_TRACEME)`, which works once as in Linux.
- In `tailjump-unpack`, the signals `incomplete`, `overtaken` and `ambiguous`, the reason `Doubt::Contradicted`, `Candidate::written`, `Candidate::has` and `Group::is_about_starting`.
- `tailjump unpack` unpacks dynamically linked programs. The run ends when their dynamic linker is about to start, with the new verdict `hand_off`, and the file is made at that moment, with every byte of the original segments. The report has the entry point of the program and that of the linker apart. In the library they are `UnpackVerdict::HandOff`, `Unpacking::hand_off` and `Outcome::HandedOff`. `docs/adr/0031-hand-off-to-a-dynamic-linker-is-an-end.md` has the reasons.
- `--file GUEST=HOST` in `run` and `unpack` lets the program open a file of this machine with another name. If a packed program asks for a dynamic linker that nobody gave, `unpack` serves a stand-in that is made in memory and never runs.
- In `tailjump-unpack`, `System::is_hand_off`, `Ending::HandOff` and `Session::hand_off`. In `tailjump-unpack-elf`, `DynamicStart`. In `tailjump-linux`, `Files::with_stand_in` and `Files::is_stand_in`.
- Samples in Go, in Rust and in C with glibc, and samples packed by five versions of UPX 5.3.1 whose stub was changed and compiled again. `cargo xtask matrix` has them, and runs the dynamic programs too. All of its 576 programs are right, and `upx -d` unpacks 339.

### Changed

- A packer that lies about the entry point is believed less. What the unpacker saw outweighs what the sample says: a step that runs before the program is written is never the program, and two places that look like a start give an inconclusive verdict. Of 640 files packed with lies, 60 get a wrong answer that is confirmed, and 289 did before. The answers on the 370 static samples of UPX are the same.
- The order of execution and the state of the memory do not confirm an entry point alone any more. One piece of evidence has to be about how a program starts.
- A program that starts with a jump to the rest of it, as those of Go do, is told from a trampoline by its header, by `AT_ENTRY` and by its first instruction. If none of them says anything, the verdict is inconclusive.
- `connect` to the machine itself with TCP fails with `ECONNREFUSED`, and not with `ENETUNREACH`.
- `--lookahead` is 200 million instructions unless it is given, and not 50. LZMA needs more than 50 million for programs of 0.7 MB, and those packed with UPX 5 were left inconclusive.

## [0.5.0] - 2026-12-28

tailjump now runs static C programs to their end, with the output and the system calls of the kernel. It announces one processor, a first-generation AMD Athlon 64, and is held to it. It can write a trace and the coverage of what ran, its report says what each system call asks for, and it takes shellcode. It does not have x87, so a program that prints a floating-point number stops there. Signals are not delivered to a program, and dynamic programs do not start.

### Added

- Static programs in C run to their end under `tailjump run`, with the output and the exit code of a real machine: those of musl, plain and packed with the four versions of UPX, and those of glibc that were tried. Programs that use x87, such as those that print a floating-point number, stop at the first such instruction, with exit code 6. `docs/running.md` has the results.
- The emulator says which processor it is: `cpuid` answers as a first-generation AMD Athlon 64, with SSE2 and nothing later, and `AT_HWCAP` says the same. An instruction that this processor does not have, such as those of AVX, raises an invalid opcode, and `SIGILL`. One that it has and the emulator does not still ends the run with exit code 6. `tailjump support` explains the three kinds.
- The vector registers and the integer instructions of SSE2 that C programs were measured to use, and `bsr`, `btr`, `bts`, `cmpxchg`, `cpuid`, `cqo`, `idiv`, `rdtsc`, `rol`, `ror` and `xadd`. The differential tests compare the vector registers too.
- The floating-point instructions of SSE2 that the samples execute: `movss`, `divss`, `ucomiss` and `cvtsi2ss`, and the same with 64 bits. The programs of UPX 4.2.4, 5.0.0 and 5.3.1 run to their end with them, packed and unpacked. They are computed with integers, with the rounding, the exceptions and the NaNs of the processor, and the differential tests compare MXCSR too. An exception that MXCSR does not mask is `Exception::FloatingPoint`, which is `SIGFPE`, and `floating_point` in the report. `docs/adr/0026-floating-point-with-integers.md` has the reasons.
- Thirty-two system calls that a C library and small programs make, about the process, its clocks, its limits, signals, terminals and files. A signal handler is kept and never called. `connect` and `sendto` fail as in a machine without a network, and the library keeps the address that they were given.
- A virtual clock that advances with the instructions, and random bytes from a seed, which the new option `--seed` of `tailjump run` and `tailjump unpack` changes. Two runs with the same options give the same report.
- `cargo xtask syscall-diff` also compares every static sample, packed or not, up to its end.
- `tailjump run --raw` runs shellcode: a file that is code and nothing else, at `--base` and from `--entry`. `unpack --raw` finds what shellcode that decrypts itself hides, and `disasm --raw` lists it.
- The report of `tailjump run` has the system calls of the program with what their arguments mean: paths, names of flags, data, and the family, the address and the port of a socket. It has them also for the calls that the emulator does not have, so it says where a program wanted to connect. The new fields of `tailjump.run/1` are `format`, `os`, `arch`, `system_calls`, `trace` and `coverage`.
- `--trace` in `run` and `unpack` writes a trace in JSON Lines, `tailjump.trace/1`, with three levels: system calls, basic blocks the first time that they run, which is the default, and instructions. It has a limit of bytes, `--max-trace`, and its last record says if it was cut. The report has its hash, which is the same in two runs with the same options.
- `--cov` in `run` and `unpack` writes the code that was executed in the format of drcov, which Lighthouse and Cartographer read. Code that a packer generated is in modules of its own, and `unpack` adds one for the rebuilt program. `docs/tracing.md` has the formats.
- `docs/schema` has the JSON Schemas of the reports of `run` and `unpack` and of the trace. The tests check real output against them.
- `tailjump-trace`, a `no_std` crate with the records of a trace, its writer, its reader, its hash and the coverage.
- In the library, `run_with` and `unpack_with` take an `Observation`, and `Program::load_raw` maps bare code. In `tailjump-core`, `Both` joins two observers, and `Transfer` has the length of the branch. In `tailjump-linux`, `describe` says what a system call asks for, and `exec_raw` starts bare code. In `tailjump-unpack`, `Session::run_with` takes a `Watcher`.
- A fuzz target for the reader of traces, and four pieces of shellcode among the samples.

### Changed

- `tailjump unpack` sees the whole run of the original program, because it no longer fails for lack of a C library. The answers on the 370 static samples of UPX are the same. The evidence is not: `last_transition` is weaker than it looked, and `docs/unpacking.md` says when.
- `AT_RANDOM` has bytes that look random, and not a text. They are the same in each run, unless `--seed` changes them.
- `execve` and `execveat` end the run with the new outcome `executed`, which has the path and the arguments of the other program, and with exit code 0. They used to return `ENOSYS`.

## [0.4.0] - 2026-12-27

tailjump now unpacks. It runs a packed program in the emulator until the original one starts, and writes that one to a new file. On 370 static samples of UPX 3.96, 4.2.4, 5.0.0 and 5.3.1, the entry point and the segments are always those of the original, also in the 196 that were edited after packing, of which `upx -d` unpacks 41. It does not unpack dynamic programs or libraries, it has not been tried on other packers, and programs with a C library still do not run to their end.

### Added

- `tailjump unpack` runs a packed program inside the emulator, finds the original entry point and rebuilds the program as a new file, which is private and not executable. It decides with evidence, and says all of it, also about the candidates that it did not choose. If the entry point is not confirmed there is no file, and the exit code is 8. `--oep` takes an address of the analyst. The report is `tailjump.unpack/1`, and the library has the same as `unpack`.
- `cargo xtask matrix` unpacks every packed sample and compares the result with the original program: the entry point, each `PT_LOAD` segment, and what it does on a real processor. `docs/unpacking.md` has the results, next to those of `upx -d`. The 370 static samples of UPX 3.96, 4.2.4, 5.0.0 and 5.3.1 are right, 196 of them edited after packing. `upx -d` unpacks 41 of those 196. Dynamic programs and libraries are not unpacked yet.
- Programs packed with UPX 3.96, 4.2.4, 5.0.0 and 5.3.1 unpack themselves under `tailjump run` and get to the original program. Those without a C library run to their end. `cargo xtask syscall-diff` compares each static one with the kernel up to that point: the initial stack, every system call, and all the memory at the original entry point. `docs/running.md` has the results.
- Fourteen system calls: `read`, `pread64`, `open`, `openat`, `close`, `lseek`, `readlink`, `ftruncate`, `memfd_create`, `mmap`, `mprotect`, `munmap`, `msync` and `brk`, with the errors of Linux in its order. A program can open itself and what `RunOptions::files` has. No other file exists for it, and the report lists what it looked for in the new field `missing_files`.
- `tailjump run` has the options `--program-path`, `--argv0`, `--env` and `--clear-env`. The limit `mappings` is new in the report.
- Four instructions: `cmps`, `int3`, `loop` and `ud2`. A breakpoint is an exception of its own, and `SIGTRAP`.
- In `tailjump-linux`, `exec` starts a program in one call, and `dispatch_with` tells an observer every byte that a system call writes and every change that it makes to the mappings. In `tailjump-core`, `write_object_with` tells the pages of a write to an object.
- `tailjump-unpack`, a `no_std` crate that finds where a packed program really starts. It knows which code wrote each byte, keeps the state of the program at each candidate, goes on to see what happens next, and decides with the evidence for and against all of them. The answer can be that it is not sure, and says why. Everything that a sample can make grow has a limit. The caller can also say where the program starts. `docs/unpacking.md` has the method, the results and how it fails, and `docs/design.md` the reasons.
- `tailjump-unpack-elf`, a `no_std` crate with the evidence that a Linux program leaves when it starts, and two ways to make an ELF file from its memory: with the header that is there, or with a new one.
- In `tailjump-elf`, `write` makes a file from its headers and its contents. It refuses to write one that would be read in a different way.

### Changed

- A program sees `/home/user/program` as its path and its name, and not the path that was given to `tailjump`. It has a small environment, and the auxiliary vector and the layout of the stack are those of Linux.
- In the library, `RunOptions::arguments` no longer has the name of the program. It is `program_name`.
- `cargo xtask difftest` knows one more difference between processors: when `cmps` can read neither operand, some models of AMD report the one of RSI and not the one of RDI. AMD Zen 4 does it in `repe cmpsb`, and AMD Zen 5 in `cmpsb`. The emulator is as it was, and agrees with AMD Zen 3 and Intel Xeon 6.

## [0.3.0] - 2026-12-27

tailjump now executes. It has the integer instructions that the UPX stubs use, checked against a real processor and against Unicorn, and it runs static programs without a C library. It does not unpack anything yet.

### Added

- `tailjump run` executes a static program inside the emulator and reports how it ended, what it wrote and which system calls it lacked, as text or JSON (`tailjump.run/1`). It has limits of instructions, time, output and memory, and escapes everything the program writes. Programs without a C library run to their end; `docs/running.md` says what stops the others. The library has the same as `run`.
- `tailjump support` lists the instructions and the system calls that the emulator has. `docs/support` has the same list, and CI checks that it is up to date.
- Two exit codes: 6 when the emulator lacks something that the program needs, and 7 when Linux would have killed the program. 8 is reserved. The others keep their meaning, and 5 is also for a run that reached a limit.
- In `tailjump-linux`, the initial stack, and the system calls `write`, `exit` and `exit_group`. Any other returns `ENOSYS` and is recorded.
- In `tailjump-core`, the state of the processor (`cpu`) and the effect of every instruction of the list on it and on the memory (`exec`). A call executes one instruction, or one iteration of a repeated one, and an instruction that fails changes nothing. Exceptions of the processor, instructions that the emulator does not have and exhausted limits are different errors. A function says which results the architecture leaves undefined.
- In `tailjump-core`, the machine (`machine`): a processor and its memory, with a loop that runs until something needs attention and returns the reason. It has a budget in which every iteration of a `rep` counts, time slices, and hooks that observe instructions, writes and branches and can ask for a stop. Cloning it is a snapshot. It keeps decoded instructions, and code that changes itself is never executed from an old copy.
- Seven instructions more: `bsf`, `bt`, `div`, `hlt`, `mul`, `shld` and `shrd`. `tailjump disasm` no longer marks them, and it marks nothing in the code of the UPX stubs that direct branches reach.
- Differential tests of single instructions, `cargo xtask difftest`: the emulator, the processor of the machine and Unicorn execute the same generated states, one instruction at a time and in short sequences, and a difference without an explanation fails. `docs/fidelity.md` has the results, the method, what the architecture leaves undefined and every known difference. Unicorn is only compiled for these tests and is not in anything that is published.

## [0.2.0] - 2026-12-25

tailjump now loads an ELF file as the Linux kernel does, lists its instructions and says whether it looks packed. It still executes nothing.

### Added

- `tailjump info` says whether a file looks packed: `packed`, `inconclusive` or `not_packed`, with the signs it found and, apart from the answer, the packer whose marks the file carries. The answer does not depend on those marks, which anybody can erase. `docs/triage.md` has what was measured and how the answer fails. In the JSON report it is the new object `packing`.
- `tailjump disasm` lists the instructions of a file as the kernel would map it, without using the section table: from the start of each executable mapping, from the entry point or in a range. It marks what the emulator does not execute yet, writes text or JSON lines, and exits with 5 if it reached `--max-instructions`. CI compares it with `objdump` on every sample; `docs/disassembly.md` has the method and the differences. The library has the same as `Program`.
- `tailjump-core`, a `no_std` crate with the memory of the emulated program: mappings with permissions over shared objects, copy on write, snapshots that cost tables and not memory, and limits that a hostile program cannot exceed.
- In `tailjump-core`, the instructions the emulator will execute: the 42 mnemonics that the UPX stubs and the assembly samples were measured to use, with their operands, and the trait of a decoder.
- `tailjump-decode-iced`, a `no_std` crate that decodes with iced-x86 into those instructions. It gives the text of every instruction it can decode and says which ones the emulator does not support.
- `tailjump-linux`, a `no_std` crate that maps an ELF file into that memory as the Linux kernel does, without its interpreter and its stack. The memory is compared byte by byte with that of a real process.

### Changed

- The released program now has three more third-party crates compiled in: iced-x86, lazy_static and spin. Their license texts are in `licenses/`, next to the binary.
- `tailjump` has a new exit code, 5, for a listing that stopped at a limit. The codes of `info` are the same.

## [0.1.0] - 2026-12-25

The first release. tailjump inspects x86-64 ELF files for Linux. It does not emulate or unpack anything yet.

### Added

- `tailjump-elf`, a `no_std` ELF64 parser that accepts what the Linux kernel loads. It keeps apart the files that the kernel refuses, those it kills while loading them, and the malformed fields it ignores. It is compared with the kernel that runs the tests, and fuzzed.
- `tailjump info`, a command that describes an ELF file without executing it: its headers, what the kernel would do with it, the malformed fields and evidence of packing. It writes text or JSON (`--format json`), escapes every byte that comes from the file, limits the input size (`--max-size`, 256 MiB by default) and has documented exit codes.
- `tailjump`, the library behind the command.
- A static binary for Linux on x86-64 and on arm64. Each archive has a CycloneDX bill of materials and signed provenance, and the build is reproducible.

[Unreleased]: https://github.com/santyxswc/tailjump/compare/v1.1.0...HEAD
[1.1.0]: https://github.com/santyxswc/tailjump/compare/v1.0.0...v1.1.0
[1.0.0]: https://github.com/santyxswc/tailjump/compare/v0.7.0...v1.0.0
[0.7.0]: https://github.com/santyxswc/tailjump/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/santyxswc/tailjump/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/santyxswc/tailjump/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/santyxswc/tailjump/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/santyxswc/tailjump/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/santyxswc/tailjump/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/santyxswc/tailjump/releases/tag/v0.1.0
