# tailjump

**English** | [Español](README.es.md)

[![OpenSSF Best Practices](https://www.bestpractices.dev/projects/18891/badge)](https://www.bestpractices.dev/projects/18891) [![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/santyxswc/tailjump/badge)](https://scorecard.dev/viewer/?uri=github.com/santyxswc/tailjump)

An x86-64 user-mode emulator and a generic ELF unpacker, written in Rust. A packed Linux binary unpacks itself inside the emulator; tailjump finds the original entry point and rebuilds the executable. The sample never runs on the host.

The name is the reverse-engineering term for the last jump of a packer's stub: the one that hands control to the program it was hiding.

> **Status: it works, within a narrow scope.** It unpacks 64-bit Linux programs, static and dynamic, and runs static ones and shellcode in the emulator. [What is in scope and what is not](docs/adr/0001-scope-of-1-0.md) was written down before the first version, and [what does not work](#limitations-today) is below. It was measured on UPX, also with changed headers and changed stubs, and on one packer written to deceive it. It was not measured on real malware or on other packers. The command line, its exit codes and its JSON reports follow [Semantic Versioning](https://semver.org).

This file was packed with UPX and then edited, so `upx -d` refuses it:

```text
$ upx -d -o by-upx packed
upx: packed: NotPackedException: not packed by UPX

$ tailjump unpack packed -o unpacked
verdict      confirmed, the program starts at 0x4010e8
instructions 4917279
rebuilt      unpacked

$ segments unpacked
0x0000000000401000  16844 bytes  f35a0abedc885386232dcff0c07580fa

$ segments before
0x0000000000401000  16844 bytes  f35a0abedc885386232dcff0c07580fa
```

*Some lines of [the whole session](demo/unpack.txt), with the hash of one of the four segments. `segments` is a function of [the script](demo/README.md) that makes it, and the CI repeats it on every change.*

## Try it

Only Docker is needed. This builds the command and the sample programs, and unpacks one:

```sh
./dev.sh images && ./dev.sh fetch
./dev.sh cargo build --release --locked -p tailjump-cli
./dev.sh samples sh samples/build.sh
./dev.sh target/release/tailjump unpack samples/out/hello-asm.upx-5.3.1.all-edits -o hello
```

```text
verdict      confirmed, the program starts at 0x401000
packer type  III
outcome      exited with code 0
instructions 59218

rebuilt      hello
size         8212
entry        0x401000
header       the original one
warning      this is the program that was hidden, and it does what its author wanted

candidates
  3  0x401000, layer 2 from 2, after 59210 instructions, score 11
       +2  start_stack: the stack has the arguments, the environment and the auxiliary vector of a program that starts
       +3  auxiliary_entry: the auxiliary vector says that the program starts here, and the file started somewhere else
       +3  header_entry: there is an ELF header in memory whose entry point is here
       +2  last_transition: it is the last time that execution enters a layer, and it never goes back to older code
```

That is part of the output. The report has the evidence for and against every address that was considered. If the evidence is not enough, the answer is "inconclusive" and there is no file. The new file is private, and cannot be executed until you say so.

The other commands:

| Command | What it does |
| --- | --- |
| `tailjump info FILE` | Shows the headers, what the Linux kernel would do with the file, and [whether it looks packed](docs/triage.md). It executes nothing |
| `tailjump disasm FILE` | Lists the instructions as they would be in memory, without a section table. [Compared with `objdump`](docs/disassembly.md) |
| `tailjump run FILE` | [Runs a static program](docs/running.md) in the emulator, and says what it wrote and what it asked the system for |
| `tailjump run --raw FILE` | The same with shellcode: where it wanted to connect, and what it wanted to start |
| `tailjump support` | Lists [the instructions and the system calls](docs/support/x86-64-linux.md) that the emulator has |
| `tailjump doctor` | Says whether this machine can confine the process |

`run` and `unpack` can write [a trace and the coverage](docs/tracing.md), the second one in the format that Lighthouse and Cartographer read. All of them write JSON too, and escape everything that comes from the sample. The exit codes are in the [README of the command](crates/tailjump-cli/README.md).

### Install and verify

Each [release](https://github.com/santyxswc/tailjump/releases) has a static binary for Linux on x86-64 and on arm64. It needs no installation and no libraries. With the [GitHub CLI](https://cli.github.com), logged in:

```sh
archive=tailjump-1.0.0-x86_64-unknown-linux-musl.tar.gz   # or aarch64
gh release download v1.0.0 --repo santyxswc/tailjump --pattern "$archive" --pattern SHA256SUMS
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify "$archive" --repo santyxswc/tailjump \
  --signer-workflow santyxswc/tailjump/.github/workflows/build-release.yml
tar -xzf "$archive"
```

`gh attestation verify` fails unless the archive was built by the release workflow of this repository.

The crates are on [crates.io](https://crates.io/crates/tailjump-cli) too. With a Rust toolchain, `cargo install tailjump-cli --locked` builds the same program from source, and `tailjump` is the library.

There is also a container image for both, with the same programs, their licenses and nothing else: no shell, no libraries, and a user that is not root. This verifies it, and unpacks a file. `mkdir results` first:

```sh
image=ghcr.io/santyxswc/tailjump:1.0.0
gh attestation verify "oci://$image" --repo santyxswc/tailjump \
  --signer-workflow santyxswc/tailjump/.github/workflows/build-release.yml
docker run --rm --network none --read-only --cap-drop ALL \
  --security-opt no-new-privileges --user "$(id -u):$(id -g)" \
  --volume "$PWD/packed-program:/sample:ro" --volume "$PWD/results:/out" \
  "$image" unpack /sample -o /out/original --report /out/report.json
```

[`docs/supply-chain.md`](docs/supply-chain.md) explains how to verify without a connection, how to pin the image by its digest, how to check the bill of materials, how to build the same archive yourself, and what these checks do not cover.

## How it is built

- **What was seen outweighs what the sample says.** The unpacker follows every byte that the sample writes and later executes, and does not rely on the metadata of the packer. Each arrival at new code is a candidate, and the verdict comes when the run is over, with evidence that has to be about how a program starts. [How it is unpacked](docs/unpacking.md), [ADR 0019](docs/adr/0019-candidates-and-a-verdict-by-evidence.md), [ADR 0027](docs/adr/0027-what-was-seen-outweighs-what-the-sample-says.md)
- **The analyzer is treated as software that processes hostile input.** What touches the sample has no standard library and no `unsafe`, so it has no way to open a file or a socket. Every resource has a limit. [ADR 0004](docs/adr/0004-no-std-and-no-unsafe-for-what-touches-the-sample.md)
- **The process confines itself** with Landlock and seccomp before it looks at the file, and does not look if it cannot. [ADR 0033](docs/adr/0033-confine-the-process-before-the-analysis.md)
- **Layers with one direction.** The processor knows nothing of ELF or Linux, the simulated kernel knows nothing of unpacking, and the command line decides nothing. A check on the dependency graph enforces it. [Architecture](docs/architecture.md)
- **The processor returns instead of calling back.** It runs until something needs attention and says why. [ADR 0003](docs/adr/0003-exits-instead-of-callbacks.md)
- **The ELF parser accepts what the Linux kernel loads**, and nothing it would refuse. It never needs the section table, which packed files do not have. [ADR 0006](docs/adr/0006-own-elf-parser-that-accepts-what-the-kernel-loads.md)
- **Two runs give the same report.** Time is counted in instructions, and random bytes come from a seed. [ADR 0022](docs/adr/0022-determinism-and-the-virtual-clock.md)

The [threat model](docs/threat-model.md) has each threat with its control and the test that shows it, and what is not promised. All the decisions are in [`docs/adr`](docs/adr/README.md). [Why "write, then execute" does not find the entry point of UPX](docs/writeup/finding-the-oep-of-upx.en.md) tells how the unpacker came to be this way, with its mistakes.

## What it was tried against

**Unpacking.** 576 packed programs in C, Rust and Go, from four releases of UPX and from five versions of it whose stub was changed. "Right" means the entry point, every byte of the segments, and that the new file runs. [All the tables](docs/unpacking.md#the-results-on-upx)

| Packed programs | Samples | Right | `upx -d` |
| --- | ---: | ---: | ---: |
| Static, as UPX made them | 174 | 174 | 174 |
| Static, edited afterwards | 196 | 196 | 41 |
| Static, other compilers | 48 | 48 | 48 |
| Packed with another stub | 70 | 70 | 21 |
| Dynamic, as UPX made them | 46 | 46 | 46 |
| Dynamic, edited afterwards | 42 | 42 | 9 |
| **All** | **576** | **576** | **339** |
| Libraries | 13 | **0** | 13 |

When the headers are intact `upx -d` is the better tool: it gives back the whole file, with the sections and the symbols that are never in memory.

**A packer that lies.** [`toypack`](docs/toypack.md) belongs to this repository and has nothing in common with UPX. Without lies, its 132 combinations are right. When a step of it says that it is the program, of 640 files 484 are right, 156 are inconclusive, and none gets a wrong answer that is confirmed. With one more trick, made against the rule that did that, **60 of another 160 do**. [Who can forge each signal](docs/unpacking.md#who-can-forge-each-signal)

**Samples that look for the emulator.** 35 techniques, each one a program that runs on a real processor and in the emulator. [The whole table](docs/anti-emulation.md)

| Result | Techniques |
| --- | ---: |
| Do not find it | 16 |
| **Find it** | 13 |
| **End the run** before the program can say anything | 6 |

**Fidelity.** Each instruction is compared with a real processor and with Unicorn, on random states: 6,932,480 cases of one instruction, at least 10,000 for each of 626 encodings, and 750,467 steps in sequences, without a difference that is not explained. The known differences are published. [Fidelity](docs/fidelity.md)

**Speed.** Millions of instructions per second, on one processor of a desktop. It is an interpreter. QEMU, which compiles, takes up to twenty-one times less, and blink without its compiler, the other interpreter that was measured, is a little faster too. [The method, and the comparison with Unicorn, QEMU and blink](docs/performance.md)

| Program | `run` | `unpack` |
| --- | ---: | ---: |
| A loop of three instructions | 48.9 | 42.6 |
| A C program packed by UPX with NRV2B | 49.3 | 34.2 |
| The same, with LZMA | 47.5 | 35.3 |
| A static C program | 46.6 | 34.7 |

**Other tools.** The same 721 files, with one judge for every tool: the 589 of the first table and the 132 of `toypack` without lies. [The method, the versions and why each one fails](docs/evaluation.md)

| Packed programs | Samples | tailjump | [upx-unpacker](https://github.com/y637F9QQ2x/upx-unpacker) | `upx -d` | [upx-recovery-tool](https://github.com/NozomiNetworks/upx-recovery-tool) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Programs packed by UPX | 576 | 576 | 529 | 339 | 314 |
| Libraries packed by UPX | 13 | **0** | 13 | 13 | 0 |
| Programs packed by `toypack` | 132 | 132 | 0 | 0 | 0 |
| **All** | **721** | **708** | **542** | **352** | **314** |

The samples are of this repository. tailjump was corrected with them and the others never saw them, so its column says more about the samples than about the world. upx-unpacker and `upx -d` give back the original file byte by byte, and all the libraries. tailjump never gives an identical file, and unpacks no library. So **use `upx -d` first, and upx-unpacker if it refuses a file of UPX**. tailjump is for another packer, or for a change in UPX that nobody foresaw. Qiling is in the document and not here: it is a framework and not an unpacker, and its script is told where the program starts.

**Before and after, for a scanner.** Four YARA rules about the original programs match 29 times in 17 samples. They match 29 times in the unpacked files, and 5 in the packed ones. [The rules and the table](docs/evaluation.md#unpack-then-scan)

The [lab book](docs/labbook.md) has every group of these results as solved, not solved with its cause, or out of scope.

## Where it is going

Nothing here has a date. These are the gaps that are known, and what each one would take:

| Gap | What it takes |
| --- | --- |
| Libraries are not unpacked | To do what the dynamic linker does before it calls the stub. [Why](docs/unpacking.md#why-libraries-are-not-unpacked) |
| The 60 forged cases that are left | A difference between a step that moves the stack of the program and what programs do every day. None is known |
| Techniques that find the emulator and are cheap to answer, such as the vDSO, `/proc/self/maps` or `sched_getaffinity` | One answer at a time. [What each one costs](docs/anti-emulation.md#what-closing-each-gap-would-cost) |
| Speed | To follow blocks and not instructions. [ADR 0036](docs/adr/0036-recent-pages-and-a-speed-guard-of-counts.md) |
| Windows and macOS | A large project, and only some of the doors are open. [Where another system would fit](docs/architecture.md#where-another-system-would-fit) |

What each version added is in the [changelog](CHANGELOG.md).

## Limitations today

- **Two packers.** `unpack` was measured on UPX and on a packer of this repository. It says nothing about others. Programs that are unpacked in pieces while they run, and protectors that use a virtual machine, are out of scope.
- **Libraries are not unpacked.** None gets a wrong answer that is confirmed.
- **The entry point is a verdict, and evidence can be forged.** A packer that leaves the program complete, takes every sign of a start away from it, moves its stack and then lies is believed. Those are the 60. So is a step placed right next to the start of the program.
- **Many things find the emulator.** It announces an old processor, a system call costs nothing, and addresses are not random. A quiet sample is not an innocent one.
- **No x87, no AVX, and few operations with floating-point numbers.** The emulator has [97 kinds of instructions and 52 system calls](docs/support/x86-64-linux.md). A program that uses x87, or another instruction that is missing, stops there, and the report says at which one. One that uses AVX gets `SIGILL`, as on the old processor that is announced. One that needs another system call gets `ENOSYS`.
- **Signals are stored and not delivered.** A program that handles its own `SIGSEGV` or `SIGTRAP` is reported as killed.
- **No threads, no other processes and no network.** What a program wanted from them is in the report.
- **Dynamic programs are unpacked and never started.** The run ends when their dynamic linker is about to start.
- **Programs of Go and Rust are unpacked and do not run to their end.** [What stops each kind](docs/running.md#what-runs-today)
- **A large program packed with LZMA can need more patience.** From about 2 MB on, `--lookahead` and `--max-instructions` are the way out. [How it fails](docs/unpacking.md#how-it-fails)
- **`disasm` is a linear sweep**, so data inside code is shown as instructions.
- **Linux only, from 5.13 on.** Without Landlock and seccomp it does not look at a file, unless it gets `--no-sandbox`.

tailjump is an emulator with declared limits, not a malware sandbox. That a sample unpacks says nothing about whether it is benign.

## Development

Everything runs in containers, without network, and nothing is installed on your machine:

```sh
./dev.sh cargo test --workspace --locked      # the tests
./dev.sh cargo clippy --workspace --all-targets --locked -- -D warnings
./dev.sh cargo xtask layers                   # which crate can know which
./dev.sh cargo xtask difftest                 # the emulator against this processor and Unicorn
./dev.sh sh -c 'TAILJUMP_KERNEL_DIFF=1 cargo run --release --locked -p xtask -- matrix'
```

[`CONTRIBUTING.md`](CONTRIBUTING.md) has the rest: the samples, the fuzzing, how to add an instruction, and what a change needs.

### Feedback and contributing

Questions, bug reports and feature requests go to the [issue tracker](https://github.com/santyxswc/tailjump/issues). [`CONTRIBUTING.md`](CONTRIBUTING.md) explains [what a bug report needs](CONTRIBUTING.md#reporting-bugs) and how to send a change. Never report a security problem in a public issue: use the private form described in [`SECURITY.md`](SECURITY.md).

## Responsible use

Analyze only binaries you are authorised to analyze, and handle real malware only in an isolated virtual machine without network access. The output of unpacking malware is malware. Reverse engineering software can breach its licence, and accessing systems without permission is a crime in most places; in Colombia, Ley 1273 de 2009.

## License

[Apache-2.0](LICENSE).
