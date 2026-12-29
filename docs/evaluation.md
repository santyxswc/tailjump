# tailjump next to other tools

What tailjump does with packed programs, what other tools do with the same ones, and what a scanner finds before and after. All of it is repeated with one command, and the numbers are of the last time that it was run.

**In short:**

* On 576 programs packed by UPX, tailjump gives the program back in all of them. upx-unpacker, which reads the format of UPX, does in 529, and **gives the original file byte by byte**, which tailjump never does. `upx -d` does in 339.
* The 13 shared libraries are unpacked by tailjump, by `upx -d` and by upx-unpacker. They are one small library, packed in 13 ways.
* On 132 programs of a packer that is not UPX, the tools that know UPX have nothing to read. An emulator does not need to know the packer: tailjump unpacks all of them, and a script on top of Qiling does too, if somebody tells it where the program starts.
* The programs are ours, and most of them were made to look for the limits of tools like this one. [What that means](#what-can-be-wrong-with-this) is below.

## The tools

| Tool | Version | License | What it is for |
| --- | --- | --- | --- |
| tailjump | this commit | Apache-2.0 | It runs the program in an emulator, finds where the hidden one starts and writes it. It does not know any packer |
| [`upx -d`](https://upx.github.io) | 3.96, 4.2.4, 5.0.0 and 5.3.1, always the one that packed the file | GPL-2.0-or-later | It undoes what it did. It refuses a file that is not as it left it |
| [upx-recovery-tool](https://github.com/NozomiNetworks/upx-recovery-tool) | commit `61d85db`, of December 2022 | BSD-3-Clause | It repairs the headers that malware breaks in files packed by UPX, so that `upx -d` takes them |
| [upx-unpacker](https://github.com/y637F9QQ2x/upx-unpacker) | commit `756486f`, of December 2026 | GPL-2.0-or-later | A plugin of Binary Ninja that reads the format of UPX by itself, also with broken headers. Its core works without Binary Ninja |
| [Qiling](https://github.com/qilingframework/qiling) | 1.4.11, commit `86c927c` | GPL-2.0-or-later | A framework to emulate programs of many systems and processors, and to write tools with it. **Unpacking is not its purpose**, and it has no function for that |

The address and the SHA-256 of each one are in [`builder/tools.lock`](../builder/tools.lock), and those of the packages of Python in [`builder/compare/requirements.txt`](../builder/compare/requirements.txt). Nothing of them is in what this repository publishes.

A tool with the name `uupx` was looked for too, in GitHub, GitLab, PyPI, crates.io, npm and the packages of Arch Linux, and was not found in December 2026.

## The method

Each tool gets the same files, with a new directory each time and without network:

* **The 589 samples of [the matrix](unpacking.md)**: 576 programs and 13 libraries, packed by four releases of UPX and by five changed versions of it. 238 of the programs were edited after packing.
* **132 programs packed by [`toypack`](toypack.md)**, the packer of this repository, without lies about where the program starts.

**One judge looks at every file that comes out**, and it does not know which tool made it. A file is *right in everything* if it starts where the original starts, has the same segments with the same contents, and does the same when it is executed on this processor. That is less than being the same file: the table of sections and what is after the segments are not looked at, because they are never in memory. A library starts where its `DT_INIT` says, and to execute it is to load it with the linker of musl and call its function.

How each one is called:

* **tailjump**: `tailjump unpack -o OUTPUT SAMPLE`, with its confinement and the options that it has by default.
* **`upx -d`**: the release that packed the file. Who has a sample does not always know which one that is.
* **upx-recovery-tool**: first the tool, then `upx -d` with what it wrote, or with the sample if it had nothing to repair. If it does not recognize the stub, it is called again with `-a`, as its help says. It was written before UPX 5, and needs that for its stubs.
* **upx-unpacker**: the function that its command calls.
* **Qiling**: a script, [`samples/compare/qiling_dump.py`](../samples/compare/qiling_dump.py), with what its documentation has. A hook stops the program where the original starts, the ELF header is searched for in the memory, and each segment is read. **The script is told where the original starts**, and finding that is the difficult part of unpacking. So its row says whether Qiling gets there with the memory right, and not that it finds it.

**Qiling has two rows.** The first one is Qiling as it is. It lacks three things of Linux that the stubs of UPX use: the system call `memfd_create`, which those of UPX 5 make first; what is after the end of a file in its last page, when the file is mapped again; and `AT_BASE` in the auxiliary vector of a static program, where the stub writes for a dynamic one. The second row has them, written in the script with the interface that Qiling has for that. Somebody who works with it would do the same. The project is active, and it can have them tomorrow.

## The results

<!-- generated by cargo xtask compare --write-doc: begin -->

### Right in everything

| Packed programs | Samples | tailjump | `upx -d` | upx-recovery-tool | upx-unpacker | Qiling | Qiling, completed |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| static, as UPX made them | 174 | 174 | 174 | 164 | 174 | 72 | 174 |
| static, edited afterwards | 196 | 196 | 41 | 54 | 184 | 80 | 192 |
| static, other compilers | 48 | 48 | 48 | 28 | 48 | 24 | 48 |
| packed with another stub | 70 | 70 | 21 | 21 | 35 | 0 | 70 |
| dynamic, as UPX made them | 46 | 46 | 46 | 38 | 46 | 2 | 46 |
| dynamic, edited afterwards | 42 | 42 | 9 | 9 | 42 | 0 | 42 |
| libraries | 13 | 13 | 13 | 0 | 13 | 0 | 0 |
| packed by toypack | 132 | 132 | 0 | 0 | 0 | 132 | 132 |
| All | 721 | 721 | 352 | 314 | 542 | 310 | 704 |

### What each tool gives

| Tool | Samples | A file | Entry point | Segments | Runs | Right in everything | Milliseconds |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| tailjump | 721 | 721 | 721 | 721 | 721 | 721 | 37 |
| `upx -d` | 721 | 352 | 352 | 352 | 352 | 352 | 16 |
| upx-recovery-tool | 721 | 314 | 314 | 314 | 314 | 314 | 405 |
| upx-unpacker | 721 | 542 | 542 | 542 | 542 | 542 | 182 |
| Qiling | 721 | 310 | 310 | 310 | 310 | 310 | 529 |
| Qiling, completed | 721 | 704 | 704 | 704 | 704 | 704 | 556 |

### Run to the end in Qiling, with the result of the original

| Packed programs | Samples | Qiling | Qiling, completed |
| --- | ---: | ---: | ---: |
| static, as UPX made them | 174 | 72 | 174 |
| static, edited afterwards | 196 | 80 | 192 |
| static, other compilers | 48 | 12 | 24 |
| packed with another stub | 70 | 0 | 60 |
| dynamic, as UPX made them | 46 | 0 | 36 |
| dynamic, edited afterwards | 42 | 0 | 42 |
| packed by toypack | 132 | 132 | 132 |
| All | 708 | 296 | 660 |

### Why not

| Tool | What happened | Samples | For example |
| --- | --- | ---: | --- |
| `upx -d` | NotPackedException: not packed by UPX | 144 | `hello-static.upx-5.3.1+marks` |
| `upx -d` | CantUnpackException: e_phnum must be >= N | 132 | `hello-asm.toypack-1` |
| `upx -d` | CantUnpackException: p_info corrupted | 37 | `hello-asm.upx-4.2.4.sizes-zero` |
| `upx -d` | CantUnpackException: l_info corrupted | 17 | `hello-asm.upx-4.2.4.mark-first` |
| `upx -d` | CantUnpackException: unknown format N | 15 | `hello-asm.upx-4.2.4.tail-zero` |
| `upx -d` | CantUnpackException: ElfXX_Ehdr corrupted | 14 | `hello-static.upx-5.3.1+xor` |
| `upx -d` | other reasons | 10 | |
| upx-recovery-tool | repaired; CantUnpackException: e_phnum must be >= N | 132 | `hello-asm.toypack-1` |
| upx-recovery-tool | repaired; NotPackedException: not packed by UPX | 60 | `hello-static.upx-5.3.1+marks` |
| upx-recovery-tool | repaired; CantUnpackException: unknown format N | 30 | `hello-asm.upx-4.2.4.mark-last` |
| upx-recovery-tool | nothing to repair; NotPackedException: not packed by UPX | 28 | `hello-asm.upx-4.2.4.mark-all` |
| upx-recovery-tool | repaired; Exception: checksum error | 23 | `library.upx-4.2.4` |
| upx-recovery-tool | repaired; CantUnpackException: bad PT_LOAD phdr[0] | 22 | `hello-glibc-static-pie.upx-5.0.0` |
| upx-recovery-tool | other reasons | 112 | |
| upx-unpacker | NotPackedError: no UPX structures were found | 132 | `hello-asm.toypack-1` |
| upx-unpacker | NotPackedError: no p_info  b_info chain was found | 14 | `hello-static.upx-5.3.1+all` |
| upx-unpacker | ParseError: missing ELF magic | 14 | `hello-static.upx-5.3.1+xor` |
| upx-unpacker | DecompressionError: unexpected end-of-blocks marker at N | 8 | `hello-asm.upx-4.2.4.all-and-contents` |
| upx-unpacker | DecompressionError: match offset N points before the start of the output (N bytes) | 4 | `hello-static.upx-5.3.1+constants` |
| upx-unpacker | DecompressionError: the compressed data between and after the segments was not found | 4 | `hello-asm.upx-4.2.4.sizes-zero` |
| upx-unpacker | other reasons | 3 | |
| Qiling | it never got to the start of the program | 394 | `upx-5.0.0` |
| Qiling | not run: a library is not a program | 13 | `library.upx-4.2.4` |
| Qiling | its loader refuses segments that overlap | 4 | `table-static.upx-3.96.dilute` |
| Qiling, completed | not run: a library is not a program | 13 | `library.upx-4.2.4` |
| Qiling, completed | its loader refuses segments that overlap | 4 | `table-static.upx-3.96.dilute` |
| Qiling, to the end | code N; [!]  N: syscall ql_syscall_memfd_create number = N not implemented | 366 | `upx-5.0.0` |
| Qiling, to the end | code N | 28 | `hello-dynamic.upx-4.2.4` |
| Qiling, to the end | code N; [!]  N: syscall ql_syscall_tgkill number = N not implemented | 10 | `hello-rust-static.upx-3.96` |
| Qiling, to the end | code N; asm_amd64.s:340 N fp=N sp=N pc=N | 4 | `hello-go-static.upx-3.96` |
| Qiling, to the end | its loader refuses segments that overlap | 4 | `table-static.upx-3.96.dilute` |
| Qiling, completed, to the end | code N; [!]  N: syscall ql_syscall_tgkill number = N not implemented | 24 | `hello-rust-static.upx-3.96` |
| Qiling, completed, to the end | code N; asm_amd64.s:340 N fp=N sp=N pc=N | 20 | `hello-go-static.upx-3.96` |
| Qiling, completed, to the end | its loader refuses segments that overlap | 4 | `table-static.upx-3.96.dilute` |

### The same rules before and after

| Sample | Rule | Original | Packed | Unpacked |
| --- | --- | --- | --- | --- |
| `table-static.upx-3.96` | `packed_by_upx` | no | yes | no |
| `table-static.upx-3.96` | `table_loop` | yes | no | yes |
| `table-static.upx-3.96` | `table_message` | yes | no | yes |
| `table-static.upx-4.2.4` | `packed_by_upx` | no | yes | no |
| `table-static.upx-4.2.4` | `table_loop` | yes | no | yes |
| `table-static.upx-4.2.4` | `table_message` | yes | no | yes |
| `table-static.upx-5.0.0` | `packed_by_upx` | no | yes | no |
| `table-static.upx-5.0.0` | `table_loop` | yes | no | yes |
| `table-static.upx-5.0.0` | `table_message` | yes | no | yes |
| `table-static.upx-5.3.1` | `packed_by_upx` | no | yes | no |
| `table-static.upx-5.3.1` | `table_loop` | yes | no | yes |
| `table-static.upx-5.3.1` | `table_message` | yes | no | yes |
| `table-static.upx-5.3.1-lzma` | `packed_by_upx` | no | yes | no |
| `table-static.upx-5.3.1-lzma` | `table_loop` | yes | no | yes |
| `table-static.upx-5.3.1-lzma` | `table_message` | yes | no | yes |
| `table-glibc-static.upx-5.3.1` | `packed_by_upx` | no | yes | no |
| `table-glibc-static.upx-5.3.1` | `table_loop` | yes | no | yes |
| `table-glibc-static.upx-5.3.1` | `table_message` | yes | no | yes |
| `table-dynamic.upx-5.3.1` | `packed_by_upx` | no | yes | no |
| `table-dynamic.upx-5.3.1` | `table_loop` | yes | yes | yes |
| `table-dynamic.upx-5.3.1` | `table_message` | yes | no | yes |
| `freestanding.upx-3.96` | `hello_message` | yes | yes | yes |
| `freestanding.upx-3.96` | `packed_by_upx` | no | yes | no |
| `freestanding.upx-3.96` | `rounds_constants` | yes | yes | yes |
| `freestanding.upx-5.3.1-lzma` | `hello_message` | yes | no | yes |
| `freestanding.upx-5.3.1-lzma` | `packed_by_upx` | no | yes | no |
| `freestanding.upx-5.3.1-lzma` | `rounds_constants` | yes | no | yes |
| `hello-static.upx-5.3.1` | `hello_message` | yes | yes | yes |
| `hello-static.upx-5.3.1` | `packed_by_upx` | no | yes | no |
| `hello-static.upx-5.3.1+all` | `hello_message` | yes | no | yes |
| `hello-static-pie.upx-5.3.1-lzma.all-edits` | `hello_message` | yes | no | yes |
| `hello-rust-static.upx-5.3.1` | `hello_message` | yes | yes | yes |
| `hello-rust-static.upx-5.3.1` | `packed_by_upx` | no | yes | no |
| `hello-go-static.upx-5.3.1-lzma` | `hello_message` | yes | no | yes |
| `hello-go-static.upx-5.3.1-lzma` | `packed_by_upx` | no | yes | no |
| `table-static.toypack-1` | `table_loop` | yes | no | yes |
| `table-static.toypack-1` | `table_message` | yes | no | yes |
| `table-static-pie.toypack-3-decoy-separate` | `table_loop` | yes | no | yes |
| `table-static-pie.toypack-3-decoy-separate` | `table_message` | yes | no | yes |
| `freestanding.toypack-2` | `hello_message` | yes | no | yes |
| `freestanding.toypack-2` | `rounds_constants` | yes | no | yes |
| All, 41 | | 29 | 17 | 29 |

<!-- generated by cargo xtask compare --write-doc: end -->

The milliseconds are the median of those that gave a file, of the whole process, with two samples at the same time, in a machine that was busy with other work. In the tools that are written in Python most of it is starting Python.

## What the others do better

* **The same file.** `upx -d` and upx-unpacker give the original byte by byte, with its sections, its symbols if it had them and what was after it. tailjump writes what was in memory, which has no table of sections. For somebody who wants to compare hashes, or to read symbols, theirs is the better file.
* **Libraries that nobody tried here.** They read the format, so what the initialization of a library does is the same to them. tailjump executes it, and was tried with [one small library](unpacking.md#how-a-library-is-unpacked).
* **Other formats and processors.** `upx -d` unpacks everything that UPX packs. upx-unpacker takes Windows programs and ARM, MIPS, PowerPC and RISC-V. Qiling emulates several systems and processors. tailjump is only for 64-bit Linux programs on x86-64.
* **Not running anything.** A tool that reads the format does not execute the sample, not even in an emulator, so the sample has no turn to look at where it is, to wait or to never end.
* **Speed with large programs.** Reading the format costs the same for any program of a size. Emulating costs what the packer executes: `upx -d` takes hundredths of a second, and [tailjump up to seconds](unpacking.md#speed).
* **What can be built with it.** Qiling is made to be extended in Python, and has a debugger, snapshots, and coverage. tailjump is a command and some libraries of Rust.

**Which one to use:** if `upx -d` takes the file, use it. If it does not and the file is of UPX, upx-unpacker is the first one to try. tailjump is for when the packer is another one, or is UPX with something changed that nobody foresaw, and for a second answer that does not depend on the format.

## Why each one fails

* **`upx -d`** refuses what was edited, on purpose: it checks its own marks and sums first. That is not a mistake.
* **upx-recovery-tool** repairs three things: the magic of UPX, the sizes in `p_info` and what was added after the end. The other edits of these samples are not for it. It also writes the header again in files that nobody broke, and UPX refuses the result in 38 programs and in the 13 libraries that it takes as they are. So call it only after `upx -d` refuses the file. In that order, the two of them are right in 13 more than `upx -d` alone.
* **upx-unpacker** fails when the stub or the compressed data are not as in UPX: a changed algorithm, data that is encrypted once more, or no structure left.
* **Qiling** without the three things does not get past the stubs of UPX 5, and hardly ever to a dynamic linker. With them it gets everywhere, and the memory is right, but in four samples of UPX 3.96, whose segments share pages after being edited. Linux loads them, and its loader does not.
* **To the end is another question.** After the stub, the program itself runs. Those of Go and Rust do not end well in Qiling, and **neither do the original ones that nobody packed**: they use system calls that it lacks. tailjump is not in that table because its own is in [another document](running.md).

## Unpack, then scan

A rule about the text or the code of a program does not find them in the packed file, because they are compressed. That is why a scanner without an unpacker is blind to a known program that was packed again.

[`samples/compare/rules.yar`](../samples/compare/rules.yar) has four rules about the programs of the samples, two about texts and two about code, and a fifth one about the mark that UPX leaves. They were written looking at the original programs only. The table above has what they find with [YARA-X](https://github.com/VirusTotal/yara-x) 1.25.0 in 17 samples: each release of UPX, its methods, edited files, the changed stub, other compilers, a dynamic program, and `toypack`.

* **What is in the original is always in the unpacked file.** `cargo xtask compare` fails if it is not.
* **In the packed file, most of it is not there, but some is.** Of the 29 times that one of the four rules finds the original, it also finds the packed file in 5. The methods of UPX other than LZMA copy what they see for the first time as it is, so a short text that is not repeated can survive, and even a short loop. With LZMA, or with the encryption of `toypack`, nothing does.
* **The mark of UPX is the opposite.** It is in the packed files, and not in the ones where somebody changed it. Finding a packer by its mark is easy to avoid.

YARA-X is the version in Rust, and where the project puts its new work. Its program for Linux is one file, and YARA 4.6.0 has to be compiled.

## What can be wrong with this

* **The samples are ours.** They were made while tailjump was written, and when one failed, tailjump was corrected. The others never saw them. A set that somebody else makes would be harder for tailjump than for them, and none was used. That tailjump has all of the 576 says more about the samples than about the world.
* **Almost everything is UPX.** It is what most packed malware for Linux has, and it favours the tools that know it. The other packer is ours, and it is a simple one.
* **Real malware is not here.** None was downloaded for this.
* **The edits are for tools like `upx -d`.** 238 of 576 were edited, and in what is found outside it can be more or less.
* **Each tool was made for something.** One that repairs three fields is not worse because it does not repair a fourth. Compare a row with what the tool is for.
* **The scripts for the other tools are ours.** They follow the documentation of each one, and somebody who works with them every day may get more.
* **One computer**, with its kernel and its processor, for the times and for the programs that are executed.
* **The versions are those of December 2026.** They are pinned, so a better version is only seen when somebody changes the pin.

## Repeating it

```sh
./dev.sh images stable samples compare
./dev.sh fetch
sh samples/compare/run.sh
```

It takes about fifteen minutes with four processors, and `JOBS` is how many samples there are at the same time. The image `compare` takes 426 MB, and `./dev.sh images` does not build it unless it is named. `--write-doc` writes this page and `samples/compare/recorded.tsv` again. Without it, the command compares with what is recorded: it fails if tailjump has fewer than before, and warns if another number changed. The workflow `compare.yml` does it once a week, and when the samples or the tools change.

[ADR 0037](adr/0037-compare-with-other-tools-in-an-image-apart.md) has the reasons for doing it this way. How fast the emulator is next to other emulators is in [another document](performance.md#compared-with-others).
