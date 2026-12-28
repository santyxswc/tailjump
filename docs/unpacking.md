# How a program is unpacked

This page says how `tailjump unpack` finds the start of the original program, what it unpacks, and how it fails. [`design.md`](design.md) explains why it works this way. The original entry point is called OEP.

```sh
tailjump unpack packed-program -o original
```

**In short:** the 370 static samples of UPX 3.96, 4.2.4, 5.0.0 and 5.3.1 are unpacked with the right OEP and the same segments as the original, also the 196 that were edited after packing. `upx -d` unpacks 41 of those 196. The 72 dynamic programs and the 13 libraries are not unpacked, and none of them gets a wrong answer that is confirmed. All of this is one packer, and programs that were written or chosen for these tests. It says nothing about other packers.

## The method

1. **Run and take note of what is written.** Each byte that is written gets a layer: the one of the code that wrote it, plus one. The image of the file is layer 0.
2. **Stop at each arrival at new code.** An arrival at written code that was not executed yet is a candidate if it comes from another layer, is an indirect branch or is a jump of 4096 bytes or more.
3. **Look at the program at that moment**, before the first instruction, and keep a snapshot if the candidate is one of the best so far.
4. **Go on** until the program ends, or until 50 million instructions pass without a candidate or a return to older code.
5. **Decide** with all the evidence, and go back to the snapshot of the best one.
6. **Dump** the memory and make an ELF file, if the best one is confirmed or the analyst chose it.

The program goes on after the OEP only to collect evidence. The answer does not need it to work, although it usually does: 367 of the 370 samples run to their end. The other three are programs of UPX, which stop at a floating-point number. Until 0.4.0 the emulator lacked what a C library needs, 217 failed a few hundred instructions after the OEP, and the answers were the same.

## The evidence

| Signal | Group | Weight | Found when |
| --- | --- | --- | --- |
| `header_entry` | declared | 3 | An ELF header in memory says that the program starts there |
| `auxiliary_entry` | declared | 3 | `AT_ENTRY` has the address, and the analysis did not start there |
| `start_stack` | start | 2 | RSP points to the arguments, the environment and the auxiliary vector |
| `last_transition` | flow | 2 | It is the last time that execution enters a layer, and nothing older is executed after it |
| `start_code` | code | 1 | The code starts as `_start` does |
| `sealed` | memory | 0 | The code cannot be written where it is executed |
| `writer_gone` | memory | 1 | The code that wrote it is not in memory any more |
| `trampoline` | flow | −2 | It jumps to the next candidate after 16 instructions or fewer, and is not executed again |

The verdict is `Confirmed` if the best candidate has evidence for it of two groups, no other has the same score, and its snapshot is there. Otherwise it is `Inconclusive` with the reason, or `NothingGenerated`.

The weights were chosen before trying the engine on any real packer. The samples of UPX changed one. `sealed` had a weight of 1, and with `last_transition` it was enough for a verdict. In the 48 dynamic samples of UPX 5 the stub looks for the dynamic linker, does not find it and exits. Its second stage was then protected code in the last layer, and it was confirmed as if it were the program. Now `sealed` is in the report and counts nothing. No sample that was right depended on it. The rest of the weights are as they were, and [below](#what-the-evidence-is-worth) is what each signal is worth.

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

| Signal | Group | Steps of the packer, 640 | Entry points, 370 | Code of the program, 4207 |
| --- | --- | ---: | ---: | ---: |
| `auxiliary_entry` | declared | 0 | 370 | 0 |
| `header_entry` | declared | 0 | 370 | 0 |
| `last_transition` | flow | 0 | 318 | 51 |
| `sealed` | memory | 640 | 370 | 4207 |
| `start_code` | code | 0 | 313 | 0 |
| `start_stack` | start | 0 | 370 | 50 |
| `trampoline` | flow | 320 | 2 | 49 |
| `writer_gone` | memory | 0 | 366 | 4207 |

| Without | Right | Inconclusive | Wrong |
| --- | ---: | ---: | ---: |
| nothing | 370 | 0 | 0 |
| declared: what the ELF header and `AT_ENTRY` say | 364 | 4 | 2 |
| start: the stack | 370 | 0 | 0 |
| memory | 370 | 0 | 0 |
| code | 370 | 0 | 0 |
| declared and start | 319 | 0 | 51 |

### The types that were reported

| UPX | Type | Samples | Deepest layer |
| --- | --- | ---: | ---: |
| 3.96 | III | 49 | 2 |
| 4.2.4 | III | 107 | 2 |
| 5.0.0 | II | 107 | 2 |
| 5.3.1 | III | 107 | 2 |

<!-- generated by cargo xtask matrix --write-doc: end -->

### How to read the evidence

The first table counts the candidates of the static samples by what they are. The steps of the packer are the candidates before the OEP, and those after it are functions of the program that are executed for the first time.

* `start_stack` was never at a step of the packer. When the trampoline starts, the stack still has data of the stub, so it tells a trampoline from an OEP. This was not known before measuring it. It is still there at some candidates after the OEP, until the program touches the stack, and those have nothing else.
* `sealed` was at every candidate, so it tells nothing.
* `last_transition` is at the OEP of 318 samples. In 51 of the others it is at a later candidate, which is a function of the program, and one has it nowhere.
    * In 49 of those 51, and in the one that has it nowhere, the program itself is in two layers. They are the `table` samples and the programs of UPX, of 3.96 and 4.2.4. The first stage decompresses the code, and the second one corrects the addresses of its calls, which it writes again. So the program goes from one layer to the other each time that it executes a corrected call, 106 times in `table`. The last of those times is the last transition.
    * The other two are the programs of UPX 5.0.0 and 5.3.1, which begin with a jump. The OEP looks like a trampoline, and the next candidate takes the signal.
* The best 64 candidates are kept. Those 50 programs in two layers have more, and the ones that are lost include the three steps of the packer. That is why the first column has 640 and not 790.
* `trampoline` is wrong twice, in two programs of UPX that begin with a jump. The other evidence outweighs it.

The second table decides again without some evidence, with the same rule and the same candidates. `AT_ENTRY` and the ELF header are what a packer can lie about most easily. Without them, two samples are wrong, the ones of UPX that begin with a jump. Without the stack too, 51 are, the same in which `last_transition` is somewhere else: a function of the program gets 3 points, from two groups, and the OEP less. So `last_transition` is only good evidence for a program that is in one layer, and against a packer that lies about `AT_ENTRY`, the header and the stack the verdict can be wrong and confirmed. When the programs stopped shortly after the OEP this could not be seen. The weights are as they were: with all the evidence, no answer changed. It is only an estimate, because the snapshots of the run could have been others.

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

It takes about two minutes. It fails if fewer samples are right than what is recorded in `xtask/src/matrix/mod.rs`, and CI runs it. It executes the rebuilt programs, so it asks for the variable and refuses to run as root.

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
./dev.sh samples samples/build.sh
./dev.sh cargo test --locked -p tailjump-unpack-elf --test suite samples -- --ignored
```

## Speed

Whole files, in millions of instructions per second of processor time on the machine of the author, the best of five runs:

| File | Instructions | `tailjump run` | `tailjump unpack` | Less |
| --- | ---: | ---: | ---: | ---: |
| `upx-5.3.1` | 44,706,588 | 19.3 | 17.6 | 8% |
| `upx-3.96` | 146,065,710 | 19.8 | 17.9 | 9% |
| `table-static.upx-5.3.1-lzma` | 11,438,616 | 21.7 | 19.0 | 12% |

**The aim was 20 million with the engine, and it is not met.** The slowest group of samples in the matrix is at about 15 million. The programs of UPX itself take from two to eight seconds, and most samples less than half a second.

What was looked at to find where the time goes:

* More than 99.9% of the instructions of these three files take a short way through the tracker: code of the image, or code that was already executed in this layer. The slow way does not matter.
* One instruction in 12 to 17 writes. More than 99.8% of the writes find their page in the table of the recent ones.
* The release 0.4.0, measured again on the same day, lost between 25% and 31% on these files. Nothing was changed in the engine since then. The processor and the system calls that it runs on were, and the compiler gives other code. Why that is so much faster was not looked at, so it can be lost again.
* Without snapshots, `upx-5.3.1` takes the same time. The other two were not tried.

So the cost is spread: about 5 nanoseconds in each instruction, and 20 in 0.4.0, to tell the tracker about it and to look at one or two bytes. Two changes were made here, and each one took away between 5% and 8%: eight bytes of the shadow are compared at once, and the machine no longer copies each event to remember it. Following blocks and not instructions would do more, and is left for later.

`crates/tailjump/examples/run_speed.rs` measures small programs with each kind of hook. There the engine costs between 8% and 19%: the two stubs that it has are short, and are cut at their first system call. Those numbers were too good for real files.

## How it fails

* **A program that is unpacked in pieces while it runs** (types V and VI). There is no moment in which all of it is in memory. The dump has what was there when it started, or when the last piece did.
* **A last layer that works for a long time.** If it executes more than 50 million instructions without a call into new code and without returning to older code, it looks like the program. Only the evidence about how a program starts says otherwise.
* **A program in two layers.** If the packer writes a part of the program again, such as the addresses of its calls, execution goes from one layer to the other all the time, and `last_transition` is at a function and not at the OEP. The other evidence outweighs it in all the samples, and [it would not without it](#how-to-read-the-evidence).
* **Calls back to the packer.** If the program calls code of layer 0 after it starts, as when imports are resolved late, the candidate loses `last_transition`.
* **Short programs that begin with a jump.** An OEP that jumps at once to a function that is new looks like a trampoline. The evidence about ELF outweighs it.
* **A trampoline that is not a candidate.** One in the layer of the program that is reached with a direct and near jump is not told apart from it. It is still erased if it led to the program.
* **A sample that knows the evidence.** Each signal can be imitated: a false ELF header, a stack with the right shape. Imitating several of them at a false address gives a wrong answer that is confirmed. The report has all the candidates for this reason.
* **Two candidates with the same score.** The verdict is inconclusive, and both are in the report.
* **What was never in memory** is not in the file: the section table, the symbols, and the parts of the file that are not in a `PT_LOAD`.
* **Dynamic programs and libraries**, as [above](#why-dynamic-programs-and-libraries-are-not-unpacked).
* **Other packers.** Only UPX and the programs of this repository were tried.
