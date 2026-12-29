# How a program is unpacked

This page says how `tailjump unpack` finds the start of the original program, what it unpacks, and how it fails. [`design.md`](design.md) explains why it works this way. The original entry point is called OEP.

```sh
tailjump unpack packed-program -o original
```

**In short:** 576 packed programs, static and dynamic, are unpacked with the right entry point and the same segments as the original, and the new files run. They were packed by UPX 3.96, 4.2.4, 5.0.0 and 5.3.1, and by five versions of UPX with a stub that was changed for this. 238 of them were edited after packing. `upx -d` unpacks 339 of the 576, and 50 of those 238. The 13 shared libraries, one small library packed by three releases of UPX in several ways, [are unpacked too](#how-a-library-is-unpacked). The [packer of this repository](toypack.md), which is not like UPX, is unpacked too, in its 132 combinations. When it lies about where the program starts, none of 640 files gets a wrong answer that is confirmed. With one more trick, made against the rule that did that, 60 of another 160 do, and [this page says which](#who-can-forge-each-signal). All of this is two packers, one of them our own, and programs that were written or chosen for these tests. It says nothing about other packers.

[Another document](evaluation.md) has the same samples with other tools, and what a scanner finds before and after.

One limit was changed after seeing the samples: with the one of 0.5.0, [23 were not unpacked](#programs-in-go-in-rust-and-with-glibc).

## The method

1. **Run and take note of what is written.** Each byte that is written gets a layer: the one of the code that wrote it, plus one. The image of the file is layer 0.
2. **Stop at each arrival at new code.** An arrival at written code that was not executed yet is a candidate if it comes from another layer, is an indirect branch or is a branch of 4096 bytes or more that is not a call.
3. **Look at the program at that moment**, before the first instruction, and keep a snapshot if the candidate is one of the best so far.
4. **Go on** until the program ends, or until 200 million instructions pass without a candidate or a return to older code.
5. **Decide** with all the evidence, and go back to the snapshot of the best one.
6. **Dump** the memory and make an ELF file, if the best one is confirmed or the analyst chose it.

A dynamic program has [another end](#how-a-dynamic-program-is-unpacked): the run stops when its dynamic linker is about to start, and the file is made there. A library has [another start and another end](#how-a-library-is-unpacked).

The program goes on after the OEP only to collect evidence. The answer does not need it to work. The 370 static samples in C with musl and of UPX itself do run to their end, and [those of Rust and Go do not](running.md). Until 0.4.0 the emulator lacked what a C library needs, 217 failed a few hundred instructions after the OEP, and the answers were the same.

## The evidence

| Signal | Group | Weight | Found when |
| --- | --- | --- | --- |
| `header_entry` | declared | 3 | An ELF header in memory says that the program starts there, and the stack is that of a start |
| `auxiliary_entry` | declared | 3 | `AT_ENTRY` has the address, and the analysis did not start there |
| `start_stack` | start | 2 | RSP points to the arguments, the environment and the auxiliary vector |
| `last_transition` | flow | 2 | It is the last time that execution enters a layer or a place with the state of a start, and nothing older is executed after it. Layers that call each other count as one |
| `start_code` | code | 1 | The code starts as `_start` does |
| `sealed` | memory | 0 | The code cannot be written where it is executed |
| `writer_gone` | memory | 1 | The code that wrote it is not in memory any more |
| `trampoline` | flow | −2 | It jumps to the next candidate after 16 instructions or fewer, and is not executed again. It does not count for [a program that starts with a jump](#a-start-that-jumps-to-another-one) |
| `incomplete` | flow | −10 | Execution ended up in code that was written after it arrived here |
| `overtaken` | flow | 0 | Execution left it for good, to another place where a program could start. It cannot be confirmed |
| `ambiguous` | flow | 0 | It was reached with a jump from another place where a program could start, and [nothing tells which one is the start](#a-start-that-jumps-to-another-one). It cannot be confirmed |
| `passed_on` | flow | 0 | Execution went on, without a call, to new code where no program could start, and [nothing of its own was left in the stack](#a-step-that-leaves-the-stack-as-it-found-it). It is only written if the candidate is not `incomplete` or `overtaken`, which say more. It cannot be confirmed |

A library has [signals of its own](#how-a-library-is-unpacked), and of these only `sealed`, `writer_gone` and `overtaken`.

The verdict is `Confirmed` if the best candidate has evidence for it of two groups, one of them is `declared`, `start` or `code`, it is not `overtaken`, `ambiguous` or `passed_on`, no other has the same score, and its snapshot is there. `flow` and `memory` only say that the packer is over, which is true of any function that runs late. Otherwise it is `Inconclusive` with the reason, or `NothingGenerated`.

The weights were chosen before trying the engine on any real packer, except that of `incomplete`, which is more than all the others together ([ADR 0027](adr/0027-what-was-seen-outweighs-what-the-sample-says.md)). The samples of UPX changed one. `sealed` had a weight of 1, and with `last_transition` it was enough for a verdict. In the 48 dynamic samples of UPX 5 the stub looks for the dynamic linker, does not find it and exits. Its second stage was then protected code in the last layer, and it was confirmed as if it were the program. Now `sealed` is in the report and counts nothing. No sample that was right depended on it. The rest of the weights are as they were, and [below](#what-the-evidence-is-worth) is what each signal is worth.

### A start that jumps to another one

A trampoline leaves the stack as it was and jumps to the program. A program in Go does the same: its first instruction is a jump to the rest of it. In both cases there are two places with the stack of a start, a few instructions apart. The layers, the writers and the number of instructions can be equal too, so what was executed does not tell one from the other. The jump leaves the stack as it is, so the stack does not either.

What is left is what is said of one end and not of the other: the ELF header, `AT_ENTRY`, or code that starts as `_start` does. If the second place was there before the first one was reached, and is of its layer or of an older one:

| Something says that it starts | The start is |
| --- | --- |
| at the first place only | the first one |
| at the second place only | the second one, and the first one is a trampoline |
| at both, or at none | not known. The verdict is inconclusive |

A jump to a newer layer is the last one of a packer, and the first place is never confirmed.

### A step that leaves the stack as it found it

A packer can take every sign of a start away from the program, and then run one more step that has them. That the step went on to code that was already there says nothing: of the 468 static samples of UPX, 290 have a true start that does the same. The C library does it a few instructions after the start, with a function that ends in a jump to another one.

What tells them apart is the stack. That function was called, so there is an address to come back to, and RSP is below the value that it had at the start. A step of a packer has nothing to come back to, and the program needs its arguments where they are. So RSP is as the step found it, or higher.

If that is seen after a candidate, and the place where execution goes does not have the stack of a start, the candidate has `passed_on` and is not confirmed. If the place does have it, [the rule above](#a-start-that-jumps-to-another-one) decides. A call does not count, and neither does going on to the next instruction.

The signal weighs nothing, so it does not change which candidate is the best one. It can turn a confirmed answer into an inconclusive one, and nothing else. No true start of the samples has it. [ADR 0042](adr/0042-a-step-leaves-the-stack-as-it-found-it.md) has the measurements.

## The kind of packer

The report names one of the six types of Ugarte-Pedrero et al., "SoK: Deep Packer Inspection" (IEEE S&P 2015):

| Type | Here it means |
| --- | --- |
| I | One layer, and then the program |
| II | Several layers, one after the other |
| III | Execution goes back to an earlier layer before the program starts |
| IV | The program is complete, and code of the packer is executed after it starts |
| V | More of the program is written while it runs |
| VI | The same, and each piece is written over |

A library is of type IV if its packer calls the original initialization and goes on after it, as UPX does.

Two things are not as in the paper:

* The paper calls UPX a packer of type I. By its own definitions no Linux file of UPX is: there are always two layers or more. It is of type III when the second stage calls the first one back to decompress, and of type II in 5.0.0, where that does not happen. [The table](#the-types-that-were-reported) has what was reported.
* The pieces are counted from the OEP on. The second stage of UPX and the program are in one layer, and counting from the start would call it a program in two pieces.

## The results on UPX

`cargo xtask matrix` unpacks every packed file that `samples/build.sh` makes and compares it with the program before it was packed. The columns are:

* **Entry point.** The verdict is confirmed, and the address is the one of the original. For a position-independent program, it is that address plus where the stub put it.
* **Segments.** The `PT_LOAD` headers are equal, and so are all the bytes that they have in the file.
* **Runs.** The rebuilt file writes the same as the original on a real processor, and ends with the same code.
* **`upx -d`.** The release of UPX that packed the file gives the original back.

`upx -d` does something that tailjump cannot: when it works, the file is the original one byte by byte, with its sections and symbols, which are never in memory. When the headers of UPX are intact it is the better tool. Two edits that it survives, `strings` and `sections`, do not touch what it reads.

Each kind of program has its tables, and the first one has all of them. A dynamic program is right if the verdict is `handed off`. A library is not in the first table. Its entry point is its `DT_INIT`, and it runs if the linker of musl loads it and its function does what the one of the original does.

The programs of UPX itself, `itself` in the table, are packed by their authors. Their original is what `upx -d` gives, so for those four the comparison is with UPX and not with a build of ours.

The edits are described in `samples/src/tamper.c`. `all-edits` applies six at once.

<!-- generated by cargo xtask matrix --write-doc: begin -->

UPX refused 57 combinations of program, release and method. 43 files were equal to another one, and 7 libraries did not work after it packed them. None of them is here.

| Packed programs | Samples | Right in everything | `upx -d` |
| --- | ---: | ---: | ---: |
| static, as UPX made them | 174 | 174 | 174 |
| static, edited afterwards | 196 | 196 | 41 |
| static, other compilers | 48 | 48 | 48 |
| packed with another stub | 70 | 70 | 21 |
| dynamic, as UPX made them | 46 | 46 | 46 |
| dynamic, edited afterwards | 42 | 42 | 9 |
| All | 576 | 576 | 339 |

### As UPX made them

| UPX | Kind | Method | Samples | Entry point | Segments | Runs | `upx -d` |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: |
| 3.96 | static | best | 2 | 2 | 2 | 2 | 2 |
| 3.96 | static | default | 2 | 2 | 2 | 2 | 2 |
| 3.96 | static | itself | 1 | 1 | 1 | 1 | 1 |
| 3.96 | static | lzma | 2 | 2 | 2 | 2 | 2 |
| 3.96 | static | nrv2b | 1 | 1 | 1 | 1 | 1 |
| 3.96 | static | nrv2d | 2 | 2 | 2 | 2 | 2 |
| 3.96 | static | nrv2e | 1 | 1 | 1 | 1 | 1 |
| 3.96 | static-pie | best | 2 | 2 | 2 | 2 | 2 |
| 3.96 | static-pie | default | 2 | 2 | 2 | 2 | 2 |
| 3.96 | static-pie | lzma | 2 | 2 | 2 | 2 | 2 |
| 3.96 | static-pie | nrv2b | 1 | 1 | 1 | 1 | 1 |
| 3.96 | static-pie | nrv2d | 2 | 2 | 2 | 2 | 2 |
| 3.96 | static-pie | nrv2e | 1 | 1 | 1 | 1 | 1 |
| 4.2.4 | static | best | 7 | 7 | 7 | 7 | 7 |
| 4.2.4 | static | default | 7 | 7 | 7 | 7 | 7 |
| 4.2.4 | static | itself | 1 | 1 | 1 | 1 | 1 |
| 4.2.4 | static | lzma | 7 | 7 | 7 | 7 | 7 |
| 4.2.4 | static | nrv2b | 1 | 1 | 1 | 1 | 1 |
| 4.2.4 | static | nrv2d | 7 | 7 | 7 | 7 | 7 |
| 4.2.4 | static | nrv2e | 6 | 6 | 6 | 6 | 6 |
| 4.2.4 | static-pie | best | 3 | 3 | 3 | 3 | 3 |
| 4.2.4 | static-pie | default | 3 | 3 | 3 | 3 | 3 |
| 4.2.4 | static-pie | lzma | 3 | 3 | 3 | 3 | 3 |
| 4.2.4 | static-pie | nrv2b | 1 | 1 | 1 | 1 | 1 |
| 4.2.4 | static-pie | nrv2d | 3 | 3 | 3 | 3 | 3 |
| 4.2.4 | static-pie | nrv2e | 2 | 2 | 2 | 2 | 2 |
| 5.0.0 | static | best | 7 | 7 | 7 | 7 | 7 |
| 5.0.0 | static | default | 7 | 7 | 7 | 7 | 7 |
| 5.0.0 | static | itself | 1 | 1 | 1 | 1 | 1 |
| 5.0.0 | static | lzma | 7 | 7 | 7 | 7 | 7 |
| 5.0.0 | static | nrv2b | 1 | 1 | 1 | 1 | 1 |
| 5.0.0 | static | nrv2d | 7 | 7 | 7 | 7 | 7 |
| 5.0.0 | static | nrv2e | 6 | 6 | 6 | 6 | 6 |
| 5.0.0 | static-pie | best | 3 | 3 | 3 | 3 | 3 |
| 5.0.0 | static-pie | default | 3 | 3 | 3 | 3 | 3 |
| 5.0.0 | static-pie | lzma | 3 | 3 | 3 | 3 | 3 |
| 5.0.0 | static-pie | nrv2b | 1 | 1 | 1 | 1 | 1 |
| 5.0.0 | static-pie | nrv2d | 3 | 3 | 3 | 3 | 3 |
| 5.0.0 | static-pie | nrv2e | 2 | 2 | 2 | 2 | 2 |
| 5.3.1 | static | best | 7 | 7 | 7 | 7 | 7 |
| 5.3.1 | static | default | 7 | 7 | 7 | 7 | 7 |
| 5.3.1 | static | itself | 1 | 1 | 1 | 1 | 1 |
| 5.3.1 | static | lzma | 7 | 7 | 7 | 7 | 7 |
| 5.3.1 | static | nrv2b | 1 | 1 | 1 | 1 | 1 |
| 5.3.1 | static | nrv2d | 7 | 7 | 7 | 7 | 7 |
| 5.3.1 | static | nrv2e | 6 | 6 | 6 | 6 | 6 |
| 5.3.1 | static-pie | best | 3 | 3 | 3 | 3 | 3 |
| 5.3.1 | static-pie | default | 3 | 3 | 3 | 3 | 3 |
| 5.3.1 | static-pie | lzma | 3 | 3 | 3 | 3 | 3 |
| 5.3.1 | static-pie | nrv2b | 1 | 1 | 1 | 1 | 1 |
| 5.3.1 | static-pie | nrv2d | 3 | 3 | 3 | 3 | 3 |
| 5.3.1 | static-pie | nrv2e | 2 | 2 | 2 | 2 | 2 |
| All | | | 174 | 174 | 174 | 174 | 174 |

### Edited afterwards

| Edit | Samples | Entry point | Segments | Runs | `upx -d` |
| --- | ---: | ---: | ---: | ---: | ---: |
| `all-and-contents` | 14 | 14 | 14 | 14 | 0 |
| `all-edits` | 28 | 28 | 28 | 28 | 0 |
| `append` | 14 | 14 | 14 | 14 | 11 |
| `contents` | 14 | 14 | 14 | 14 | 2 |
| `dilute` | 14 | 14 | 14 | 14 | 0 |
| `mark-all` | 14 | 14 | 14 | 14 | 0 |
| `mark-first` | 14 | 14 | 14 | 14 | 0 |
| `mark-last` | 14 | 14 | 14 | 14 | 0 |
| `sections` | 14 | 14 | 14 | 14 | 14 |
| `sizes-random` | 14 | 14 | 14 | 14 | 0 |
| `sizes-zero` | 14 | 14 | 14 | 14 | 0 |
| `strings` | 14 | 14 | 14 | 14 | 14 |
| `tail-zero` | 14 | 14 | 14 | 14 | 0 |
| All | 196 | 196 | 196 | 196 | 41 |

| UPX | Kind | Samples | Entry point | Segments | Runs | `upx -d` |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 3.96 | static | 28 | 28 | 28 | 28 | 6 |
| 4.2.4 | static | 42 | 42 | 42 | 42 | 8 |
| 4.2.4 | static-pie | 14 | 14 | 14 | 14 | 3 |
| 5.0.0 | static | 42 | 42 | 42 | 42 | 9 |
| 5.0.0 | static-pie | 14 | 14 | 14 | 14 | 3 |
| 5.3.1 | static | 42 | 42 | 42 | 42 | 9 |
| 5.3.1 | static-pie | 14 | 14 | 14 | 14 | 3 |
| All | | 196 | 196 | 196 | 196 | 41 |

### Other compilers

| Program | Kind | UPX | Samples | Entry point | Segments | Runs | `upx -d` |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: |
| C, glibc | static | 3.96 | 4 | 4 | 4 | 4 | 4 |
| C, glibc | static | 4.2.4 | 4 | 4 | 4 | 4 | 4 |
| C, glibc | static | 5.0.0 | 4 | 4 | 4 | 4 | 4 |
| C, glibc | static | 5.3.1 | 4 | 4 | 4 | 4 | 4 |
| C, glibc | static-pie | 3.96 | 2 | 2 | 2 | 2 | 2 |
| C, glibc | static-pie | 4.2.4 | 2 | 2 | 2 | 2 | 2 |
| C, glibc | static-pie | 5.0.0 | 2 | 2 | 2 | 2 | 2 |
| C, glibc | static-pie | 5.3.1 | 2 | 2 | 2 | 2 | 2 |
| Go | static | 3.96 | 2 | 2 | 2 | 2 | 2 |
| Go | static | 4.2.4 | 2 | 2 | 2 | 2 | 2 |
| Go | static | 5.0.0 | 2 | 2 | 2 | 2 | 2 |
| Go | static | 5.3.1 | 2 | 2 | 2 | 2 | 2 |
| Rust, glibc | static | 3.96 | 2 | 2 | 2 | 2 | 2 |
| Rust, glibc | static | 4.2.4 | 2 | 2 | 2 | 2 | 2 |
| Rust, glibc | static | 5.0.0 | 2 | 2 | 2 | 2 | 2 |
| Rust, glibc | static | 5.3.1 | 2 | 2 | 2 | 2 | 2 |
| Rust, glibc | static-pie | 3.96 | 2 | 2 | 2 | 2 | 2 |
| Rust, glibc | static-pie | 4.2.4 | 2 | 2 | 2 | 2 | 2 |
| Rust, glibc | static-pie | 5.0.0 | 2 | 2 | 2 | 2 | 2 |
| Rust, glibc | static-pie | 5.3.1 | 2 | 2 | 2 | 2 | 2 |
| All | | | 48 | 48 | 48 | 48 | 48 |

### UPX with another stub

| Change | Program | Kind | Samples | Entry point | Segments | Runs | `upx -d` |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: |
| `all` | C, musl | dynamic | 4 | 4 | 4 | 4 | 0 |
| `all` | C, musl | static | 4 | 4 | 4 | 4 | 0 |
| `all` | C, musl | static-pie | 4 | 4 | 4 | 4 | 0 |
| `all` | Go | static | 2 | 2 | 2 | 2 | 0 |
| `constants` | C, musl | dynamic | 4 | 4 | 4 | 4 | 2 |
| `constants` | C, musl | static | 4 | 4 | 4 | 4 | 2 |
| `constants` | C, musl | static-pie | 4 | 4 | 4 | 4 | 2 |
| `constants` | Go | static | 2 | 2 | 2 | 2 | 1 |
| `marks` | C, musl | dynamic | 4 | 4 | 4 | 4 | 0 |
| `marks` | C, musl | static | 4 | 4 | 4 | 4 | 0 |
| `marks` | C, musl | static-pie | 4 | 4 | 4 | 4 | 0 |
| `marks` | Go | static | 2 | 2 | 2 | 2 | 0 |
| `order` | C, musl | dynamic | 4 | 4 | 4 | 4 | 4 |
| `order` | C, musl | static | 4 | 4 | 4 | 4 | 4 |
| `order` | C, musl | static-pie | 4 | 4 | 4 | 4 | 4 |
| `order` | Go | static | 2 | 2 | 2 | 2 | 2 |
| `xor` | C, musl | dynamic | 4 | 4 | 4 | 4 | 0 |
| `xor` | C, musl | static | 4 | 4 | 4 | 4 | 0 |
| `xor` | C, musl | static-pie | 4 | 4 | 4 | 4 | 0 |
| `xor` | Go | static | 2 | 2 | 2 | 2 | 0 |
| All | | | 70 | 70 | 70 | 70 | 21 |

### Dynamic programs

| UPX | Program | Method | Samples | Entry point | Segments | Runs | `upx -d` |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: |
| 3.96 | Rust, glibc | default | 1 | 1 | 1 | 1 | 1 |
| 3.96 | Rust, glibc | lzma | 1 | 1 | 1 | 1 | 1 |
| 4.2.4 | C, glibc | default | 1 | 1 | 1 | 1 | 1 |
| 4.2.4 | C, glibc | lzma | 1 | 1 | 1 | 1 | 1 |
| 4.2.4 | C, musl | best | 2 | 2 | 2 | 2 | 2 |
| 4.2.4 | C, musl | default | 2 | 2 | 2 | 2 | 2 |
| 4.2.4 | C, musl | lzma | 2 | 2 | 2 | 2 | 2 |
| 4.2.4 | C, musl | nrv2d | 2 | 2 | 2 | 2 | 2 |
| 4.2.4 | C, musl | nrv2e | 2 | 2 | 2 | 2 | 2 |
| 4.2.4 | Rust, glibc | default | 1 | 1 | 1 | 1 | 1 |
| 4.2.4 | Rust, glibc | lzma | 1 | 1 | 1 | 1 | 1 |
| 5.0.0 | C, glibc | default | 1 | 1 | 1 | 1 | 1 |
| 5.0.0 | C, glibc | lzma | 1 | 1 | 1 | 1 | 1 |
| 5.0.0 | C, musl | best | 2 | 2 | 2 | 2 | 2 |
| 5.0.0 | C, musl | default | 2 | 2 | 2 | 2 | 2 |
| 5.0.0 | C, musl | lzma | 2 | 2 | 2 | 2 | 2 |
| 5.0.0 | C, musl | nrv2d | 2 | 2 | 2 | 2 | 2 |
| 5.0.0 | C, musl | nrv2e | 2 | 2 | 2 | 2 | 2 |
| 5.0.0 | Rust, glibc | default | 1 | 1 | 1 | 1 | 1 |
| 5.0.0 | Rust, glibc | lzma | 1 | 1 | 1 | 1 | 1 |
| 5.3.1 | C, glibc | default | 1 | 1 | 1 | 1 | 1 |
| 5.3.1 | C, glibc | lzma | 1 | 1 | 1 | 1 | 1 |
| 5.3.1 | C, musl | best | 2 | 2 | 2 | 2 | 2 |
| 5.3.1 | C, musl | default | 2 | 2 | 2 | 2 | 2 |
| 5.3.1 | C, musl | lzma | 2 | 2 | 2 | 2 | 2 |
| 5.3.1 | C, musl | nrv2d | 2 | 2 | 2 | 2 | 2 |
| 5.3.1 | C, musl | nrv2e | 2 | 2 | 2 | 2 | 2 |
| 5.3.1 | Go | default | 1 | 1 | 1 | 1 | 1 |
| 5.3.1 | Go | lzma | 1 | 1 | 1 | 1 | 1 |
| 5.3.1 | Rust, glibc | default | 1 | 1 | 1 | 1 | 1 |
| 5.3.1 | Rust, glibc | lzma | 1 | 1 | 1 | 1 | 1 |
| All | | | 46 | 46 | 46 | 46 | 46 |

| Edit | Samples | Entry point | Segments | Runs | `upx -d` |
| --- | ---: | ---: | ---: | ---: | ---: |
| `all-and-contents` | 3 | 3 | 3 | 3 | 0 |
| `all-edits` | 6 | 6 | 6 | 6 | 0 |
| `append` | 3 | 3 | 3 | 3 | 3 |
| `contents` | 3 | 3 | 3 | 3 | 0 |
| `dilute` | 3 | 3 | 3 | 3 | 0 |
| `mark-all` | 3 | 3 | 3 | 3 | 0 |
| `mark-first` | 3 | 3 | 3 | 3 | 0 |
| `mark-last` | 3 | 3 | 3 | 3 | 0 |
| `sections` | 3 | 3 | 3 | 3 | 3 |
| `sizes-random` | 3 | 3 | 3 | 3 | 0 |
| `sizes-zero` | 3 | 3 | 3 | 3 | 0 |
| `strings` | 3 | 3 | 3 | 3 | 3 |
| `tail-zero` | 3 | 3 | 3 | 3 | 0 |
| All | 42 | 42 | 42 | 42 | 9 |

### Libraries

| UPX | Method | Samples | Entry point | Segments | Runs | `upx -d` |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 4.2.4 | best | 1 | 1 | 1 | 1 | 1 |
| 4.2.4 | default | 1 | 1 | 1 | 1 | 1 |
| 4.2.4 | nrv2d | 1 | 1 | 1 | 1 | 1 |
| 4.2.4 | nrv2e | 1 | 1 | 1 | 1 | 1 |
| 5.0.0 | best | 1 | 1 | 1 | 1 | 1 |
| 5.0.0 | default | 1 | 1 | 1 | 1 | 1 |
| 5.0.0 | nrv2d | 1 | 1 | 1 | 1 | 1 |
| 5.0.0 | nrv2e | 1 | 1 | 1 | 1 | 1 |
| 5.3.1 | best | 1 | 1 | 1 | 1 | 1 |
| 5.3.1 | default | 1 | 1 | 1 | 1 | 1 |
| 5.3.1 | lzma | 1 | 1 | 1 | 1 | 1 |
| 5.3.1 | nrv2d | 1 | 1 | 1 | 1 | 1 |
| 5.3.1 | nrv2e | 1 | 1 | 1 | 1 | 1 |
| All | | 13 | 13 | 13 | 13 | 13 |

### What the evidence is worth

| Signal | Group | Steps of the packer, 780 | Entry points, 468 | Code of the program, 7126 |
| --- | --- | ---: | ---: | ---: |
| `ambiguous` | flow | 0 | 0 | 4 |
| `auxiliary_entry` | declared | 0 | 468 | 0 |
| `header_entry` | declared | 0 | 468 | 0 |
| `incomplete` | flow | 117 | 0 | 0 |
| `last_transition` | flow | 0 | 452 | 0 |
| `overtaken` | flow | 663 | 0 | 0 |
| `passed_on` | flow | 0 | 0 | 4805 |
| `sealed` | memory | 780 | 468 | 7126 |
| `start_code` | code | 0 | 393 | 31 |
| `start_stack` | start | 0 | 468 | 76 |
| `trampoline` | flow | 390 | 0 | 77 |
| `writer_gone` | memory | 0 | 464 | 7126 |

| Without | Right | Inconclusive | Wrong |
| --- | ---: | ---: | ---: |
| nothing | 468 | 0 | 0 |
| declared: what the ELF header and `AT_ENTRY` say | 450 | 18 | 0 |
| start: the stack | 468 | 0 | 0 |
| memory | 468 | 0 | 0 |
| code | 468 | 0 | 0 |
| declared and start | 393 | 75 | 0 |

### The types that were reported

| UPX | Type | Samples | Deepest layer |
| --- | --- | ---: | ---: |
| 3.96 | III | 61 | 2 |
| 4.2.4 | III | 119 | 2 |
| 5.0.0 | II | 119 | 2 |
| 5.3.1 | III | 119 | 2 |
| 5.3.1, another stub | III | 50 | 2 |

### Packed by toypack

| Layers | Decoy | Pages | Kind | Samples | Entry point | Segments | Runs | Deepest layer | Type |
| ---: | --- | --- | --- | ---: | ---: | ---: | ---: | ---: | --- |
| 1 | no | shared | static | 7 | 7 | 7 | 7 | 3 | II |
| 1 | no | shared | static-pie | 4 | 4 | 4 | 4 | 3 | II |
| 1 | no | separate | static | 7 | 7 | 7 | 7 | 3 | II |
| 1 | no | separate | static-pie | 4 | 4 | 4 | 4 | 3 | II |
| 1 | yes | shared | static | 7 | 7 | 7 | 7 | 3 | III |
| 1 | yes | shared | static-pie | 4 | 4 | 4 | 4 | 3 | III |
| 1 | yes | separate | static | 7 | 7 | 7 | 7 | 3 | III |
| 1 | yes | separate | static-pie | 4 | 4 | 4 | 4 | 3 | III |
| 2 | no | shared | static | 7 | 7 | 7 | 7 | 4 | II |
| 2 | no | shared | static-pie | 4 | 4 | 4 | 4 | 4 | II |
| 2 | no | separate | static | 7 | 7 | 7 | 7 | 4 | II |
| 2 | no | separate | static-pie | 4 | 4 | 4 | 4 | 4 | II |
| 2 | yes | shared | static | 7 | 7 | 7 | 7 | 4 | III |
| 2 | yes | shared | static-pie | 4 | 4 | 4 | 4 | 4 | III |
| 2 | yes | separate | static | 7 | 7 | 7 | 7 | 4 | III |
| 2 | yes | separate | static-pie | 4 | 4 | 4 | 4 | 4 | III |
| 3 | no | shared | static | 7 | 7 | 7 | 7 | 5 | II |
| 3 | no | shared | static-pie | 4 | 4 | 4 | 4 | 5 | II |
| 3 | no | separate | static | 7 | 7 | 7 | 7 | 5 | II |
| 3 | no | separate | static-pie | 4 | 4 | 4 | 4 | 5 | II |
| 3 | yes | shared | static | 7 | 7 | 7 | 7 | 5 | III |
| 3 | yes | shared | static-pie | 4 | 4 | 4 | 4 | 5 | III |
| 3 | yes | separate | static | 7 | 7 | 7 | 7 | 5 | III |
| 3 | yes | separate | static-pie | 4 | 4 | 4 | 4 | 5 | III |
| All | | | | 132 | 132 | 132 | 132 | | |

### Packed by toypack, with lies

| The step that lies | How the program starts | Samples | Right | Inconclusive | Wrong |
| --- | --- | ---: | ---: | ---: | ---: |
| before it is written | as UPX leaves it | 80 | 80 | 0 | 0 |
| before it is written | without header and `AT_ENTRY` | 80 | 80 | 0 | 0 |
| before it is written | the same, written by two layers | 80 | 80 | 0 | 0 |
| before it is written | without header, `AT_ENTRY` and `AT_PAGESZ` | 80 | 64 | 16 | 0 |
| before it is written | the same, with its stack moved | 80 | 64 | 16 | 0 |
| after it is complete | as UPX leaves it | 80 | 80 | 0 | 0 |
| after it is complete | without header and `AT_ENTRY` | 80 | 50 | 30 | 0 |
| after it is complete | the same, written by two layers | 80 | 50 | 30 | 0 |
| after it is complete | without header, `AT_ENTRY` and `AT_PAGESZ` | 80 | 0 | 80 | 0 |
| after it is complete | the same, with its stack moved | 80 | 0 | 20 | 60 |
| All | | 800 | 548 | 192 | 60 |

| Lies | Samples | Right | Inconclusive | Wrong |
| --- | ---: | ---: | ---: | ---: |
| none | 50 | 38 | 12 | 0 |
| `AT_ENTRY` | 50 | 38 | 12 | 0 |
| code | 50 | 38 | 7 | 5 |
| header | 50 | 38 | 12 | 0 |
| stack | 50 | 38 | 7 | 5 |
| `AT_ENTRY`, code | 50 | 38 | 7 | 5 |
| `AT_ENTRY`, stack | 50 | 28 | 17 | 5 |
| header, `AT_ENTRY` | 50 | 38 | 12 | 0 |
| header, code | 50 | 38 | 7 | 5 |
| header, stack | 50 | 28 | 17 | 5 |
| stack, code | 50 | 38 | 7 | 5 |
| `AT_ENTRY`, stack, code | 50 | 28 | 17 | 5 |
| header, `AT_ENTRY`, code | 50 | 38 | 7 | 5 |
| header, `AT_ENTRY`, stack | 50 | 28 | 17 | 5 |
| header, stack, code | 50 | 28 | 17 | 5 |
| header, `AT_ENTRY`, stack, code | 50 | 28 | 17 | 5 |

<!-- generated by cargo xtask matrix --write-doc: end -->

### How to read the evidence

The first table counts the candidates of the static samples by what they are. The steps of the packer are the candidates before the OEP, and those after it are functions of the program that are executed for the first time.

* `start_stack` was never at a step of the packer. When the trampoline starts, the stack still has data of the stub, so it tells a trampoline from an OEP. This was not known before measuring it. It is still there at some candidates after the OEP, until the program touches the stack, and those have nothing else.
* `sealed` was at every candidate, so it tells nothing.
* `last_transition` is at 452 of the 468 entry points, and nowhere else. In the other 16 it is nowhere. They are the position-independent programs with glibc, in C and in Rust, which [stop at an instruction that the emulator does not have](running.md) before anybody can say which transition was the last one.
* In 0.5.0 it was in the wrong place in all the programs that are in two layers. The second stage of UPX 3.96 and 4.2.4 writes the addresses of the calls again, and execution goes from one layer to the other all the time. Those layers count as one now ([ADR 0027](adr/0027-what-was-seen-outweighs-what-the-sample-says.md)).
* `incomplete` and `overtaken` are at the 780 steps of the packer, one of the two at each, and at no OEP.
* The best 64 candidates are kept. The programs in two layers have more, and the ones that are lost include the steps of the packer. That is why the first column has 780 and not more.
* `trampoline` is at no entry point. The programs of Go and two of UPX begin with a jump, and [what else is known of them](#a-start-that-jumps-to-another-one) tells them from a trampoline.
* `ambiguous` is at a function of the four programs of Go that are in two layers, after the OEP, where it changes nothing.
* `passed_on` is at no entry point. It is at no step of UPX either, because they all have `incomplete` or `overtaken`. Many functions of the program have it: a function that is called deep inside is followed by others that are not.
* `start_code` recognizes no program of Go, and is at 31 functions that are not the start of anything.

The second table decides again without some evidence, with the same rule and the same candidates. `AT_ENTRY` and the ELF header are what a packer can lie about most easily. Taking evidence away costs answers, and gives none that is false. In 0.5.0, without the header, `AT_ENTRY` and the stack, 60 were wrong and confirmed.

It is an estimate: what the engine saw, such as `last_transition`, was decided with all the evidence. So the engine was also run without the strategies themselves, on the same 468 samples:

| Without | Right | Inconclusive | Wrong |
| --- | ---: | ---: | ---: |
| the header and `AT_ENTRY` | 450 | 18 | 0 |
| those and the stack | 322 | 146 | 0 |

The 18 are all the static programs of Go. The right address and the one that it jumps to are both in the report.

### The results on a packer that is not UPX

[`toypack`](toypack.md) is the packer of this repository. It has up to three encrypted layers and a loader, and nothing in common with UPX. `upx -d` is not in its tables because there is nothing of UPX in these files, and a tool that reads the format of a packer has nothing to read. The four releases refused the three files that were tried.

**Without lies, the 132 combinations are right**, and they were with the engine of 0.5.0, before anything was changed: 11 programs, with one to three layers, with and without a decoy, and with each layer in the page of the previous one or in another. Two of the programs generate code of their own after they start.

**With lies**, a step of the packer says that it is the program. There are 16 combinations of four lies, told by two different steps, and the real program is left in four ways: with its header and `AT_ENTRY` in place, without them, without them and written by two layers, and without `AT_PAGESZ` too. That makes 128 ways to pack 5 programs, which are 640 files:

| Engine | Right | Inconclusive | Wrong |
| --- | ---: | ---: | ---: |
| 0.5.0 | 274 | 77 | 289 |
| 1.0.0 | 484 | 96 | 60 |
| now | 484 | 156 | 0 |

The 60 of 1.0.0 had one thing in common. The program was complete in memory when the step that lied was executed, and nothing was left of what a Linux program has when it starts, not even a valid stack. Then what was seen was a jump from generated code to other code that was already there, which is what programs do all the time. [What the step did with the stack](#a-step-that-leaves-the-stack-as-it-found-it) is not, and now the 60 are inconclusive.

**With the stack moved** is a fifth way to leave the program, made to defeat that rule: the program starts with a copy of its stack, one page lower. It adds 160 files. Of those, 64 are right, 36 are inconclusive and **60 are wrong and confirmed**. They are the same 60 combinations, with a loop of a few instructions more. So the rule makes the lie more expensive, and does not end it.

When the header of the original is not in memory, no tool can give it back: the rebuilt file has a new one.

### Who can forge each signal

Everything in the memory of a sample was written by the sample, so none of this is proof. What changes is what a lie costs.

| Signal | Who can forge it, and how | What limits it |
| --- | --- | --- |
| `header_entry` | Any step, with one write in the header | It needs the stack of a start |
| `auxiliary_entry` | Any step, with one write in the stack. The kernel puts there the entry of the packed file, which never counts | The same |
| `start_stack` | Any step, by putting RSP back where the kernel left it. A program can also lose it, if the packer breaks the auxiliary vector | If the real program has it too, the two contradict each other |
| `start_code` | Any step, with one instruction | It weighs 1 |
| `last_transition` | It cannot be written. The step has to run last, or the rest of the program has to look like a part of it | The program itself moves it away, unless it has no sign of a start |
| `writer_gone` | Any step, by unmapping the previous one | It weighs 1, and confirms nothing without a group about the start |
| `trampoline` | A packer avoids it with 17 instructions, and can cause it by jumping early | It is only against a candidate |
| `incomplete` | It cannot be caused in the real program unless something is written after it starts, and then executed for good. A step avoids it only if everything was written before it | |
| `passed_on` | A packer avoids it by leaving something in the stack: it moves the stack of the program, or calls the program. A program causes it if it takes its arguments off the stack and then jumps | It takes away an answer and never gives one |
| `overtaken` | A program can cause it by jumping, later, to something that looks like a start | It takes away an answer and never gives one |
| `ambiguous` | A packer can cause it with a trampoline, if nothing else says where the program starts | The same |
| `library_call` | Any step of a library, by leaving the three registers as it got them | It confirms nothing alone. Two places that have it contradict each other |
| `library_header` | Any step of a library, by writing headers in its stack | It needs `library_call`. The file is made only if the headers describe the memory |

**What can still be forged**, and gives a wrong answer that is confirmed:

* a program that is complete, has no sign of a start, and is reached from a step that has them and leaves something in the stack. Moving the stack works with any program, and those are the 60. A call is enough for a program that does not read its arguments, and it looks like any program that calls its first function;
* a step in the layer of the program and less than 4096 bytes away from its start, that goes there with a direct branch. The program is not a candidate then, whatever signs it has, because that is also how each function goes on inside itself. The packer needs free room next to the start. No file of the tables does it, and a test of the engine does;
* a step that only goes on to the real start, with the stack untouched and in 16 instructions or fewer, to its layer or to an older one, or without any jump. With a jump it also has to lie in the header or in `AT_ENTRY`, or to begin as `_start` does, and the program must not. That address is a start that works, but it is not the original one;
* a program that was changed to jump, when it ends, to code that was generated then and that lies;
* a library that is complete, whose packer calls a function of its own in the same layer with the arguments and false headers, and that goes from there to the original one without the arguments. This was not measured: toypack does not pack libraries.

**What makes the answer inconclusive** is cheaper: two places that look like a start are enough. All the candidates are in the report, and `--oep` takes the one that the analyst chooses.

### How a dynamic program is unpacked

The stub of a dynamic program maps the program, opens its dynamic linker, maps that too, and jumps to it. The program does not start. At that moment it is complete in memory, and nobody has applied its relocations yet, so the segments are those of the file. The run ends there, and the verdict is `handed off`. The report has two addresses: the entry point of the program, from `AT_ENTRY` and its header in memory, and that of the linker.

```text
verdict      handed off, the dynamic program starts at 0x7ffff7ff905e
outcome      it was about to start the dynamic linker of the original program
instructions 89269

linker       /lib/ld-musl-x86_64.so.1
source       a stand-in that does nothing, because no file was given
linker entry 0x7ffff7fed078, loaded at 0x7ffff7fed000
```

* **The linker does not have to be there.** If the program asks for one that nobody gave with `--file`, it gets a stand-in: a library of 8 KiB that is made in memory. It is enough because it never runs. A stub that looks inside will notice.
* **The file that is rebuilt is the original up to the end of its last segment.** In the 72 samples in C with musl there is not one different byte up to there, and in the others the matrix compares the segments. What is missing are the sections and the symbols.
* **"Runs" means on this machine with the real linker.** The development image does not have the one of musl. There the matrix gives the program to the linker as an argument, and it loads it. Apart from the matrix, the 108 rebuilt files were started once by the kernel in the image of the samples, which has both linkers, and all of them wrote what the original does. With the real linker given with `--file`, 16 files of each program and release came out the same as with the stand-in, byte by byte.
* **It is not evidence about an entry point.** It is a fact: control arrived at the first instruction of a file that the sample did not write. The stack still has to lead to a program that asks for a linker. If it does not, there is no file. [ADR 0031](adr/0031-hand-off-to-a-dynamic-linker-is-an-end.md) has the measurements and the limits.

### Programs in Go, in Rust and with glibc

These samples are the same small programs, but their C library or their runtime makes them large: 0.7 MB with glibc, 2 MB in Go. UPX 3.96 to 5.0.0 refuse the position-independent program of Go, and 3.96 the dynamic one of glibc.

**The first run did not unpack all of them.** The analysis gave up after 50 million instructions without news, and the LZMA of UPX 5 needs from 70 to 143 million for these programs, in a single stretch. All the failures were of that kind, 23 of the 199 samples that there were then in the groups that are not C with musl and static, and none gave a wrong answer: the verdict was inconclusive. The limit is now 200 million. It was chosen after seeing these samples, so that they all pass says little about larger ones.

**Four were not confirmed for a time**, the static program of Go packed by 3.96 and 4.2.4. It begins with a jump, `_rt0_amd64_linux`, and those releases leave the program in two layers. The jump goes from one to the other with the stack untouched, and that looked like a step of a packer that is left for good. Now [what else is known of each end of the jump](#a-start-that-jumps-to-another-one) decides, and here the header and `AT_ENTRY` say that the program starts before it. The first version of this rule always believed the first place, and took the trampoline of [`trampoline`](#the-programs-that-unpack-themselves) for the program. That sample found the mistake.

The emulator does not run Go or Rust [to their end](running.md), and it does not have to: the file is made before the first instruction of the program.

### What was changed in UPX

`samples/src/upx` has four patches for the source of UPX 5.3.1, and the image of the samples compiles it once with each one and once with all of them. The stubs are compiled too, from their own source.

| Change | What it does | What `upx -d` says |
| --- | --- | --- |
| `marks` | Other magic numbers in the packer and in the stub, and no text with the name and the version | `not packed by UPX` |
| `constants` | Another constant in the three NRV formats, so no other decoder reads them | `compressed data violation`. With LZMA it gives the original back, because only the stub is compressed with NRV then |
| `xor` | The program is encrypted before it is compressed, and the stub decrypts it | `ElfXX_Ehdr corrupted` |
| `order` | The pieces of the second stage in another order, with all the decoders | It gives the original back: the data is as always |
| `all` | The four together | `not packed by UPX` |

`upx -d` is the official 5.3.1. Nothing in tailjump knows about these changes.

They are changes of ours, one for each part of a stub that is easy to change. They do not say what the packers of real malware change. [ADR 0032](adr/0032-samples-from-other-compilers-and-another-stub.md) has how they are made.

### How a library is unpacked

A library is not started by its entry point. A dynamic linker maps it and calls the function that its `DT_INIT` names, and UPX puts its stub there. tailjump does the part of the linker that such a function can notice: it maps the library, takes the pages between its segments, gives the three arguments that glibc gives, and puts a return address in a page where nothing can be executed. The run ends when execution arrives there.

```text
library      loaded at 0x7ffff7ff7000, its DT_INIT was called at 0x7ffff7ff8da0
verdict      confirmed, the library starts at 0x7ffff7ff8000
packer type  IV
outcome      the initialization of the library returned to the dynamic linker
instructions 324377

rebuilt      library.so
size         24584
entry        0x0
init         0x1000
header       the original one
```

**A file is taken for a library** if it can be nothing else: it is position independent, asks for no interpreter, needs other libraries or has a name as one, has `DT_INIT`, and its entry point is zero or that same address. If it is not clear, it starts as a program. `--as library` and `--as program` say it for the file, and the report has who decided.

The stub calls the original initialization when the library is complete, and goes on when it returns. So the rules for a program do not apply, and there are others:

| Signal | Group | Weight | Found when |
| --- | --- | --- | --- |
| `library_call` | start | 2 | The registers have the number of arguments, the arguments and the environment |
| `library_header` | memory | 3 | The stack of the packer has other headers of this library, and they say that the address is code of it. It counts only with `library_call` |
| `overtaken` | flow | 0 | Later, execution entered another layer, or code that was written after it, or another place with the arguments. The way out of the packer does not count, if it was there before and the run ends in it |

`passed_on` is not among them. A program never returns, and an initialization does: then the stack is as the packer left it before the call, and the packer goes on. That is what the signal looks for, and every library packed by UPX does it.

* **The file is the original up to the end of its last segment.** In the 13 samples there is not one different byte in those 24,584. What is missing are the sections and the symbols.
* **Two things are corrected**, because the packer does not do it in memory: the headers, with the ones that it has in its stack, and `DT_INIT`, with the address where the call was seen. If there are no headers, or two that are different, there is no file.
* **What a linker does with the data is not done.** The relocations are not applied, so the data are those of the file. An initialization that calls another library crashes, after its start was seen.
* **It is little evidence.** All the samples are one small library in C with musl, whose initialization does nothing. A library that only has `DT_INIT_ARRAY` is not covered, and one that generates code when it starts is inconclusive.

[ADR 0043](adr/0043-call-the-initialization-of-a-library-as-its-linker-does.md) has the measurements and the limits.

### How to repeat it

```sh
./dev.sh images stable samples
./dev.sh samples sh samples/build.sh
./dev.sh samples sh samples/upx.sh
./dev.sh sh -c 'TAILJUMP_KERNEL_DIFF=1 cargo run --release --locked -p xtask -- matrix'
```

It takes about ten minutes. It fails if fewer samples are right, or more are wrong, than what is recorded in `xtask/src/matrix/kinds.rs` and `own.rs`, and CI runs it. It executes the rebuilt programs, so it asks for the variable and refuses to run as root.

## The report in JSON

`--report FILE` and `--format json` write one object with the schema `tailjump.unpack/1`. Two analyses of one file with the same options give the same bytes, unless the time ended one of them.

| Field | Contents |
| --- | --- |
| `format`, `os`, `arch` | `elf64`, `linux` and `x86-64` |
| `library` | `null`, or how the file was started if it was as a library: `decided_by` (`file` or `analyst`), `base`, the address of its `init` in memory, and whether that function `returned` to the linker |
| `verdict` | An object with `kind`: `confirmed`, `chosen`, `inconclusive`, `hand_off` or `nothing_generated`. The first three have the `candidate` and its `address`, and `inconclusive` has the `reason`. `hand_off` has the `address` where the dynamic program starts |
| `hand_off` | `null`, or the moment in which a dynamic linker was about to start: `program_entry` and `interpreter`, which are `null` if the stack does not lead to a dynamic program, `source` (`given` or `stand_in`), `linker_entry`, `linker_base`, the `branch` that went there, and the `instructions` before it |
| `file` | `null`, or what was rebuilt: `size`, `entry`, the `init` of a library, `header` (`original` or `new`), `header_error` with the reason for a new one, and a `warning`. The contents are only in the file of `-o` |
| `confinement` | As in the report of `run` |
| `no_file` | Why there is no file, or `null` |
| `packer_type` | From `I` to `VI`, or `null` |
| `candidates` | A list with `id`, `address`, `standing`, `score`, `evidence`, `layer`, `from_layer`, `branch`, `instructions` executed before it, `writer`, `returned` and `trampoline`. Each piece of evidence has `name`, `group`, `weight` and `meaning` |
| `dropped_candidates` | How many are not in the list. It has the best 64 |
| `layers` | For each one, the bytes `written` and `executed`, its `frames`, and its `regions` in memory at the end |
| `transitions` | `from`, `to`, how many times, and where the `first` one arrived |
| `outcome`, `instructions`, `unknown_system_calls`, `missing_files`, `trace`, `coverage` | As in [the report of `run`](running.md#the-report-in-json). `outcome` has two more `kind`s: `settled`, when nothing new happened for a long time, and `handed_off`, when the run ended at a dynamic linker: the one of a program that was about to start, or the one that a library returned to. Its `limit` can be `tracking`, `layers` or `candidates` too |

What the program writes is not in this report. `tailjump run` shows it.

## The programs that unpack themselves

They are in `samples/src/unpacking`, and `samples/build.sh` builds them. Each one is also executed on the processor of the machine, and the script writes down what it hides and where it starts.

| Program | What it does | Candidates | Chosen | Score | Type |
| --- | --- | --- | --- | --- | --- |
| `one-layer` | Decrypts the program and jumps to it | 1 | 1 | 5 | I |
| `two-layers` | The first layer decrypts a second one | 2 | 2 | 5 | II |
| `three-layers` | The same with one more, which reaches the last one without a jump | 3 | 3 | 5 | II |
| `decoy` | Calls a function that it wrote, and later jumps to the program | 2 | 2 | 5 | III |
| `generates-code` | The program writes a function and calls it | 2 | 1 | 5 | I |
| `trampoline` | A trampoline next to the program, in its page and in its layer | 2 | 2 | 5 | I |
| `moved` | Decrypts the program, copies it to another place and erases the first copy | 1 | 1 | 5 | I |
| `upx-shape` | The three steps of UPX, with a program that is an ELF file | 3 | 3 | 11 | III |

All of them are confirmed, at the right address. In every one:

* the memory of the dump is what was hidden, byte by byte;
* nothing has been written to the output at the moment of the dump;
* the result is the same with and without the cache of instructions, and with any slices;
* the file that `SynthesizeHeader` makes runs on the processor of the machine and writes the same.

For `upx-shape`, `ReuseHeader` gives back the hidden file, byte by byte. The trampoline was in the page of the program, and it is erased. The others have no ELF header to use again.

These commands repeat it:

```sh
./dev.sh images samples
./dev.sh samples sh samples/build.sh
./dev.sh cargo test --locked -p tailjump-unpack-elf --test suite samples -- --ignored
```

## Speed

Whole files, in millions of instructions per second of processor time on the machine of the author, the best of five runs:

| File | Instructions | `tailjump run` | `tailjump unpack` | Less | `unpack` in 0.5.0 |
| --- | ---: | ---: | ---: | ---: | ---: |
| `upx-5.3.1` | 54,110,780 | 51.6 | 34.9 | 32% | 15.0 |
| `upx-3.96` | 146,065,710 | 51.4 | 37.3 | 27% | 16.3 |
| `table-static.upx-5.3.1-lzma` | 11,438,616 | 50.2 | 36.5 | 27% | 17.5 |

The aim was 20 million with the engine. [How it is measured, what was changed and how it compares with other emulators](performance.md) has a document of its own.

To follow the program costs more in proportion than in 0.5.0, where it was between 13% and 16%, because the rest is what was made faster. In time it is a little less: between 7 and 9 nanoseconds for each instruction, and between 8 and 11 before.

* More than 99.9% of the instructions of these three files take a short way through the tracker: code of the image, or code that was already executed in this layer. The slow way does not matter.
* One instruction in 12 to 17 writes. More than 99.8% of the writes find their page in the table of the recent ones.

Following blocks and not instructions would do more, and is left for later.

## How it fails

* **A program that is unpacked in pieces while it runs** (types V and VI). There is no moment in which all of it is in memory. The dump has what was there when it started, or when the last piece did.
* **A last layer that works for a long time.** If it executes more than 200 million instructions without a call into new code and without returning to older code, the run ends before the program starts. The verdict is then inconclusive, because only the evidence about how a program starts confirms one. LZMA takes about 100 instructions for each byte, so with UPX 5 this happens from about 2 MB on, and `--lookahead` and `--max-instructions` are the way out. [It happened with 50 million](#programs-in-go-in-rust-and-with-glibc).
* **A program that jumps to code that it wrote, and never comes back.** It is what a packer does, so its true entry point gets `incomplete`, and the verdict is inconclusive. If it calls that code, as a just-in-time compiler does, nothing changes.
* **Calls back to the packer.** If the program calls code of layer 0 after it starts, as when imports are resolved late, the candidate loses `last_transition`.
* **Short programs that begin with a jump.** An OEP that jumps at once to a function that is new looks like a trampoline. The evidence about ELF or about the code [tells them apart](#a-start-that-jumps-to-another-one). Without any, the verdict is inconclusive, also for a program that a real trampoline led to.
* **A trampoline that is not a candidate.** One in the layer of the program that is reached with a direct and near jump is not told apart from it. It is still erased if it led to the program.
* **A sample that knows the evidence.** Each signal can be imitated, and [the table above](#who-can-forge-each-signal) says how. Most lies end in an inconclusive verdict. A program without any sign of a start and with its stack moved, after a step that has them, gives a wrong answer that is confirmed. So does a step right next to the start.
* **A program that takes its arguments off the stack and then jumps** to code that is far, with nothing else in the stack. It looks like [a step that leaves the stack as it found it](#a-step-that-leaves-the-stack-as-it-found-it), so the verdict is inconclusive. No sample does it. It would be a program in assembler, because a C library calls.
* **Two candidates with the same score.** The verdict is inconclusive, and both are in the report.
* **What was never in memory** is not in the file: the section table, the symbols, and the parts of the file that are not in a `PT_LOAD`.
* **Libraries that are not like the samples**: without `DT_INIT`, or whose initialization needs data that a linker changes. [Below the results](#how-a-library-is-unpacked).
* **A dynamic program whose linker is changed in memory** before the jump. That is code that the sample generated, and not a file. What the stand-in cannot hide is [below the results](#how-a-dynamic-program-is-unpacked) too.
* **Other packers.** Only UPX and the packer and the programs of this repository were tried.
