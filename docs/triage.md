# Packing triage

`tailjump info` says whether a file looks packed: `packed`, `inconclusive` or `not_packed`, with the signs it found. This document says what the answer is based on, what was measured, and how it fails.

It is a heuristic. It reads the headers and the bytes of the file and executes nothing. `packed` does not prove that a program is packed, and `not_packed` does not mean that it is not, or that it is harmless.

## The rule

A program that unpacks itself needs compressed data next to the code that unpacks it, and a place in memory to unpack to. Each one leaves a sign:

| Sign | Reported when |
| --- | --- |
| `compressed_code` | The bytes of the executable segments have a run of at least 1024 bytes in which every window of 512 bytes, one every 64, has 7.0 bits of entropy per byte or more |
| `reserved_memory` | A loadable segment has at least 4096 bytes of memory without contents, and either has no bytes in the file or shares some of them with another segment |
| `address_gap` | Between two loadable segments there is a hole of at least twice the alignment and 4096 bytes more |

The last two are two forms of the same thing, the place to unpack to. UPX reserves a segment in programs, and in libraries it leaves the hole where the code was.

* `packed`: there is compressed code, and at least one of the other two.
* `inconclusive`: there is only one of the two things.
* `not_packed`: there is neither.

There are three answers because one thing alone is found in ordinary programs, and is also what remains of a packed file after an easy edit. Calling it packed would be false for the first, and calling it not packed would let the second go.

**The marks of a packer do not take part.** `UPX!`, `$Info` and `$Id` are bytes that nobody reads while the program runs. They are reported as an attribution, apart from the answer: the packer, and the version if the file says it. UPX writes 4.2.4 as `4.24`, and the report repeats that. Anybody can erase, change or add these marks.

## What was measured

`samples/build.sh` builds the samples, and every one that is kept runs and prints what it should. The tables come from this command:

```sh
./dev.sh cargo run --release --locked -p tailjump --example triage_table
```

The groups are:

* **packed**: programs and a library, packed by UPX 3.96, 4.2.4, 5.0.0 and 5.3.1 with the default method, `--best`, `--lzma`, `--nrv2b`, `--nrv2d` and `--nrv2e`, and the four programs of UPX, which their authors distribute packed.
* **restubbed**: programs packed by UPX 5.3.1 with [a change in its source](unpacking.md#what-was-changed-in-upx).
* **tampered**: packed files with an edit that hides UPX: the first, the last or every `UPX!` erased, the sizes in `p_info` set to zero or to noise, the last 36 bytes set to zero, 8 KiB appended, the `$Info` and `$Id` strings blanked, a section table declared, or 64 KiB of zeros added to the segment of the code. Also most of them together.
* **evasive**: packed files whose reserved segment was given contents of its own.
* **plain**: programs that are not packed, among them static, dynamic and position-independent ones, in C, Rust and Go, a library, one with a 4 MiB `.bss`, one with 64 KiB of noise in its constants and one with a segment that is writable and executable. Each one also stripped, and with its section table destroyed.
* **lookalike**: programs that are not packed and have one of the two things: noise in the segment of the code, or a `.bss` without any initialized data. UPX itself after `upx -d` is here too, because it carries the compressed code of its stubs.
* **mistaken**: a program that is not packed and has both, built to show the limit.

### Answers

| Group | files | `packed` | `inconclusive` | `not_packed` |
| --- | ---: | ---: | ---: | ---: |
| packed, UPX 3.96 | 35 | 35 | 0 | 0 |
| packed, UPX 4.2.4 | 81 | 81 | 0 | 0 |
| packed, UPX 5.0.0 | 81 | 81 | 0 | 0 |
| packed, UPX 5.3.1 | 84 | 84 | 0 | 0 |
| restubbed | 70 | 70 | 0 | 0 |
| tampered | 204 | 204 | 0 | 0 |
| evasive | 34 | 0 | 34 | 0 |
| plain | 72 | 0 | 0 | 72 |
| lookalike | 16 | 0 | 16 | 0 |
| mistaken | 3 | 3 | 0 | 0 |

### Signs, and candidates that were not used

| Group | `compressed_code` | `reserved_memory` | `address_gap` | `no_section_table` | `high_entropy` | `upx_magic` | `entry_in_last_segment` | `writable_and_executable` | memory over twice the contents |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| packed, UPX 3.96 | 35/35 | 35/35 | 0/35 | 35/35 | 35/35 | 35/35 | 0/35 | 0/35 | 30/35 |
| packed, UPX 4.2.4 | 81/81 | 77/81 | 4/81 | 81/81 | 66/81 | 81/81 | 77/81 | 0/81 | 72/81 |
| packed, UPX 5.0.0 | 81/81 | 77/81 | 4/81 | 81/81 | 60/81 | 81/81 | 77/81 | 0/81 | 72/81 |
| packed, UPX 5.3.1 | 84/84 | 79/84 | 5/84 | 84/84 | 69/84 | 84/84 | 79/84 | 0/84 | 74/84 |
| restubbed | 70/70 | 70/70 | 0/70 | 70/70 | 54/70 | 42/70 | 70/70 | 0/70 | 70/70 |
| tampered | 204/204 | 204/204 | 0/204 | 153/204 | 146/204 | 153/204 | 180/204 | 0/204 | 147/204 |
| evasive | 34/34 | 0/34 | 0/34 | 17/34 | 22/34 | 17/34 | 30/34 | 0/34 | 17/34 |
| plain | 0/72 | 0/72 | 0/72 | 24/72 | 9/72 | 0/72 | 0/72 | 3/72 | 6/72 |
| lookalike | 13/16 | 3/16 | 0/16 | 5/16 | 12/16 | 1/16 | 0/16 | 0/16 | 9/16 |
| mistaken | 3/3 | 3/3 | 0/3 | 1/3 | 3/3 | 0/3 | 0/3 | 0/3 | 3/3 |

### Ranges

| Group | longest compressed run (bytes) | highest window entropy | reserved memory (bytes) | address gap (bytes) | highest segment entropy | memory / contents | bytes outside segments |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| packed, UPX 3.96 | 1536 – 474624 | 7.41 – 7.73 | 8260 – 3694360 | 0 – 0 | 7.63 – 8.00 | 1.84 – 30.16 | 428 – 709619 |
| packed, UPX 4.2.4 | 1792 – 474624 | 7.46 – 7.73 | 0 – 4270096 | 0 – 18369 | 6.73 – 8.00 | 1.01 – 339.29 | 0 – 709619 |
| packed, UPX 5.0.0 | 2240 – 474752 | 7.43 – 7.72 | 0 – 4423096 | 0 – 17944 | 6.73 – 8.00 | 1.01 – 328.51 | 0 – 709616 |
| packed, UPX 5.3.1 | 2368 – 491008 | 7.46 – 7.72 | 0 – 4652472 | 0 – 17723 | 6.79 – 8.00 | 1.01 – 320.92 | 0 – 710178 |
| restubbed | 2752 – 494976 | 7.45 – 7.72 | 12400 – 1521896 | 0 – 0 | 6.77 – 8.00 | 2.17 – 43.00 | 2088 – 711510 |
| tampered | 2048 – 35648 | 7.43 – 7.68 | 4116 – 432112 | 0 – 0 | 1.39 – 7.91 | 1.06 – 30.08 | 0 – 54447 |
| evasive | 2048 – 35584 | 7.43 – 7.60 | 0 – 0 | 0 – 0 | 5.80 – 7.81 | 1.05 – 23.82 | 0 – 0 |
| plain | 0 – 0 | 0.00 – 6.43 | 0 – 0 | 0 – 0 | 3.78 – 8.00 | 1.00 – 705.04 | 284 – 741217 |
| lookalike | 0 – 65856 | 0.00 – 7.85 | 0 – 1048580 | 0 – 0 | 3.78 – 7.98 | 1.01 – 2897.63 | 356 – 68504 |
| mistaken | 65536 – 65536 | 7.69 – 7.69 | 1048580 – 1048580 | 0 – 0 | 8 – 8 | 16.91 – 16.91 | 356 – 780 |

The entropy of a window is that of the executable segments, and 0 stands for segments that are shorter than a window.

### Why the other candidates were not used

* **Entropy of whole segments** (`high_entropy`, from 7.2). It misses small packed programs, where the packed data is mixed with the code of the stub, and it finds noise in the constants of a program that is not packed.
* **No section table.** Every output of UPX lacks it, and so does a plain program after an edit of 14 bytes. Declaring one in a packed file is as easy.
* **Entry point in the last segment.** It does not happen with UPX 3.96 or in libraries.
* **Much more memory than contents.** Any program with a large `.bss` has it, and small packed programs do not. What tells them apart is who owns the bytes of the file, which is what `reserved_memory` looks at.
* **Bytes outside every segment.** Symbols and debug information are there in ordinary programs, so the ranges overlap.
* **Writable and executable segments.** No UPX release here declares one: the stubs change the permissions while they run.
* **The marks of UPX.** They separate the untouched files perfectly and fail with the first edit, or with a UPX compiled without them.

They stay in the list of indicators, where they were, because they help an analyst. They do not change the answer.

## Outside the sample set

These checks were done once, on 2026-12-25, and only the first is repeated in CI:

* **Installed programs.** `samples/e2e.sh` also describes the programs of the development image, and fails if one is `packed`. Of 312, none was and two were `inconclusive`: `cargo-nextest` and `cargo-llvm-cov`, which carry compressed data next to their code. With the libraries of the image there were 860 files, none `packed` and four `inconclusive`.
* **Other programs packed.** The programs and libraries of the samples image, up to 3 MB, were packed with the four releases and six methods. They were not executed, and some are the same program under several names. Of 1709 files, the 1074 programs were all `packed`. Of the 635 libraries, 552 were `packed` and 83 `inconclusive`: they come from five small libraries, where the hole is not larger than what a linker leaves.

## What this does not prove

The samples are the author's own programs and one packer. The limits were chosen after looking at them, so a perfect result on them was to be expected. It says nothing about the error rate on malware or on other packers, and none of them was tested.

Known false positives:

* A program with noise next to its code, no initialized variables and a `.bss` of a page or more has the structure of a packed one, and is reported as `packed`. The samples `blob-bss-asm` are like this. Assembly programs with embedded data can be too. Only running it tells the difference.

Known false negatives, by design:

* A packer that writes its output to the heap or to an anonymous mapping, without reserving a segment, leaves only `compressed_code`: `inconclusive`.
* One that also keeps its data in a segment that is not executable, or encodes it so that its entropy is that of code or text, leaves nothing: `not_packed`.

A detail about small programs: the NRV methods of UPX do not code the literals, so a small packed program does not reach 7.0 bits everywhere, and the run that is found can be the compressed part of the UPX loader. That is still compressed data next to code.

## How to evade it

| Sign | What an attacker does | Cost | What is reported then |
| --- | --- | --- | --- |
| `reserved_memory` | Gives the reserved segment a page of its own: append 4 KiB and change `p_offset` and `p_filesz` | One edit. It is the group **evasive**, and all of its files run | `inconclusive` |
| `address_gap` | Declares a large `p_align`, or fills the hole with a segment | An edit of the headers. Not tested | `inconclusive` |
| `compressed_code` | Adds low-entropy bytes around the data | One edit, and it does not work: the run is as long as before. It is the edit `dilute` | `packed` |
| `compressed_code` | Moves the data to a segment that is not executable, or encodes it with low entropy, for example in base64 | A change in the stub, so another packer | `inconclusive` |
| Attribution | Erases the marks | One edit | The same answer, without the name of the packer |

An attacker can also do the opposite, and make a plain program look packed, to waste the time of an analyst.
