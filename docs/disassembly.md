# Disassembly

`tailjump disasm FILE` prints the instructions of a program as they would be in memory after the Linux kernel loaded it. It executes nothing. With `--raw` the file is bare code, such as shellcode, at the address of `--base`. This document says what the listing shows, how it was compared with `objdump`, and what it does not prove.

## What is disassembled

The file goes through the parser and the loader, and the bytes are read from the memory that results. Section headers are never used: a packed file has none, and a hostile one can lie in them. So:

* **The addresses are those of the process.** A position-independent file is shown at the base that the kernel uses without address randomization ([ADR 0012](adr/0012-addresses-without-randomization.md)). The header of the listing has the difference, as `load bias`.
* **The ranges are the executable mappings**, whole pages in the order of their addresses. A mapping includes what the file has around the segment in its first and last page, because the kernel maps that too.
* **What the kernel clears is zero**, although the file has other bytes there.
* **A file that the kernel refuses, or kills while loading it, has no listing.** The exit code is 3.

`--start-address` and `--stop-address` limit the listing, with the meaning they have in `objdump`: the first address, and the first one after the end. `--entry` starts at the entry point.

## A linear sweep

Each range is read from its first byte, one instruction after another. The next one starts where the last one ends. This is not a recursive disassembler: it does not follow branches and does not know what is code.

**Data between instructions is shown as instructions**, and the ones after it can be wrong too, because x86 instructions have no fixed length and the sweep continues in the middle of one. It usually finds the right boundaries again after a few instructions, and nothing says where that happened. In a packed program most of the listing is compressed data and means nothing. `--entry`, or a start address known to be code, gives a listing that starts right.

| Line | Meaning |
| --- | --- |
| `0f 77   ! emms` | An instruction. The mark `!` says that the emulator does not execute it: it is not here yet, or the processor that it says it is does not have it. It says nothing about the instruction being rare or suspicious |
| `06   .byte 0x06` | A byte that does not start a valid instruction. The sweep continues at the next one. An instruction that the end of the range cuts is shown in this way too |
| `... 4063 bytes of zeros skipped` | Zeros up to the end of a page, at least 16, and the whole pages of zeros after them. They would be `add byte ptr [rax],al` thousands of times |
| `... 8192 bytes skipped: the file ends before them` | Pages of the mapping that are past the end of the file. A process that touches them receives `SIGBUS` |

Zeros are skipped only if they reach the end of a page, or the stop address if it comes first. The sweep then continues at the start of the next page, whatever the zeros would have decoded to. Zeros with other bytes after them in the same page are listed, because skipping them would change where the next instruction starts.

## Limits

The lines are written while they are produced and are never stored. Pages that were never written are not visited, so a segment of terabytes takes one line and no time. Two limits end a listing before its end, and then the exit code is 5, the summary says `NOT COMPLETE` and there is a notice on the standard error:

* `--max-instructions`, ten million unless it is given. A byte that is not an instruction counts as one.
* 4194304 pages (16 GiB) of zeros that had to be read to know that they are zeros. A file can map the same page of zeros many times. This limit is fixed.

## Compared with objdump

`samples/disasm.sh` compares the listing with that of `objdump`, from GNU Binutils, on every sample, except the packed ones of Go, Rust and glibc. Those are megabytes of compressed data around the same stubs. CI runs it on each change.

```sh
./dev.sh samples sh samples/build.sh
./dev.sh cargo build --release --locked -p tailjump-cli
./dev.sh sh samples/disasm.sh
```

### Method

`objdump -d` needs sections, and most of the samples have none. So both tools get the same bytes: for each range that `tailjump` lists, the script cuts those bytes out of the file, adds the zeros that the kernel would add, leaves out what `tailjump` skipped, and runs `objdump -D -z -b binary -m i386:x86-64 -M intel` at the same address. The samples that the kernel refuses, those that are damaged and those that are a copy of another one are left out.

Where both listings have a line for the same address, they must agree on the length and on the name of the instruction. Two listings of the same bytes can only separate after an instruction to which they give different lengths. Each separation has therefore one cause, at an address that both have, and the lines up to the next common address are its consequence. The script checks that: a line that only one tool has, without such a cause before it, is a failure.

It fails if:

* a byte that `tailjump` skipped as zero is not zero in the file;
* a disagreement is not in one of the categories below;
* a disagreement of any category is on an instruction that direct branches reach from the entry point;
* a plain program has a disagreement, except `hello-asm-writable`, whose text is in the same mapping as its code, and those of Go and Rust, whose linkers leave headers or constants in the first page of the code;
* the count of any category in the five programs of UPX is not exactly the recorded one;
* there are more than 20 disagreements in the category `evex_unknown`;
* fewer than 580 samples or four million lines were compared.

The exact counts are only asserted for the programs of UPX (`upx-3.96` to `upx-5.3.1`, and the last one unpacked), whose checksums are fixed. The other samples are compiled in CI, and a new compiler would change what their compressed data looks like.

### Names that are written differently

These are the only differences that are not counted as disagreements. Each one depends on the bytes, so a prefix that the instruction does not have is not accepted.

| tailjump | objdump | Why it is the same |
| --- | --- | --- |
| `mov` | `movabs` | GNU name for the form with 64-bit immediates or addresses |
| `ret far`, `data64 ret far` | `retf`, `retfq` | The far return, and its form with REX.W |
| `iretd` | `iret` | Without a size suffix GNU means 32 bits |
| `pushfq`, `popfq` | `pushf`, `popf` | GNU leaves out the size that is the default |
| `sysexit`, `sysret` | `sysexitd`, `sysretd` | GNU adds the size |
| `fneni`, `fndisi`, `fnsetpm` | `fneni(8087 only)`, `fndisi(8087 only)`, `fnsetpm(287 only)` | GNU adds a comment to the name |
| `movsb`, `stosd` and the other string instructions | `movs`, `stos` | GNU writes the size in the operand. It has to be the same size |
| `ret`, `retf`, `iret`, `push`, `pop`, `pushf`, `popf`, `leave`, `enter`, `call`, `jmp` | the same with `w` | With the prefix 66 and without REX.W |
| `fnsave`, `frstor`, `fldenv`, `fnstenv` | the same with `w` | With the prefix 66 |
| `xchg` | `nop` | The byte 90 with prefixes |
| `.byte` | `(bad)` | Neither tool decodes it, and both advance one byte |
| none | `lock`, `repz`, `data16`, `cs`, `rex.W` and the other prefixes, before the name | GNU shows the prefixes that have no effect. The prefix has to be in the bytes |
| none | `{vex}` before the name | GNU marks the VEX form of an instruction that also has an EVEX one |

### Result

Run of 2026-12-27, GNU objdump (GNU Binutils for Debian) 2.44:

| Samples | Files | Same address | Disagreements | Same name | Same operands |
| --- | --- | --- | --- | --- | --- |
| plain | 72 | 3,499,402 | 216 | 3,498,253 | 98.8 % |
| lookalike | 16 | 1,170,143 | 46,043 | 1,077,007 | 94.5 % |
| mistaken | 3 | 72,753 | 3,084 | 62,742 | 86.3 % |
| packed | 217 | 2,416,637 | 91,641 | 2,110,622 | 88.6 % |
| restubbed | 60 | 298,903 | 9,470 | 265,844 | 89.1 % |
| tampered | 204 | 847,636 | 26,549 | 753,993 | 91.1 % |
| evasive | 34 | 202,990 | 6,878 | 178,613 | 90.5 % |
| all | 606 | 8,508,464 | 183,881 | 7,947,074 | 94.2 % |

"Same address" counts the lines that both listings have, and "same name" the instructions among them on which both agree. The rest are bytes that neither decodes.

**No disagreement is on code that the entry point reaches, in any sample.** All of them are in data: noise, compressed code and text. The two tools give different answers to bytes that no compiler writes.

### Disagreements

In this table, "checked" means that the reading was compared with a published copy of Intel's instruction reference. The other readings come from the author's knowledge of the architecture and have not been checked against the manuals, and none was tried on a processor.

| Category | Count | What happens | Which one is right |
| --- | --- | --- | --- |
| `bad_length` | 89,929 | Neither decodes the bytes. tailjump advances one byte and objdump sometimes several | Neither: it is a convention |
| `rex_alone` | 58,160 | A REX prefix is followed by another prefix. objdump gives it a line of its own | tailjump: the processor ignores a REX that is not just before the opcode, and it is part of the instruction |
| `lock` | 13,052 | `lock` on an instruction that does not accept it, or without a destination in memory. objdump prints it | tailjump: it is an invalid opcode (checked) |
| `apx_rex2` | 9,387 | The byte D5 starts a REX2 prefix, of the APX extension | objdump, on a processor with APX. iced-x86 1.22 does not know it. On the others the byte is invalid |
| `segment_register` | 7,889 | `mov` with a segment register that does not exist, or that loads CS. objdump prints `?` for the first | tailjump: they are invalid opcodes (checked for CS) |
| `x87_undocumented` | 3,166 | Undocumented copies of x87 instructions, such as `dc d1`. tailjump names them and objdump does not. With `db e5`, `frstpm` of the 287, it is the other way round | Neither: they are not documented |
| `fwait` | 1,174 | The byte 9B is an instruction. objdump joins it with the x87 instruction or the prefixes next to it | tailjump, for the processor. The assembler does write both as one, as in `fstcw` |
| `evex_new_bits` | 351 | An EVEX prefix with bits that were fixed until APX gave them a meaning | As in `apx_rex2` |
| `mpx` | 193 | `0f 1a` and `0f 1b` are instructions of MPX, or `nop` | Both: MPX was withdrawn, and a processor without it executes a `nop` |
| `control_register` | 165 | `mov` with a control register that does not exist, such as CR1 | tailjump: it is an invalid opcode (checked) |
| `prefetch_hint` | 158 | Forms of `0f 0d` and `0f 18` that are hints or `nop`. tailjump prints `prefetchit1` for an operand that is not relative to RIP | objdump in that case, where it is a `nop`. Neither changes anything that a program can see |
| `prefix_alone` | 131 | Prefixes without an instruction, most often more than 14. tailjump shows bytes, and objdump a line of prefixes | tailjump: an instruction has at most 15 bytes |
| `near_branch_66` | 74 | A near `call`, `jmp` or conditional jump with the prefix 66. tailjump reads an offset of 32 bits and objdump one of 16 | Depends on the processor: Intel ignores the prefix and AMD does not. [ADR 0011](adr/0011-iced-x86-behind-an-adapter.md) chose Intel |
| `vex_after_prefix` | 29 | A VEX or EVEX instruction after 66, F2, F3, F0 or REX | tailjump: it is an invalid opcode |
| `evex_bad` | 16 | objdump prints an EVEX instruction with `{bad}` in it | tailjump, which refuses it |
| `evex_unknown` | 7 | objdump decodes `shlx`, `vmpsadbw`, `vsm4key4`, `vcvtbiasph2bf8s` and `vpshrdw` in EVEX forms that iced-x86 1.22 refuses | Not decided. Most look like extensions that are newer than the library |

A sample that uses APX is therefore listed wrong. `objdump` is the better tool for one.

### Operands

They are measured and do not fail the check. After removing letter case, spaces, `ptr`, a scale of one and a displacement of zero, 90.7 % of the texts were identical in the 519 samples of 0.5.0, before those of other compilers and other stubs. The other 397,033 are:

| Difference | Count | tailjump | objdump |
| --- | --- | --- | --- |
| String instructions | 197,379 | `insb byte ptr [rdi],dx` | `ins BYTE PTR es:[rdi],dx` |
| x87 with an implicit `st` | 75,679 | `fadd st,dword ptr [rax]` | `fadd DWORD PTR [rax]` |
| Absolute addresses | 46,183 | `fs:[0x0]` | `fs:0x0` |
| Shifts by one | 26,884 | `sar rsi,0x1` | `sar rsi,1` |
| An index that is not used | 15,416 | `[rcx+0x69]` | `[rcx+riz*2+0x69]` |
| Negative offset from RIP | 14,119 | `[rip-0x4010bb]` | `[rip+0xffffffffffbfef45]` |
| Segment that has no effect or is the default | 12,460 | `xlat byte ptr [rbx]` | `xlat BYTE PTR ds:[rbx]` |
| `imul` with the register once or twice | 6,125 | `imul rax,0x38e38e39` | `imul rax,rax,0x38e38e39` |
| Size of the register in `mov` with a segment | 1,449 | `mov es,si` | `mov es,esi` |
| `nop` and `xchg` | 956 | `nop esp,ebp` | `nop esp` |
| The rest | 383 | `call far tbyte ptr [rax+0x7e]` | `rex.WRX call FWORD PTR [rax+0x7e]` |

The groups were made with patterns over the texts, by the first one that fits, and only examples of each were read. They describe the difference and do not prove that every text in a group means the same.

### Compared with objdump -d

As a second look, the script runs plain `objdump -d` on the samples that have a `.text` section. Of its 2,699,900 lines, 2,689,278 (99.6 %) are in the listing with the same address, length and name. Of the rest, 6,170 differ and 4,452 start at another address. In the samples of 0.5.0, where the second number was 4,376, all of the first and 4,334 of the second are in the six samples `blob-code*` and `blob-bss-asm*`, which have noise inside `.text`. The other 42 are in 29 samples, from one to eight in each. In the ones that were looked at, it is the first instruction of a section: `objdump` starts again at each section, and the sweep arrives there from the padding before it, in the middle of an instruction. This is the limitation of the linear sweep in ordinary programs.

## What the emulator executes

The same run counts the instructions that direct branches reach from the entry point, and how many of them the emulator represents:

| Samples | Instructions | Represented | Not represented, by count |
| --- | --- | --- | --- |
| plain | 859,503 | 99.69 % | `aesenc` 666, `vmovdqu` 300, `pslld` 237, `psrld` 237, `mulsd` 120, `cvttsd2si` 90, `popcnt` 90, `pshuflw` 90, `vzeroupper` 90, and others with fewer |
| packed | 14,953 | 100 % | none |

Most of what is missing is in the runtime of Go and in glibc, which choose at run time between versions for several processors. In the packed samples this is the stub, and not the program inside. Most samples are variants of a few programs, so the same instruction is counted many times. Code that is only reached through a register or a table is not counted.

## What this does not prove

* **Agreement is not correctness.** Both tools can be wrong about the same bytes, and only the length and the name are required to agree.
* **It is not about execution.** The mark says that the emulator has a representation of the instruction. Whether it executes it correctly is a matter of later versions.
* **The samples are few.** They are small programs of this project and four of UPX. The noise in them covers many encodings, but by chance and not one by one.
* **A listing does not show what a program does.** Code that is written or decrypted at run time is not in the file.
