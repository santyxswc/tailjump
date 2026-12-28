# How a program is unpacked

This page says how `tailjump unpack` finds the start of the original program, what it unpacks, and how it fails. [`design.md`](design.md) explains why it works this way. The original entry point is called OEP.

```sh
tailjump unpack packed-program -o original
```

**In short:** the 370 static samples of UPX 3.96, 4.2.4, 5.0.0 and 5.3.1 are unpacked with the right OEP and the same segments as the original, also the 196 that were edited after packing. `upx -d` unpacks 41 of those 196. The 72 dynamic programs and the 13 libraries are not unpacked, and none of them gets a wrong answer that is confirmed. The [packer of this repository](toypack.md), which is not like UPX, is unpacked too, in its 132 combinations. When it lies about where the program starts, 60 of 640 files get a wrong answer that is confirmed, and [this page says which](#who-can-forge-each-signal). All of this is two packers, one of them our own, and programs that were written or chosen for these tests. It says nothing about other packers.

## The method

1. **Run and take note of what is written.** Each byte that is written gets a layer: the one of the code that wrote it, plus one. The image of the file is layer 0.
2. **Stop at each arrival at new code.** An arrival at written code that was not executed yet is a candidate if it comes from another layer, is an indirect branch or is a jump of 4096 bytes or more.
3. **Look at the program at that moment**, before the first instruction, and keep a snapshot if the candidate is one of the best so far.
4. **Go on** until the program ends, or until 50 million instructions pass without a candidate or a return to older code.
5. **Decide** with all the evidence, and go back to the snapshot of the best one.
6. **Dump** the memory and make an ELF file, if the best one is confirmed or the analyst chose it.

The program goes on after the OEP only to collect evidence. The answer does not need it to work, but it does: the 370 samples run to their end. Until 0.4.0 the emulator lacked what a C library needs, 217 failed a few hundred instructions after the OEP, and the answers were the same.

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
| `trampoline` | flow | −2 | It jumps to the next candidate after 16 instructions or fewer, and is not executed again |
| `incomplete` | flow | −10 | Execution ended up in code that was written after it arrived here |
| `overtaken` | flow | 0 | Execution left it for good, to another place where a program could start. It cannot be confirmed |

The verdict is `Confirmed` if the best candidate has evidence for it of two groups, one of them is `declared`, `start` or `code`, it is not `overtaken`, no other has the same score, and its snapshot is there. `flow` and `memory` only say that the packer is over, which is true of any function that runs late. Otherwise it is `Inconclusive` with the reason, or `NothingGenerated`.

The weights were chosen before trying the engine on any real packer, except that of `incomplete`, which is more than all the others together ([ADR 0027](adr/0027-what-was-seen-outweighs-what-the-sample-says.md)). The samples of UPX changed one. `sealed` had a weight of 1, and with `last_transition` it was enough for a verdict. In the 48 dynamic samples of UPX 5 the stub looks for the dynamic linker, does not find it and exits. Its second stage was then protected code in the last layer, and it was confirmed as if it were the program. Now `sealed` is in the report and counts nothing. No sample that was right depended on it. The rest of the weights are as they were, and [below](#what-the-evidence-is-worth) is what each signal is worth.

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

The programs of UPX itself, `itself` in the table, are packed by their authors. Their original is what `upx -d` gives, so for those four the comparison is with UPX and not with a build of ours.

The edits are described in `samples/src/tamper.c`. `all-edits` applies six at once.

<!-- generated by cargo xtask matrix --write-doc: begin -->

UPX refused 49 combinations of program, release and method. 43 files were equal to another one, and 7 libraries did not work after it packed them. None of them is here.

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

### Dynamic programs and libraries

| Kind | UPX | Samples | Confirmed | Inconclusive | Nothing generated | `upx -d` |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| dynamic | 4.2.4 | 24 | 0 | 24 | 0 | 13 |
| dynamic | 5.0.0 | 24 | 0 | 24 | 0 | 13 |
| dynamic | 5.3.1 | 24 | 0 | 24 | 0 | 13 |
| library | 4.2.4 | 4 | 0 | 4 | 0 | 4 |
| library | 5.0.0 | 4 | 0 | 0 | 4 | 4 |
| library | 5.3.1 | 5 | 0 | 5 | 0 | 5 |

### What the evidence is worth

| Signal | Group | Steps of the packer, 640 | Entry points, 370 | Code of the program, 4278 |
| --- | --- | ---: | ---: | ---: |
| `auxiliary_entry` | declared | 0 | 370 | 0 |
| `header_entry` | declared | 0 | 370 | 0 |
| `incomplete` | flow | 107 | 0 | 0 |
| `last_transition` | flow | 0 | 368 | 2 |
| `overtaken` | flow | 531 | 0 | 0 |
| `sealed` | memory | 640 | 370 | 4278 |
| `start_code` | code | 0 | 313 | 3 |
| `start_stack` | start | 0 | 370 | 50 |
| `trampoline` | flow | 320 | 2 | 49 |
| `writer_gone` | memory | 0 | 366 | 4278 |

| Without | Right | Inconclusive | Wrong |
| --- | ---: | ---: | ---: |
| nothing | 370 | 0 | 0 |
| declared: what the ELF header and `AT_ENTRY` say | 368 | 2 | 0 |
| start: the stack | 370 | 0 | 0 |
| memory | 370 | 0 | 0 |
| code | 370 | 0 | 0 |
| declared and start | 311 | 59 | 0 |

### The types that were reported

| UPX | Type | Samples | Deepest layer |
| --- | --- | ---: | ---: |
| 3.96 | III | 49 | 2 |
| 4.2.4 | III | 107 | 2 |
| 5.0.0 | II | 107 | 2 |
| 5.3.1 | III | 107 | 2 |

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
| after it is complete | as UPX leaves it | 80 | 80 | 0 | 0 |
| after it is complete | without header and `AT_ENTRY` | 80 | 50 | 30 | 0 |
| after it is complete | the same, written by two layers | 80 | 50 | 30 | 0 |
| after it is complete | without header, `AT_ENTRY` and `AT_PAGESZ` | 80 | 0 | 20 | 60 |
| All | | 640 | 484 | 96 | 60 |

| Lies | Samples | Right | Inconclusive | Wrong |
| --- | ---: | ---: | ---: | ---: |
| none | 40 | 34 | 6 | 0 |
| `AT_ENTRY` | 40 | 34 | 6 | 0 |
| code | 40 | 34 | 1 | 5 |
| header | 40 | 34 | 6 | 0 |
| stack | 40 | 34 | 1 | 5 |
| `AT_ENTRY`, code | 40 | 34 | 1 | 5 |
| `AT_ENTRY`, stack | 40 | 24 | 11 | 5 |
| header, `AT_ENTRY` | 40 | 34 | 6 | 0 |
| header, code | 40 | 34 | 1 | 5 |
| header, stack | 40 | 24 | 11 | 5 |
| stack, code | 40 | 34 | 1 | 5 |
| `AT_ENTRY`, stack, code | 40 | 24 | 11 | 5 |
| header, `AT_ENTRY`, code | 40 | 34 | 1 | 5 |
| header, `AT_ENTRY`, stack | 40 | 24 | 11 | 5 |
| header, stack, code | 40 | 24 | 11 | 5 |
| header, `AT_ENTRY`, stack, code | 40 | 24 | 11 | 5 |

<!-- generated by cargo xtask matrix --write-doc: end -->

### How to read the evidence

The first table counts the candidates of the static samples by what they are. The steps of the packer are the candidates before the OEP, and those after it are functions of the program that are executed for the first time.

* `start_stack` was never at a step of the packer. When the trampoline starts, the stack still has data of the stub, so it tells a trampoline from an OEP. This was not known before measuring it. It is still there at some candidates after the OEP, until the program touches the stack, and those have nothing else.
* `sealed` was at every candidate, so it tells nothing.
* `last_transition` is at the OEP of 368 samples. In the other two, the programs of UPX 5.0.0 and 5.3.1, it is at the next candidate: they begin with a jump, and the OEP looks like a trampoline. In 0.5.0 it was in the wrong place in 52. In 50 of those the program is in two layers, because the second stage of UPX 3.96 and 4.2.4 writes the addresses of its calls again, and execution goes from one layer to the other all the time. Those layers count as one now ([ADR 0027](adr/0027-what-was-seen-outweighs-what-the-sample-says.md)).
* `incomplete` and `overtaken` are at 638 of the 640 steps of the packer, and at no OEP.
* The best 64 candidates are kept. The programs in two layers have more, and the ones that are lost include the three steps of the packer. That is why the first column has 640 and not 790.
* `trampoline` is wrong twice, in two programs of UPX that begin with a jump. The other evidence outweighs it.

The second table decides again without some evidence, with the same rule and the same candidates. It is an estimate: `last_transition` looks at the stack too, and here it is the one of the whole run. So the engine was also run once without the strategies themselves, on the same 370 samples:

| Without | Right | Inconclusive | Wrong |
| --- | ---: | ---: | ---: |
| the stack and `AT_ENTRY` | 323 | 47 | 0 |
| those and the header | 262 | 108 | 0 |

In 0.5.0 the last row of the estimate, without the header, `AT_ENTRY` and the stack, had 52 wrong answers. Now taking evidence away costs answers, and gives none that is false.

### The results on a packer that is not UPX

[`toypack`](toypack.md) is the packer of this repository. It has up to three encrypted layers and a loader, and nothing in common with UPX. `upx -d` is not in its tables because there is nothing of UPX in these files, and a tool that reads the format of a packer has nothing to read. The four releases refused the three files that were tried.

**Without lies, the 132 combinations are right**, and they were with the engine of 0.5.0, before anything was changed: 11 programs, with one to three layers, with and without a decoy, and with each layer in the page of the previous one or in another. Two of the programs generate code of their own after they start.

**With lies**, a step of the packer says that it is the program. There are 16 combinations of four lies, told by two different steps, and the real program is left in four ways: with its header and `AT_ENTRY` in place, without them, without them and written by two layers, and without `AT_PAGESZ` too. That makes 128 ways to pack 5 programs:

| Engine | Right | Inconclusive | Wrong |
| --- | ---: | ---: | ---: |
| 0.5.0 | 274 | 77 | 289 |
| now | 484 | 96 | 60 |

The 60 have one thing in common. The program is complete in memory when the step that lies is executed, and nothing is left of what a Linux program has when it starts, not even a valid stack. Then what was seen is a jump from generated code to other code that was already there, which is what programs do all the time.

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
| `overtaken` | A program can cause it by jumping, later, to something that looks like a start | It takes away an answer and never gives one |

**What can still be forged**, and gives a wrong answer that is confirmed:

* a program that is complete, has no sign of a start, and is reached from a step that has them. Those are the 60;
* a step that only goes on to the real start, with the stack untouched and in 16 instructions or fewer, or without any jump. That address is a start that works, but it is not the original one;
* a program that was changed to jump, when it ends, to code that was generated then and that lies.

**What makes the answer inconclusive** is cheaper: two places that look like a start are enough. All the candidates are in the report, and `--oep` takes the one that the analyst chooses.

### Why dynamic programs and libraries are not unpacked

The stub of a dynamic program maps the program, and then opens its dynamic linker and jumps there. There is no dynamic linker in the emulator, so the stub gives up and exits with code 127. The original program is in memory at that moment, but execution never arrives at it, and the verdict is inconclusive. The report has the path that was looked for, in `missing_files`.

A library is not started by its entry point. The packed one unpacks itself from `DT_INIT`, which the dynamic linker calls. Run as a program it crashes, before generating anything or after the second stage.

Both need a dynamic linker in the emulator, and are left for a later version.

### How to repeat it

```sh
./dev.sh images stable samples
./dev.sh samples sh samples/build.sh
./dev.sh samples sh samples/upx.sh
./dev.sh sh -c 'TAILJUMP_KERNEL_DIFF=1 cargo run --release --locked -p xtask -- matrix'
```

It takes some minutes, and most of them are for the files of toypack. It fails if fewer samples are right, or more are wrong, than what is recorded in `xtask/src/matrix/mod.rs` and `own.rs`, and CI runs it. It executes the rebuilt programs, so it asks for the variable and refuses to run as root.

## The report in JSON

`--report FILE` and `--format json` write one object with the schema `tailjump.unpack/1`. Two analyses of one file with the same options give the same bytes, unless the time ended one of them.

| Field | Contents |
| --- | --- |
| `format`, `os`, `arch` | `elf64`, `linux` and `x86-64` |
| `verdict` | An object with `kind`: `confirmed`, `chosen`, `inconclusive` or `nothing_generated`. The first three have the `candidate` and its `address`, and `inconclusive` has the `reason` |
| `file` | `null`, or what was rebuilt: `size`, `entry`, `header` (`original` or `new`), `header_error` with the reason for a new one, and a `warning`. The contents are only in the file of `-o` |
| `no_file` | Why there is no file, or `null` |
| `packer_type` | From `I` to `VI`, or `null` |
| `candidates` | A list with `id`, `address`, `standing`, `score`, `evidence`, `layer`, `from_layer`, `branch`, `instructions` executed before it, `writer`, `returned` and `trampoline`. Each piece of evidence has `name`, `group`, `weight` and `meaning` |
| `dropped_candidates` | How many are not in the list. It has the best 64 |
| `layers` | For each one, the bytes `written` and `executed`, its `frames`, and its `regions` in memory at the end |
| `transitions` | `from`, `to`, how many times, and where the `first` one arrived |
| `outcome`, `instructions`, `unknown_system_calls`, `missing_files`, `trace`, `coverage` | As in [the report of `run`](running.md#the-report-in-json). `outcome` has one more `kind`, `settled`, when nothing new happened for a long time, and its `limit` can be `tracking`, `layers` or `candidates` too |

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

| File | Instructions | `tailjump run` | `tailjump unpack` | Less |
| --- | ---: | ---: | ---: | ---: |
| `upx-5.3.1` | 54,110,780 | 18.0 | 15.0 | 16% |
| `upx-3.96` | 146,065,710 | 18.8 | 16.3 | 13% |
| `table-static.upx-5.3.1-lzma` | 11,438,616 | 20.8 | 17.5 | 16% |

The machine had other work. A run before this one, on a quieter machine and before there were traces, lost between 8% and 12%.

**The aim was 20 million with the engine, and it is not met.** The slowest group of samples in the matrix is at about 15 million. The programs of UPX itself take from two to eight seconds, and most samples less than half a second.

What was looked at to find where the time goes:

* More than 99.9% of the instructions of these three files take a short way through the tracker: code of the image, or code that was already executed in this layer. The slow way does not matter.
* One instruction in 12 to 17 writes. More than 99.8% of the writes find their page in the table of the recent ones.
* The release 0.4.0, measured again on the same day, lost between 25% and 31% on these files. Nothing was changed in the engine since then. The processor and the system calls that it runs on were, and the compiler gives other code. Why that is so much faster was not looked at, so it can be lost again.
* Without snapshots, `upx-5.3.1` takes the same time. The other two were not tried.

So the cost is spread: between 5 and 11 nanoseconds in each instruction, and 20 in 0.4.0, to tell the tracker about it and to look at one or two bytes. Two changes were made here, and each one took away between 5% and 8%: eight bytes of the shadow are compared at once, and the machine no longer copies each event to remember it. Following blocks and not instructions would do more, and is left for later.

`crates/tailjump/examples/run_speed.rs` measures small programs with each kind of hook. There the engine costs between 8% and 19%: the two stubs that it has are short, and are cut at their first system call. Those numbers were too good for real files.

## How it fails

* **A program that is unpacked in pieces while it runs** (types V and VI). There is no moment in which all of it is in memory. The dump has what was there when it started, or when the last piece did.
* **A last layer that works for a long time.** If it executes more than 50 million instructions without a call into new code and without returning to older code, it looks like the program. Only the evidence about how a program starts says otherwise.
* **A program that jumps to code that it wrote, and never comes back.** It is what a packer does, so its true entry point gets `incomplete`, and the verdict is inconclusive. If it calls that code, as a just-in-time compiler does, nothing changes.
* **Calls back to the packer.** If the program calls code of layer 0 after it starts, as when imports are resolved late, the candidate loses `last_transition`.
* **Short programs that begin with a jump.** An OEP that jumps at once to a function that is new looks like a trampoline. The evidence about ELF outweighs it.
* **A trampoline that is not a candidate.** One in the layer of the program that is reached with a direct and near jump is not told apart from it. It is still erased if it led to the program.
* **A sample that knows the evidence.** Each signal can be imitated, and [the table above](#who-can-forge-each-signal) says how. Most lies end in an inconclusive verdict. A program without any sign of a start, after a step that has them, gives a wrong answer that is confirmed.
* **Two candidates with the same score.** The verdict is inconclusive, and both are in the report.
* **What was never in memory** is not in the file: the section table, the symbols, and the parts of the file that are not in a `PT_LOAD`.
* **Dynamic programs and libraries**, as [above](#why-dynamic-programs-and-libraries-are-not-unpacked).
* **Other packers.** Only UPX and the packer and the programs of this repository were tried.
