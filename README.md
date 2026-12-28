# tailjump

**English** | [Español](README.es.md)

[![OpenSSF Best Practices](https://www.bestpractices.dev/projects/18891/badge)](https://www.bestpractices.dev/projects/18891) [![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/santyxswc/tailjump/badge)](https://scorecard.dev/viewer/?uri=github.com/santyxswc/tailjump)

An x86-64 user-mode emulator and a generic ELF unpacker, written in Rust. A packed Linux binary unpacks itself inside the emulator; tailjump finds the original entry point and rebuilds the executable. The sample never runs on the host.

The name is the reverse-engineering term for the last jump of a packer's stub: the one that hands control to the program it was hiding.

> **Status: early.** Version 0.6 inspects ELF files, says whether they look packed, disassembles them, runs static C programs and shellcode in the emulator, and unpacks static and dynamic programs packed with UPX. What exists is [`tailjump-elf`](crates/tailjump-elf), a parser that accepts what the Linux kernel loads ([how it follows the loader](docs/elf-loading.md)), and the [`tailjump`](crates/tailjump-cli) command: `info` describes an ELF file and `disasm` lists its instructions, without executing it, `run` executes it inside the emulator and says what it asked the system for, and `unpack` rebuilds the program that it hides. Both can write a trace and the coverage. The decisions the project starts from are recorded in [`docs/adr`](docs/adr/README.md) and the threats it has to withstand in [`docs/threat-model.md`](docs/threat-model.md).

## Try it

Only Docker is needed. This builds the command and the sample programs, and describes one packed with UPX:

```sh
./dev.sh images && ./dev.sh fetch
./dev.sh cargo build --release --locked -p tailjump-cli
./dev.sh samples sh samples/build.sh
./dev.sh target/release/tailjump info samples/out/hello-static.upx-5.3.1
```

```text
format       elf64 linux x86-64
type         ET_EXEC
entry        0x407660
headers      5 program, 0 section
verdict      runs: the kernel would load the file and start it; whether the program works is not known
packing      packed: there is compressed data next to code, and a place in memory to unpack it
packer       UPX 5.31, by marks that anybody can forge or erase

signs of packing (what the answer is based on)
  compressed_code  2816 of the 9008 bytes in executable segments look compressed or encrypted, in one run that starts at offset 0x1800
  reserved_memory  segment 0 has 0x47f0 bytes of memory without contents, and no bytes of the file that are only its own, as the place where a program is unpacked
```

That is part of the output. `info` shows the headers, what the Linux kernel would do with the file, the malformed fields the kernel ignores, and whether the file looks packed. That last answer is a heuristic, and [its limits are written down](docs/triage.md). It does not execute the file, and it escapes every byte of the file before printing it. `--format json` writes the same report for programs. The exit codes are in the [README of the command](crates/tailjump-cli/README.md).

`disasm` shows the instructions as they would be in memory after the kernel loaded the file, which works without a section table. This is the start of the stub of the same file:

```sh
./dev.sh target/release/tailjump disasm --entry samples/out/hello-static.upx-5.3.1
```

A `!` marks what the emulator does not execute yet. The listing is compared with that of `objdump` on every sample, and [the differences are published](docs/disassembly.md).

`run` executes a program inside the emulator, never on your machine:

```sh
./dev.sh target/release/tailjump run samples/out/hello-asm
```

```text
file         samples/out/hello-asm
confinement  Landlock and seccomp
outcome      exited with code 0
instructions 8

output
  stdout  hello from tailjump

system calls: 2
  0x401016  write(fd=1, buf="hello from tailjump\x0a", count=20) = 20
  0x40101f  exit(status=0)
```

It has limits of instructions, time, memory and output, and everything the program writes is escaped. Today it is enough for static programs in C, plain or packed with UPX, unless they use x87, as those that print floating-point numbers do. [What runs, what does not and why](docs/running.md) is written down.

`unpack` goes one step further: it finds where the original program starts and writes it to a new file.

```sh
./dev.sh target/release/tailjump unpack samples/out/hello-asm.upx-5.3.1.all-edits -o hello
```

```text
file         samples/out/hello-asm.upx-5.3.1.all-edits
confinement  Landlock and seccomp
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

That is part of the output. The sample was edited so that `upx -d` refuses it. The new file has the same segments as the program before it was packed, and runs. On 576 samples in C, Rust and Go, static and dynamic, from four releases of UPX, with eleven ways to hide them and with five stubs that no release has, [the entry point and the segments are right](docs/unpacking.md). `upx -d` unpacks 339 of them. Libraries are not unpacked yet. The output of unpacking malware is malware, so the file is private and cannot be executed until you say so.

`run --raw` takes shellcode, and the report says what it wants. This one was written for the tests, and connects to an address reserved for documentation:

```sh
./dev.sh target/release/tailjump run --raw samples/out/raw/connect.bin
```

```text
outcome      asked to run another program, /bin/sh, which the emulator does not run

system calls: 6
  0x40000b  socket(domain=AF_INET, type=SOCK_STREAM, protocol=0) = 3
  0x40001c  connect(sockfd=3, addr=192.0.2.1:4444, addrlen=16) = -1 ENETUNREACH
  0x400043  execve(pathname="/bin/sh", argv=["/bin/sh", "-i"], envp=0x0)
```

That is part of the output. `run` and `unpack` can also write [a trace and the coverage](docs/tracing.md) of what ran, the second one in the format that Lighthouse and Cartographer read.

## Install and verify

Each [release](https://github.com/santyxswc/tailjump/releases) has a static binary for Linux on x86-64 and on arm64. It needs no installation and no libraries. With the [GitHub CLI](https://cli.github.com), logged in:

```sh
archive=tailjump-0.6.0-x86_64-unknown-linux-musl.tar.gz   # or aarch64
gh release download v0.6.0 --repo santyxswc/tailjump --pattern "$archive" --pattern SHA256SUMS
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify "$archive" --repo santyxswc/tailjump \
  --signer-workflow santyxswc/tailjump/.github/workflows/build-release.yml
tar -xzf "$archive"
```

`gh attestation verify` fails unless the archive was built by the release workflow of this repository. Next to the binary, `licenses/` has the license files of the third-party crates it is built with. [`docs/supply-chain.md`](docs/supply-chain.md) explains how to verify without a connection, how to check the bill of materials, how to build the same archive yourself, and what these checks do not cover.

From 0.7.0 there is also a container image for both, with the same programs, their licenses and nothing else: no shell, no libraries, and a user that is not root. `mkdir results` first:

```sh
image=ghcr.io/santyxswc/tailjump:0.7.0
docker run --rm --network none --read-only --cap-drop ALL \
  --security-opt no-new-privileges --user "$(id -u):$(id -g)" \
  --volume "$PWD/packed-program:/sample:ro" --volume "$PWD/results:/out" \
  "$image" unpack /sample -o /out/original --report /out/report.json
```

The options take away the network, the capabilities and the rest of the file system, around a process that [confines itself](docs/adr/0033-confine-the-process-before-the-analysis.md) too. `--user` is there so that the results are yours. `docker run --rm "$image" doctor` says whether the confinement works in your container. How to verify the image, and pin it by its digest, is [in the same document](docs/supply-chain.md#the-container-image).

## Why another emulator

Emulating x86-64 is not new: Unicorn, Qiling, blink and mwemu do it. Repairing a UPX file whose header was tampered with is not new either: static tools do it as long as the stub and the compressed blocks are intact. This project sets out to do three things differently.

- **The analyzer is treated as software that processes hostile input.** No `unsafe` of its own, deterministic runs, a limit on every resource, and no path by which the code that handles the sample can open a file or a socket on the host. The process also confines itself with Landlock and seccomp before it looks at the file, and does not look if it cannot ([ADR 0033](docs/adr/0033-confine-the-process-before-the-analysis.md)). `tailjump doctor` says whether a machine can.
- **Fidelity is measured.** Every supported instruction is compared with the real CPU and with a second emulator, on random states, and the differences that remain are published.
- **Two tables say where it fails.** One lists what it unpacks and what it does not, across UPX versions, compression methods, tampered headers and a packer written for the purpose. The other lists the techniques by which a sample can tell it is being emulated, and which of them work. Both exist: [what is unpacked and how it fails](docs/unpacking.md), and [what finds the emulator](docs/anti-emulation.md).

Unpacking does not rely on the packer's metadata. The emulator follows every byte the sample writes and later executes, so a header that makes `upx -d` give up changes nothing.

## How it is built

- **Layers with one direction.** The CPU knows nothing of ELF or Linux, the simulated kernel knows nothing of unpacking, and the command line decides nothing. A check on the dependency graph enforces it.
- **What touches the sample has no standard library.** Those crates are `no_std` and forbid `unsafe`: they have no way to reach the host ([ADR 0004](docs/adr/0004-no-std-and-no-unsafe-for-what-touches-the-sample.md)).
- **The CPU returns instead of calling back.** It runs until something needs attention (a system call, a fault, a limit) and says why; the loop outside decides what happens next ([ADR 0003](docs/adr/0003-exits-instead-of-callbacks.md)).
- **It is an interpreter, and it is measured.** About 50 million instructions per second, and 35 while it unpacks. [The numbers, how they were taken and what is faster](docs/performance.md) are next to what checks the tests: changes made on purpose, bounded proofs and fuzzing ([ADR 0036](docs/adr/0036-recent-pages-and-a-speed-guard-of-counts.md)).
- **The ELF parser accepts what the Linux kernel loads**, and nothing it would refuse. It reads the program headers and never needs the section table, which packed files do not have ([ADR 0006](docs/adr/0006-own-elf-parser-that-accepts-what-the-kernel-loads.md)).
- **Linux first, with the seams for other systems left open** ([ADR 0008](docs/adr/0008-one-platform-now-seams-for-the-others.md)).

## Where it is going

| Version | What it adds |
| --- | --- |
| 0.1 | Strict ELF64 parser with its fuzzing target, `tailjump info`, and the release pipeline: reproducible build, bill of materials and signed provenance |
| 0.2 | Loading as the kernel does it, memory with mappings and permissions, a disassembler, and packing triage in `info` |
| 0.3 | The integer instruction set, with differential tests against the real CPU and Unicorn |
| 0.4 | The Linux system calls a packer stub uses, and the unpacker: the UPX matrix with tampered headers |
| 0.5 | Enough fidelity to run static C programs, execution traces, and a behaviour report for raw shellcode |
| 0.6 | A packer written for the purpose, with several layers and a decoy, and the anti-emulation matrix |
| 0.7 | Self-confinement of the process, a fuzzing campaign, mutation testing and published performance |
| 1.0 | Comparison with existing tools on the same corpus |

## Limitations today

Many. `run` has the [instructions and system calls of this list](docs/support/x86-64-linux.md), so dynamically linked programs do not start, and those that use x87, or most operations with floating-point numbers, stop there. `disasm` is a linear sweep, so data inside code is shown as instructions. `unpack` has only been measured on UPX and on [a packer written to deceive it](docs/toypack.md), and it does not unpack libraries. Dynamic programs are unpacked but never started. A packer that knows how it decides [can still make it wrong](docs/unpacking.md#who-can-forge-each-signal). What 1.0 will and will not cover is in [ADR 0001](docs/adr/0001-scope-of-1-0.md). In short: 64-bit static ELF files for Linux on x86-64; no Windows or macOS samples, no 32-bit code, no threads, no x87 or AVX.

tailjump is an emulator with declared limits, not a malware sandbox. That a sample unpacks says nothing about whether it is benign.

## Responsible use

Analyze only binaries you are authorised to analyze, and handle real malware only in an isolated virtual machine without network access. The output of unpacking malware is malware. Reverse engineering software can breach its licence, and accessing systems without permission is a crime in most places; in Colombia, Ley 1273 de 2009.

## Feedback and contributing

Questions, bug reports and feature requests go to the [issue tracker](https://github.com/santyxswc/tailjump/issues). [`CONTRIBUTING.md`](CONTRIBUTING.md) explains [what a bug report needs](CONTRIBUTING.md#reporting-bugs) and how to send a change. Never report a security problem in a public issue: use the private form described in [`SECURITY.md`](SECURITY.md). Changes between versions are in [`CHANGELOG.md`](CHANGELOG.md).

## License

[Apache-2.0](LICENSE).
