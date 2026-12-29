# Architecture

This page says which parts tailjump has, which part can know which, and where another system would fit. What happens to a sample from its first instruction to the rebuilt file is in [`design.md`](design.md). The reasons of each decision are in the [decision records](adr/README.md), which are linked here and not repeated.

**In short:** the repository has 18 crates in one workspace. Ten ship. Seven of those ten interpret the sample, and they are built without the standard library and without `unsafe`. A check in CI, `cargo xtask layers`, fails if a crate depends on another one that it should not know.

## The crates

An arrow means "depends on". These are the ten that ship, with the dependencies that they have when they are built, not those of their tests. `tailjump` depends on the seven crates below it, and the picture has only the arrow to the box.

```mermaid
flowchart TD
    cli["tailjump-cli<br/>the command"]
    sandbox["tailjump-sandbox<br/>confines the process"]
    facade["tailjump<br/>the library"]
    cli --> facade
    cli --> sandbox
    facade --> guest

    subgraph guest["Interpret the sample: no_std, no unsafe"]
        unpackelf["tailjump-unpack-elf<br/>evidence of a Linux program, new ELF file"]
        unpack["tailjump-unpack<br/>layers, candidates, verdict"]
        linux["tailjump-linux<br/>loader and system calls"]
        elf["tailjump-elf<br/>reads and writes ELF"]
        trace["tailjump-trace<br/>traces and coverage"]
        iced["tailjump-decode-iced<br/>adapter of iced-x86"]
        core["tailjump-core<br/>processor and memory"]
        unpackelf --> unpack
        unpackelf --> elf
        unpackelf --> core
        unpack --> core
        linux --> elf
        linux --> core
        trace --> core
        iced --> core
    end
```

The other eight are tools, and are never published:

| Crate | What it is for |
| --- | --- |
| `xtask` | The checks and the measurements of this repository, also [next to other tools](evaluation.md) |
| `difftest`, `emulated`, `oracle-native`, `oracle-unicorn` | The comparison of each instruction with a real processor and with Unicorn ([`fidelity.md`](fidelity.md)) |
| `toypack` | The packer that lies ([`toypack.md`](toypack.md)) |
| `confined` | A program that confines itself and tries what is forbidden |
| `bench` | The measurement of the speed ([`performance.md`](performance.md)) |

The fuzzing targets are in `fuzz/`, which is a workspace of its own because it needs another compiler.

## The dependency rule

Each crate has an entry in the root `Cargo.toml`, `[workspace.metadata.layers.<crate>]`. It has the side of the boundary where the crate is, the members that it can depend on, and the third-party crates that it can depend on. There are three sides:

| Side | Which crates | What is asked of it |
| --- | --- | --- |
| `guest` | The seven in the box | Depends only on other `guest` crates, also in its tests. `#![no_std]` in its library. No build script |
| `host` | `tailjump`, `tailjump-sandbox`, `tailjump-cli` | Never depends on a tool, also not in its tests |
| `tool` | The other eight | `publish = false` |

`cargo xtask layers` reads the output of `cargo metadata` and the manifests, and fails if:

* a crate has no entry, or an entry has no crate;
* a crate has a dependency that is not in its entry;
* one of the conditions of the table above is not met;
* a `guest` or a `host` crate does not take the lints of the workspace, where `unsafe_code` is `forbid`, or cannot be published;
* `tailjump-unpack` depends on `tailjump-elf`, `tailjump-linux` or `tailjump-unpack-elf`. This one is in the code of the check, so that changing the entry is not enough.

A second check does not trust the first one: the CI builds the seven crates for `x86_64-unknown-none`, a target that has no standard library to use.

```sh
./dev.sh cargo xtask layers
./dev.sh cargo build --locked --target x86_64-unknown-none -p tailjump-core -p tailjump-decode-iced \
  -p tailjump-elf -p tailjump-linux -p tailjump-trace -p tailjump-unpack -p tailjump-unpack-elf
```

**What the rule does not see.** It is about dependencies, and not about ideas. A crate can depend on nothing and still assume that every system is Linux. [Below](#where-another-system-would-fit) is what was looked at by hand.

The third-party crates inside the box are one: `iced-x86`, in its adapter. It decodes the bytes of the sample, so it is a part of what has to be trusted.

## Where a part can be replaced

These are traits. The part that needs something defines the trait, and another crate implements it, so the dependency goes towards the centre.

| Trait | Defined in | What it asks for | Who implements it |
| --- | --- | --- | --- |
| `Decoder` | `tailjump-core` | An instruction from some bytes | `tailjump-decode-iced`; lists of instructions in the tests |
| `Hooks` | `tailjump-core` | To observe instructions, writes and branches, and to ask for a stop | The tracker of `tailjump-unpack`, the recorder of `tailjump-trace` |
| `System` | `tailjump-unpack` | To answer a system call, to say whether a dynamic linker is about to start, and whether an exception is the end of a library | `tailjump`, with `tailjump-linux`; a small kernel in the tests of the engine |
| `OepStrategy` | `tailjump-unpack` | Evidence about a candidate, when execution arrives and when the run is over | Three in the engine, which know no format, three in `tailjump-unpack-elf` for programs, and one there for libraries |
| `Rebuilder` | `tailjump-unpack` | A file from the memory of the program | `ReuseHeader`, `SynthesizeHeader` and `RebuildLibrary`, in `tailjump-unpack-elf` |
| `Watcher` | `tailjump-unpack` | To look at a run while it is unpacked, for a trace | `tailjump` |
| `Provider` | `tailjump-linux` | A file with a path that the sample asks for | The program itself, the files of `--file`, and the stand-in for a linker |
| `Observer` | `tailjump-linux` | What each system call did to the memory | `tailjump`, which tells the engine |
| `Sink`, `Level` | `tailjump-trace` | Where the bytes of a trace go, and how much is recorded | `tailjump`; the three levels of the crate |
| `Processor` | `difftest` | One instruction on a given state | The real processor, Unicorn and the emulator. These are the oracles of the tests |

## The patterns, and what each one is for

* **The processor returns, and does not call.** `Machine::run` goes on until something needs attention and says what: a system call, an exception, an instruction that it does not have, a limit, a hook that asked to stop, or the end of a time slice. The loop is outside, so the processor does not need to know who answers. A snapshot can be taken wherever it returns, because nothing is half done ([ADR 0003](adr/0003-exits-instead-of-callbacks.md)).
* **An instruction is complete or did not happen.** One that fails changes nothing, so the state after a fault can be compared with that of a real processor ([ADR 0013](adr/0013-one-instruction-per-call-complete-or-not-at-all.md)).
* **An adapter around the decoder.** The engine executes instructions of its own type. If iced-x86 has one that this type cannot express, the answer is "unsupported", and never something similar ([ADR 0002](adr/0002-own-instruction-representation.md), [ADR 0011](adr/0011-iced-x86-behind-an-adapter.md)).
* **Hooks that are chosen when it is compiled.** Each observer says which events it wants, and the code for the others is not generated. So `run` does not pay for what `unpack` needs ([ADR 0014](adr/0014-cache-by-page-version-and-hooks-that-stop.md)).
* **Memory as objects and mappings.** Two addresses can show the same page, and a snapshot shares the pages that did not change. That is what makes it possible to follow UPX 5, which writes a page at one address and executes it at another ([ADR 0010](adr/0010-memory-as-objects-and-mappings.md), [ADR 0018](adr/0018-generated-code-by-byte-of-the-physical-page.md)).
* **Strategies that only give evidence.** None of them decides. They say what they found, with a name, a weight and a group, and one function gives the verdict. So a new format adds evidence without touching the decision ([ADR 0019](adr/0019-candidates-and-a-verdict-by-evidence.md), [ADR 0027](adr/0027-what-was-seen-outweighs-what-the-sample-says.md)).
* **A session whose type is its state.** `Session` goes from `Loaded` to `Running`, and then to `AtEntry` or to the report. Asking for the dump of a program that has not arrived at its entry point does not compile.
* **A facade.** `tailjump` joins the parts, and it is the only one that knows all of them. The command reads arguments, writes files and prints. It decides nothing about a sample.
* **Two checks for what matters.** Each instruction is compared with two references, the loader and the system calls with the kernel of the machine, and the unpacked files with the originals ([ADR 0005](adr/0005-reference-cpus-are-test-only.md)).

## Where the boundary with the host is

The seven crates of the box have no function that opens a file or a socket, because they have no library that does. The bytes of the sample come in as a slice of memory, and what comes out is data. Three places touch the machine:

* **`tailjump`** looks at the clock, for the limit of time.
* **`tailjump-sandbox`** asks the kernel for the confinement. It never sees a byte of the sample.
* **`tailjump-cli`** reads the files that the analyst names, confines the process, and only then hands the bytes over ([ADR 0033](adr/0033-confine-the-process-before-the-analysis.md)).

The [threat model](threat-model.md) has what each boundary protects, and the test of each one.

## Where another system would fit

1.0 only analyzes Linux programs, and only runs on Linux. [ADR 0008](adr/0008-one-platform-now-seams-for-the-others.md) says why some doors were left open, and [ADR 0041](adr/0041-no-platform-trait-before-a-second-platform.md) which ones they are. This is what is there today, and how each thing was looked at.

**What does not know ELF or Linux:**

* `tailjump-unpack` depends only on `tailjump-core`, and `cargo xtask layers` keeps it that way. In its source there is not one mention of ELF or of Linux, not even in a comment.
* `tailjump-core` depends on nothing. Linux is named in some of its comments, to say what the kernel does with an exception, and in no line of code. `syscall` ends the run, and nobody there reads the number.

```sh
grep -rnwE 'ELF|Elf|elf|Linux|linux' crates/tailjump-unpack/src
grep -rnwE 'ELF|Elf|elf|Linux|linux' crates/tailjump-core/src
```

The first one finds nothing, and the second one finds comments.

**What a Windows or a macOS sample would need** is a crate for its format, one with a loader and a simulated system, one with its evidence and its rebuilder, and a branch in `tailjump`. A Windows program calls functions of libraries and not the kernel. A hook at the address of an imported function would stop the run there, which is how the unpacker stops already. Nobody has tried it.

**What a Windows or a macOS host would need** is its own confinement. The CI type-checks the whole workspace for `x86_64-pc-windows-msvc` and `aarch64-apple-darwin` in every change, and runs nothing there. On those systems `tailjump-sandbox` says that there is no confinement, so the command refuses to look at a file unless it gets `--no-sandbox`.

**What is not as open as it looks:**

* **There is no `Platform`.** ADR 0008 wanted a trait with that name, to bundle the loader, the system, the evidence and the rebuilder. [ADR 0041](adr/0041-no-platform-trait-before-a-second-platform.md) leaves it for the day when there is a second platform, because with one implementation its shape would be a guess. `tailjump` names the crates of Linux directly, and shellcode is a different way to start the same simulated Linux. So the seam is between crates and not inside `tailjump`, and a second system would have to change that crate.
* **The engine asks about dynamic linkers.** `System::is_hand_off` exists because of Linux. A system without them does not have to implement it.
* **The memory behaves as that of Linux where systems differ**, as when a change of permissions fails in the middle of a range.
* **The processor only has 64-bit mode**, and says that it is one model, an AMD Athlon 64 of the first generation, whatever the system is ([ADR 0021](adr/0021-cpuid-as-a-contract.md)).

A seam that has only one user is a guess. These have one.
