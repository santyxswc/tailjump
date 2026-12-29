# Design of the unpacker

This page explains how `tailjump-unpack` finds where a packed program starts, and why it is done this way. [`unpacking.md`](unpacking.md) has the method step by step and the results.

## What was measured first

Before writing it, the stubs of UPX 3.96, 4.2.4, 5.0.0 and 5.3.1 were followed one instruction at a time on a real processor. The original entry point is called OEP here.

* **There are three steps.** Control goes through three pieces of code that were written and then executed: a second stage of the stub, a trampoline of 4 to 12 bytes, and the OEP. The trampoline unmaps the second stage and jumps.
* **The first jump into written memory is never the OEP.** It is the second stage, in every version.
* **The trampoline can be in the page of the OEP.** It is written in the gap after the original `.text`, or in a page of its own if there is no gap. Whoever looks at pages sees the trampoline and then nothing new.
* **The page of the OEP cannot be written when it is executed.** In UPX 5 it was written through another mapping of the same memory file, which does not exist any more.
* **The stack pointer is not the one at the start.** The rule that works for many Windows packers fails: the difference depends on the length of the path. What is at the stack pointer does have the shape of the start of a process, and `AT_ENTRY`, `AT_PHDR` and `AT_PHNUM` have the values of the original program.
* **The second stage calls the first one back**, to decompress. So the code that writes the program is not the last one that ran.
* **At the OEP the original is complete.** Each `PT_LOAD` is byte by byte the original one, `.bss` is zero, and the only bytes too many are those of the trampoline. The original section table is not in memory.

## The parts

| Part | Where | What it knows |
| --- | --- | --- |
| Tracking, layers, candidates, snapshots, verdict, dump | `tailjump-unpack` | The processor and the memory of `tailjump-core` |
| Evidence of a Linux program, rebuilding | `tailjump-unpack-elf` | ELF and the stack of a Linux process |
| Writing an ELF file | `tailjump-elf` | The format |
| Traces and coverage of what runs | `tailjump-trace` | The processor and the memory of `tailjump-core` |

The engine does not depend on `tailjump-elf` nor on `tailjump-linux`. `cargo xtask layers` fails if it does, whatever its entry in `Cargo.toml` says, so that another format or system needs no change in it ([ADR 0008](adr/0008-one-platform-now-seams-for-the-others.md)).

## Who wrote each byte

The tracker keeps one byte for each byte of every page that was written: the layer in six bits, a mark for "executed since it was written" and another for "written since the last frame". The key is the physical page. [ADR 0018](adr/0018-generated-code-by-byte-of-the-physical-page.md) has the reasons.

Three things write on behalf of a program: its instructions, the kernel in a system call such as `read`, and a file that the program maps. All three count.

**Layers.** The image of the file is layer 0. What code of a layer writes is in the next one. Ugarte-Pedrero et al. ("SoK: Deep Packer Inspection", IEEE S&P 2015) define layers in almost the same way, with a difference: for them, memory that several layers wrote is in the layer after the *deepest* of those. Here the last writer decides, for each byte. Their rule keeps code that an earlier layer retouches in a deep layer. This one tells apart the bytes of two writers in one page, which is what separates a trampoline from the program next to it.

A consequence that is easy to miss: **the original program is not in the deepest layer**. In UPX 3.96 the decompressor is in layer 0 and writes the program, which is in layer 1, and the second stage writes the trampoline, which is in layer 2. In the later releases the program is in layer 2 too.

## Candidates and the verdict

[ADR 0019](adr/0019-candidates-and-a-verdict-by-evidence.md) has the reasons. In short:

1. An arrival at generated code that was not executed since it was written is a candidate if it comes from another layer, if it is an indirect branch, or if it is a branch of 4096 bytes or more that is not a call. A return to the instruction after a call is none.
2. The state of the whole analysis is kept at the best ones, and execution goes on.
3. When the run is over, each strategy says what it found about each candidate. The best one is confirmed if it has evidence of two different groups, one of them about how a program starts, nothing that was seen later contradicts it, and no other has the same score. [ADR 0027](adr/0027-what-was-seen-outweighs-what-the-sample-says.md) explains the second and the third condition.
4. The analysis goes back to the snapshot. The program has not executed a single instruction there, so it has not changed anything.

A snapshot is a clone of the machine, of the simulated system and of the tracker. The three have to go together: after going back, the memory can give a name that it had already given to another page, and a tracker of the other history would then be wrong about it.

**Leaving the packer behind.** The strongest sign that does not depend on the format is that nothing older is executed again. Each piece of code remembers which candidate was the last one when it was executed for the first time. When code runs whose number is lower than that of a candidate, execution went back, and the candidate is marked. A return to a call does the same with the call, because what comes after the call may never have been executed.

**Weights are data.** Each signal has a name, a group and a weight, and the weights can be changed without touching the code. They were chosen before trying them, and the matrix of UPX samples changed one: `sealed` counts nothing now, because it was at every step of the packer. [`unpacking.md`](unpacking.md#what-the-evidence-is-worth) has the measurements.

## The kernel and the engine

The engine knows no system. `tailjump` joins it to the simulated Linux: each byte that a system call writes and each file that it maps goes to the tracker, with `dispatch_with`. Whoever watches the run, for a [trace or its coverage](tracing.md), is a `Watcher` next to the tracker: `Both` joins two observers into one, with the events that either of them asked for, and each one gets only its own. The types are known when it is compiled, so without a watcher there is nothing to skip.

Permissions and mappings need no event, because the strategies look at the memory itself. A file in memory that is made shorter loses what was known of the rest, since what comes there later is zeros that nobody wrote.

A file that the program made in memory is followed byte by byte, and one that it only maps counts as written by whoever maps it. UPX 5 writes the program through a mapping of a file in memory and executes it through another, and that needs no rule of its own.

## Rebuilding

`ReuseHeader` looks for the ELF header where `AT_PHDR` says and before the first instruction. It is accepted if its entry point is the first instruction, or the address in `AT_ENTRY` for a dynamic program, where the first instruction is of the dynamic linker. The header of the packed file is in memory too, and its entry point is where the analysis started, so it is never accepted. Every segment has to be mapped, with at least its permissions, and with zeros after its contents.

The header is written as it was, also the offset of a section table that is not there any more. The header is a part of the first segment, and changing it would make that segment different from the original.

`SynthesizeHeader` makes a segment for each mapping except the stack. Both erase the trampoline: the executed bytes around the branch that led to the program. A page at the end of a mapping that had nothing else is left out.

## Limits

A sample decides how much it writes, how many layers it makes and how many times it jumps. Each has a limit, and reaching it is a result.

| What grows | Limit | When it is reached |
| --- | --- | --- |
| Bytes that are tracked | `shadow_bytes`, 256 MiB | What belongs to pages that are gone is dropped. If that is not enough, the run ends |
| Layers | `layers`, 48 of 62 | The run ends |
| Candidates | `candidates`, 64 kept | The worst one is dropped and counted |
| Candidates in total | 65,535 | The run ends |
| Snapshots | `snapshots`, 4 at once | The worst one is dropped |
| Snapshots in total | `captures`, 1024 | No more are taken, and it is counted |
| Pages that the snapshots hold | The limit of pages of the memory | Snapshots are dropped, except the best one |
| Instructions without news | `lookahead`, 200 million | The run ends, and it counts as complete |
| Bytes of the dump | `dump_bytes`, 256 MiB | The dump is an error |
| Size of the file | `limit` of the rebuilder | The rebuilding is an error |

What was found before the end is always in the report.
