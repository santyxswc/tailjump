# Changelog

All notable changes to tailjump are recorded in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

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

[Unreleased]: https://github.com/santyxswc/tailjump/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/santyxswc/tailjump/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/santyxswc/tailjump/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/santyxswc/tailjump/releases/tag/v0.1.0
