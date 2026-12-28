# Fidelity

An emulator that computes a flag wrongly does not stop: it takes a wrong branch thousands of instructions later. To notice it where it happens, each instruction is executed alone, on the same state, by implementations that have nothing in common, and the resulting states are compared. This document says what is compared, what is left out and which differences are known.

The emulator of tailjump is compared with two references, and these with each other, which shows that they can be relied on and where they cannot. The decision to have two is [ADR 0005](adr/0005-reference-cpus-are-test-only.md).

## The references

| Name | What it is | How it executes one instruction |
| --- | --- | --- |
| `native` | The processor of the machine that runs the tests | A child process, stopped by `ptrace` after the instruction |
| `unicorn` | Unicorn 2.1.5, a library made from the emulator QEMU | In user mode, with paging and the trap flag, so that page faults, addresses that are not canonical and privileged instructions are decided by the code of QEMU and not by the tests |

The processor has the last word. Its model is in the first line of each report, because processors differ in what the architecture leaves undefined, and sometimes in more.

The instructions given to the processor are generated, never taken from a sample, and the child can do nothing with them. It has no open files and no memory except that of the cases. `PTRACE_SYSEMU_SINGLESTEP` stops it before a system call and makes the kernel skip the call, and behind that there is a filter that kills the process if a call is made. A child that dies or does not stop is reported as an error of the harness and replaced.

Each reference first has to pass a battery of cases whose results are written by hand from the manual (`testing/difftest/src/contract.rs`). An implementation that does not pass it takes no part.

## What is compared

- The sixteen general registers, RIP, RFLAGS and the bases of FS and GS.
- The sixteen vector registers of SSE, XMM0 to XMM15, and MXCSR.
- All the memory: six pages at four places, which can be executed, written or only read.
- How the instruction ended: completed, `syscall`, or which exception. For a page fault also its address, and whether it was a read, a write or a fetch if both implementations say it. Unicorn does not.
- That an instruction with an exception changed nothing, except the exceptions in MXCSR after #XM. The processors of Intel do not always comply, and the two ways in which they were seen not to are in the list below.

An instruction with a repeat prefix counts as one step for each repetition, as the processor does it when it is traced.

Some things are not independent, or not compared:

- The trap flag makes the single step, and the resume flag is set by the processor when it saves the flags for an exception. Both are removed from the results.
- `syscall` in Unicorn calls a function of the tests, which writes RCX and R11. For that instruction, only the processor is a reference.
- The x87 unit, the upper halves of the vector registers of AVX and the other segment registers are not part of a state.
- `cpuid` and `rdtsc` are in the engine and not in the comparison, because each processor has its own answer. What the emulator answers is decided in [ADR 0021](adr/0021-cpuid-as-a-contract.md) and [ADR 0022](adr/0022-determinism-and-the-virtual-clock.md), and tested apart. For the same reason `tzcnt` and `lzcnt` are left out: the emulated processor does not have them and executes `bsf` and `bsr`.
- `idiv` of the lowest dividend of 32 or 64 bits is not given to Unicorn. It makes the division with the processor of the host, and if the divisor is -1 that ends the whole process with a SIGFPE. The case counts as not supported in the two comparisons with Unicorn.

## The cases

Two generators take turns. The first one, two cases of three, takes an encoding from the table of iced-x86 and lets its encoder write it with random operands. The second one writes bytes: redundant and conflicting prefixes, several REX prefixes and one that is ignored because it is not the last, and forms that an assembler never chooses. Values are biased to the edges: 0, 1, the signed limits of each size, single bits, and addresses at the end of a page, outside every region or not canonical. Four of five addresses of 16 bytes are a multiple of 16, because most instructions refuse the others.

The instructions with floating-point numbers have their own values: zeros, denormals, the numbers at both ends of the normal ones, infinities, quiet and signalling NaNs with different contents, two operands that are equal or next to each other, and integers at half the distance between two numbers. MXCSR has any of the four ways to round, exceptions that are already set, often a mask less, and sometimes the bits that turn denormals into zeros. For the others it only has exceptions that are set, which they must not change. A test checks that the divisions find each of the six exceptions, masked and not. Unicorn does not note exceptions and ignores the masks, so for those two things the processor is the only reference.

A case depends only on the seed, the name of the instruction and its number, so those three are enough to repeat it. When one fails, the harness makes it smaller by removing registers, flags and memory while it fails in the same way, and prints it as text. That text, in a file in `testing/difftest/regressions/`, is a test from then on.

Those are cases of one instruction. In a **sequence**, from 2 to 16 of them are executed one after another, and the states are compared after each step, so that each instruction receives what the ones before it left: flags, halves of registers, values in the stack. The emulator continues from its own state and does not load it again. Some conditional jumps skip an instruction; the other branches, `hlt`, `int3`, `ud2` and `syscall` are left out because the sequence would end. If a step needs an explanation, all of them continue from the state of the processor. The registers that make an address are chosen before anything writes to them, so nine of ten sequences are executed to the end.

## Running it

```sh
./dev.sh cargo xtask difftest                              # 300 cases of each instruction
./dev.sh cargo xtask difftest --cases 10000 --least 10000 --sequences 100000   # what CI runs
./dev.sh cargo xtask difftest --only shld --index 21       # one case again
```

The report has a line for each instruction. *Agree* means that everything was equal. *Masked* means that the only differences are in the first table below. *Explained* means that an entry of the list below was needed. Anything else is a failure, and so is a case that could not be executed.

**Every encoding has at least 10,000 cases, and not only every instruction.** `mov` is one instruction with many encodings, and with 10,000 cases for all of them some would have a few hundred. `--least 10000` goes on until each encoding of the table of iced-x86 that is under test has that many cases that both sides answered, in each of the three comparisons. A case that one side does not support does not count. The command fails if an encoding does not get there, and CI runs it that way on every change.

One encoding is left out of that rule, `loop` with the prefix 67, which counts in ECX: the emulator refuses it, so there is nothing to compare. It is in `REFUSED`, in `testing/difftest/src/operation.rs`.

The results on the machine where the emulator was written, with at least 10,000 cases of each encoding and 100,000 sequences:

<!-- generated by cargo xtask difftest --record: begin -->

On AuthenticAMD, family 25, model 80, stepping 0, AMD Ryzen 7 5700G with Radeon Graphics, with the seed 20261227:

| Compared | Cases | Agree | Masked | Explained | Not supported | Unexplained |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `native` and `emulator`, one instruction | 6932480 | 6894065 | 230 | 32080 | 6105 | 0 |
| `native` and `unicorn`, one instruction | 6932480 | 6007804 | 684268 | 240382 | 26 | 0 |
| `unicorn` and `emulator`, one instruction | 6932480 | 5971390 | 684268 | 270691 | 6131 | 0 |
| `native` and `emulator`, sequences | 750467 | 750438 | 12 | 17 | 0 | 0 |
| `native` and `unicorn`, sequences | 750467 | 653329 | 60247 | 36890 | 1 | 0 |
| `unicorn` and `emulator`, sequences | 750467 | 653312 | 60247 | 36907 | 1 | 0 |

- `native` and `emulator`: 626 encodings, and the one with the fewest cases that both answered has 10000: `MOV r/m16, r16 (o16 89 /r)`.
- `native` and `unicorn`: 626 encodings, and the one with the fewest cases that both answered has 10000: `MOV r/m16, r16 (o16 89 /r)`.
- `unicorn` and `emulator`: 626 encodings, and the one with the fewest cases that both answered has 10000: `MOV r/m16, r16 (o16 89 /r)`.

There were 100000 sequences with 750467 steps, and 73996 were executed to the end.

The emulator and the processor, by instruction:

| Instruction | Cases | Agree | Masked | Explained | Not supported | Unexplained |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `adc` | 214784 | 214056 | 0 | 728 | 0 | 0 |
| `add` | 215296 | 214595 | 0 | 701 | 0 | 0 |
| `and` | 214784 | 214068 | 0 | 716 | 0 | 0 |
| `bsf` | 34048 | 33922 | 0 | 126 | 0 | 0 |
| `bsr` | 34048 | 33945 | 0 | 103 | 0 | 0 |
| `bswap` | 34048 | 33928 | 0 | 120 | 0 | 0 |
| `bt` | 67840 | 67629 | 0 | 211 | 0 | 0 |
| `btr` | 68096 | 67851 | 0 | 245 | 0 | 0 |
| `bts` | 68096 | 67859 | 0 | 237 | 0 | 0 |
| `call` | 20224 | 19638 | 0 | 586 | 0 | 0 |
| `cdqe` | 33792 | 33688 | 0 | 104 | 0 | 0 |
| `cld` | 10240 | 10202 | 0 | 38 | 0 | 0 |
| `cmovcc` | 544000 | 542210 | 0 | 1790 | 0 | 0 |
| `cmp` | 215552 | 214790 | 0 | 762 | 0 | 0 |
| `cmps` | 45056 | 44898 | 0 | 158 | 0 | 0 |
| `cmpxchg` | 45312 | 45136 | 0 | 176 | 0 | 0 |
| `cqo` | 33792 | 33678 | 0 | 114 | 0 | 0 |
| `cvtsi2ss` | 43264 | 43104 | 0 | 160 | 0 | 0 |
| `dec` | 45312 | 45140 | 0 | 172 | 0 | 0 |
| `div` | 45056 | 44887 | 0 | 169 | 0 | 0 |
| `divss` | 20224 | 20148 | 0 | 76 | 0 | 0 |
| `endbr64` | 10240 | 10201 | 0 | 39 | 0 | 0 |
| `hlt` | 10240 | 10207 | 0 | 33 | 0 | 0 |
| `idiv` | 45312 | 45172 | 0 | 140 | 0 | 0 |
| `imul` | 147456 | 146974 | 0 | 482 | 0 | 0 |
| `inc` | 45312 | 45135 | 0 | 177 | 0 | 0 |
| `int3` | 10240 | 10201 | 0 | 39 | 0 | 0 |
| `jcc` | 321536 | 313923 | 0 | 7613 | 0 | 0 |
| `jmp` | 30208 | 29282 | 0 | 926 | 0 | 0 |
| `lea` | 33792 | 33694 | 0 | 98 | 0 | 0 |
| `leave` | 23552 | 23472 | 0 | 80 | 0 | 0 |
| `lfence` | 80384 | 80132 | 0 | 252 | 0 | 0 |
| `lods` | 45312 | 45161 | 0 | 151 | 0 | 0 |
| `loop` | 16384 | 9995 | 0 | 284 | 6105 | 0 |
| `mfence` | 80384 | 80124 | 0 | 260 | 0 | 0 |
| `mov` | 270848 | 269933 | 0 | 915 | 0 | 0 |
| `movd` | 68096 | 67864 | 0 | 232 | 0 | 0 |
| `movdqa` | 63232 | 63027 | 0 | 205 | 0 | 0 |
| `movdqu` | 63232 | 62995 | 0 | 237 | 0 | 0 |
| `movhps` | 42240 | 42097 | 0 | 143 | 0 | 0 |
| `movlps` | 42240 | 42091 | 0 | 149 | 0 | 0 |
| `movs` | 45312 | 45157 | 0 | 155 | 0 | 0 |
| `movss` | 40192 | 40069 | 0 | 123 | 0 | 0 |
| `movsx` | 101888 | 101379 | 0 | 509 | 0 | 0 |
| `movzx` | 67584 | 67356 | 0 | 228 | 0 | 0 |
| `mul` | 45056 | 44906 | 0 | 150 | 0 | 0 |
| `neg` | 45056 | 44912 | 0 | 144 | 0 | 0 |
| `nop` | 67328 | 67083 | 0 | 245 | 0 | 0 |
| `not` | 45568 | 45402 | 0 | 166 | 0 | 0 |
| `or` | 214528 | 213817 | 0 | 711 | 0 | 0 |
| `paddd` | 10240 | 10204 | 0 | 36 | 0 | 0 |
| `pand` | 31488 | 31371 | 0 | 117 | 0 | 0 |
| `pcmpeqb` | 10240 | 10217 | 0 | 23 | 0 | 0 |
| `pcmpeqd` | 10240 | 10202 | 0 | 38 | 0 | 0 |
| `pmovmskb` | 21504 | 21428 | 0 | 76 | 0 | 0 |
| `pop` | 46592 | 46454 | 0 | 138 | 0 | 0 |
| `por` | 31744 | 31639 | 0 | 105 | 0 | 0 |
| `pshufd` | 10240 | 10216 | 0 | 24 | 0 | 0 |
| `pslld` | 20224 | 20166 | 0 | 58 | 0 | 0 |
| `pslldq` | 10240 | 10201 | 0 | 39 | 0 | 0 |
| `psrld` | 20224 | 20165 | 0 | 59 | 0 | 0 |
| `psrldq` | 10240 | 10197 | 0 | 43 | 0 | 0 |
| `psubb` | 10240 | 10204 | 0 | 36 | 0 | 0 |
| `punpckhbw` | 10240 | 10202 | 0 | 38 | 0 | 0 |
| `punpckhdq` | 10240 | 10212 | 0 | 28 | 0 | 0 |
| `punpckhwd` | 10240 | 10215 | 0 | 25 | 0 | 0 |
| `punpcklbw` | 10240 | 10204 | 0 | 36 | 0 | 0 |
| `punpckldq` | 10240 | 10206 | 0 | 34 | 0 | 0 |
| `punpcklqdq` | 10240 | 10204 | 0 | 36 | 0 | 0 |
| `punpcklwd` | 10240 | 10212 | 0 | 28 | 0 | 0 |
| `push` | 93952 | 93673 | 0 | 279 | 0 | 0 |
| `pxor` | 31744 | 31643 | 0 | 101 | 0 | 0 |
| `ret` | 20224 | 19625 | 0 | 599 | 0 | 0 |
| `rol` | 135424 | 134962 | 0 | 462 | 0 | 0 |
| `ror` | 135680 | 135217 | 0 | 463 | 0 | 0 |
| `sar` | 135936 | 135496 | 0 | 440 | 0 | 0 |
| `sbb` | 214528 | 213814 | 0 | 714 | 0 | 0 |
| `scas` | 45312 | 45162 | 0 | 150 | 0 | 0 |
| `setcc` | 160768 | 160257 | 0 | 511 | 0 | 0 |
| `sfence` | 80384 | 80116 | 0 | 268 | 0 | 0 |
| `shl` | 271616 | 270729 | 0 | 887 | 0 | 0 |
| `shld` | 67840 | 67367 | 230 | 243 | 0 | 0 |
| `shr` | 135168 | 134676 | 0 | 492 | 0 | 0 |
| `shrd` | 67840 | 67610 | 0 | 230 | 0 | 0 |
| `shufps` | 10240 | 10201 | 0 | 39 | 0 | 0 |
| `std` | 10240 | 10203 | 0 | 37 | 0 | 0 |
| `stos` | 45056 | 44895 | 0 | 161 | 0 | 0 |
| `sub` | 215296 | 214562 | 0 | 734 | 0 | 0 |
| `syscall` | 10240 | 10214 | 0 | 26 | 0 | 0 |
| `test` | 180480 | 179874 | 0 | 606 | 0 | 0 |
| `ucomiss` | 20992 | 20920 | 0 | 72 | 0 | 0 |
| `ud2` | 10240 | 10204 | 0 | 36 | 0 | 0 |
| `xadd` | 45312 | 45166 | 0 | 146 | 0 | 0 |
| `xchg` | 82688 | 82426 | 0 | 262 | 0 | 0 |
| `xor` | 214528 | 213801 | 0 | 727 | 0 | 0 |

<!-- generated by cargo xtask difftest --record: end -->

On an Intel Xeon 6975P-C (family 6, model 173, stepping 1), a machine of the CI, with the cases of one instruction of version 0.3.0, before `cmps`, `int3`, `loop`, `ud2` and the vector instructions were added, `native` and `emulator` were equal in 424,276 of 490,000, 61,169 were masked, 4,555 explained, and none was unsupported or unexplained.

The emulator produces the undefined results of a processor of that family on purpose ([ADR 0013](adr/0013-one-instruction-per-call-complete-or-not-at-all.md)), so on another one more of them are masked. *Not supported* counts the encodings that the emulator refuses to execute because it has no representation for them. They are not failures, and the report lists them. The only one is `loop` with the prefix 67, which counts in ECX. In the comparisons with Unicorn, the divisions that it is not given count too.

The CI executes the same on whatever processor its machine has, of AMD or of Intel. On another generation of any of them a difference that is not in the list may appear, and it has to be investigated before it is added.

## What is left out, and what is known

These two parts are printed from the code (`testing/difftest/src/undefined.rs` and `explain.rs`), and a test fails if they are not up to date. Print them again with `cargo xtask difftest --write-doc`.

An entry of the list applies only to the instruction, the bytes and the kind of result that it describes, so another error in the same instruction still fails. Those of Unicorn are errors or simplifications of it, except for the one about the prefix 66, where it follows AMD. Those of the processor are about models that do not all do the same. If that depends on the vendor, the entry says so and does not apply with the other one. Where AMD and Intel differ, the emulator does what AMD does, except for the operand sizes of branches and of `movsxd`, where it follows Intel ([ADR 0011](adr/0011-iced-x86-behind-an-adapter.md)).

Each entry says where it was observed and has a saved case, which must need it on a processor of that vendor, unless only some models of that vendor do it. What was never observed has no case.

<!-- generated by cargo xtask difftest --write-doc: begin -->

### Undefined results

| Instructions | When | Undefined |
| --- | --- | --- |
| `and`, `or`, `test`, `xor` | always | AF |
| `sar`, `shl`, `shld`, `shr`, `shrd` | the masked count is not 0 | AF |
| `sar`, `shl`, `shld`, `shr`, `shrd` | the masked count is more than 1 | OF |
| `shl`, `shr` | the masked count is the operand size or more | CF |
| `shld`, `shrd` | the masked count is more than the operand size | the destination, CF, PF, AF, ZF, SF, OF |
| `imul`, `mul` | always | PF, AF, ZF, SF |
| `div`, `idiv` | always | CF, PF, AF, ZF, SF, OF |
| `rol`, `ror` | the masked count is more than 1 | OF |
| `bsf`, `bsr` | always | CF, PF, AF, SF, OF |
| `bsf`, `bsr` | the source is 0 | the destination |
| `bt`, `btr`, `bts` | always | PF, AF, SF, OF |
| `bswap` | the operand size is 16 bits | the destination |

### Explained differences

**`encoding-too-long`** (emulator). An instruction of more than 15 bytes is #UD. The processor raises #GP. The decoder says that the bytes are not an instruction, without the reason. A program that is not looking for it receives a signal in both cases, SIGILL and not SIGSEGV here. If the processor cannot fetch the first 15 bytes it is a page fault. Observed with AMD Zen 3 (family 25, model 80) and Intel Xeon 6 (family 6, model 173). [Source](https://docs.amd.com/v/u/en-US/24594_3.37).

**`operand-before-length`** (unicorn). An instruction of more than 15 bytes can be a page fault of its operand, or of its last bytes. The processor looks at the length first. The translator counts the bytes as it reads them, and the immediate comes after the code that reads the operand. Observed with AMD Zen 3 (family 25, model 80) and Intel Xeon 6 (family 6, model 173). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/translate.c#L2148).

**`ignored-segment-prefix`** (unicorn). A prefix 2E, 36, 3E or 26 after a prefix 64 or 65 cancels it. In 64-bit mode the prefixes of CS, SS, DS and ES do nothing, and the processor still adds the base of FS or GS. The translator keeps only the last prefix. Observed with AMD Zen 3 (family 25, model 80) and Intel Xeon 6 (family 6, model 173). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/translate.c#L4876).

**`stack-fault-as-general-protection`** (unicorn). An access with RSP or RBP to an address that is not canonical is #GP. The manual says #SS for the stack segment, and the processor does it. The code that emulates paging only knows #GP. Observed with AMD Zen 3 (family 25, model 80) and Intel Xeon 6 (family 6, model 173). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/excp_helper.c#L403).

**`read-before-write`** (unicorn). When an instruction reads and writes an operand that is in two pages, the first cannot be written and the second does not exist, the page fault is about the second. The translator makes a read of the whole operand, and then a write. The processor asks for permission to write from the beginning. Observed with AMD Zen 3 (family 25, model 80) and Intel Xeon 6 (family 6, model 173). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/translate.c#L1482).

**`branch-to-not-canonical`** (unicorn). `call`, `jmp` and `ret` to an address that is not canonical complete. The processor checks the destination before it changes anything, and the instruction is #GP. The translator does not check it. Observed with AMD Zen 3 (family 25, model 80) and Intel Xeon 6 (family 6, model 173). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/translate.c#L513).

**`lock-neg-flags`** (unicorn). `lock neg` computes the flags from the operand and not from the result. After the loop with the compare and exchange, the register that should have the result has the old value. Observed with AMD Zen 3 (family 25, model 80) and Intel Xeon 6 (family 6, model 173). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/translate.c#L5293).

**`mov-immediate-rex-r`** (unicorn). `mov` with an immediate (C6 /0 and C7 /0) and REX.R is #UD. The field of the ModRM byte is part of the opcode there, and the processor ignores REX.R. The translator adds the bit and finds another opcode. Observed with AMD Zen 3 (family 25, model 80) and Intel Xeon 6 (family 6, model 173). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/translate.c#L5973).

**`test-alias`** (unicorn). `test` in the encoding F6 /1 or F7 /1 is #UD, or an exception of its operand. The processor executes it as /0, which the manual of AMD documents. The translator only knows /0. It reads the operand before it finds out, with an address that lacks the size of the immediate if it is relative to RIP. Observed with AMD Zen 3 (family 25, model 80) and Intel Xeon 6 (family 6, model 173). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/translate.c#L5229).

**`double-shift-relative-to-rip`** (unicorn). `shld` and `shrd` with an immediate use the address before the right one if it is relative to RIP. The address is relative to the end of the instruction. The translator computes it before it reads the immediate, and does not count that byte. Observed with AMD Zen 3 (family 25, model 80) and Intel Xeon 6 (family 6, model 173). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/translate.c#L6301).

**`ret-immediate-sign`** (unicorn). `ret` subtracts from RSP if its immediate is 8000 or more. The immediate is a number of bytes without a sign. The translator extends its sign. Observed with AMD Zen 3 (family 25, model 80) and Intel Xeon 6 (family 6, model 173). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/translate.c#L7106).

**`bsf-as-tzcnt`** (unicorn). `bsf` with a prefix F3 followed by a prefix F2 is executed as `tzcnt`, and `bsr` as `lzcnt`. The last of the two decides, and F2 makes neither of them. The translator only looks whether there is an F3. Observed with AMD Zen 3 (family 25, model 80) and Intel Xeon 6 (family 6, model 173). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/translate.c#L7633).

**`vector-alignment`** (unicorn). An operand of 16 bytes can be at any address. All the instructions with one, except `movdqu`, are #GP if its address is not a multiple of 16. The translator does two accesses of 8 bytes and never checks it. Observed with AMD Zen 3 (family 25, model 80). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/translate.c#L2923).

**`vector-in-two-accesses`** (unicorn). When an operand of 16 bytes is in two pages and the second is a page fault, the first 8 bytes were already copied. An instruction that fails changes nothing. It is the same translation in two accesses of 8 bytes, and the second one is what fails. Observed with AMD Zen 3 (family 25, model 80). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/translate.c#L2923).

**`cmpxchg-upper-half`** (unicorn). `cmpxchg` with 32 bits clears the upper half of the register that it does not change: the destination if they are different, and RAX if they are equal. The processor writes only one of the two. QEMU corrected it later, with the explanation that the other one must not be touched. Observed with AMD Zen 3 (family 25, model 80). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/translate.c#L5747).

**`vector-prefix-order`** (unicorn). `movq` with the prefixes F3 and 66 stores the register instead of loading it. F3 is part of the opcode and 66 does nothing then. The translator looks for 66 first, and finds the instruction in the other direction. Observed with AMD Zen 3 (family 25, model 80). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/translate.c#L3325).

**`scalar-prefix-order`** (unicorn). A scalar instruction with two of the prefixes 66, F3 and F2 is executed as another one: that of two numbers, or that of the other size. The last of F2 and F3 decides, and 66 does nothing then. The translator looks for 66, F3 and F2, in that order. Observed with AMD Zen 3 (family 25, model 80). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/translate.c#L3325).

**`floating-point-not-masked`** (unicorn). A floating-point operation completes when MXCSR does not mask what it finds. It is #XM, and the result is not written. The functions that do the operations only compute the result. Observed with AMD Zen 3 (family 25, model 80). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/fpu_helper.c#L1580).

**`floating-point-flags`** (unicorn). The floating-point operations do not add their exceptions to MXCSR. The functions that do the operations keep them in another place, and nothing copies them. QEMU corrected it later. Observed with AMD Zen 3 (family 25, model 80). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/fpu_helper.c#L1580).

**`flush-to-zero`** (unicorn). A division gives a denormal result when MXCSR asks for zero. The bit is copied to the state of x87, and not to that of SSE. QEMU corrected it later. Observed with AMD Zen 3 (family 25, model 80). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/fpu_helper.c#L1580).

**`nan-of-two`** (unicorn). A division of a NaN by another one can give the second. With SSE it is always the first. With x87 it is the one with the larger fraction, and the function that chooses only knows that rule. Observed with AMD Zen 3 (family 25, model 80). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/fpu/softfloat-specialize.inc.c#L437).

**`scas-with-both-repeats`** (unicorn). `scas` and `cmps` with the prefixes F2 and F3 are always `repne`. The last of the two decides. The translator looks for F2 first. Observed with AMD Zen 3 (family 25, model 80) and Intel Xeon 6 (family 6, model 173). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/translate.c#L6974).

**`scas-flags-with-both-repeats`** (unicorn, only with Intel). The same where the processor stops after an iteration that is not the last. Unicorn has ended and has set the flags, and the processor has not. It is the entry before this one together with `scas-flags-between-iterations`. It was not observed with `cmps` either. Observed with Intel Xeon 6 (family 6, model 173). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/translate.c#L6974).

**`branch-operand-read`** (unicorn, only with AMD). `call` and `jmp` with the prefix 66 read 8 bytes of memory, which can be a page fault, and use 2 of them. A processor of AMD reads 2, and one of Intel uses the 8. The translator does half of each. Observed with AMD Zen 3 (family 25, model 80). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/translate.c#L5466).

**`unicorn-branch-operand-size`** (unicorn). The prefix 66 makes `call`, `jmp`, `jcc`, `loop` and `ret` use 16 bits of the destination. AMD documents it, and its processors do it. Intel documents that the prefix is ignored, and its processors do that. The decoder of the project follows Intel, and so does the emulator. Observed with AMD Zen 3 (family 25, model 80) and Intel Xeon 6 (family 6, model 173). [Source](https://docs.amd.com/v/u/en-US/24594_3.37).

**`native-branch-operand-size`** (native, only with AMD). The same on a processor of AMD. It is needed to compare it with an implementation that follows Intel. Observed with AMD Zen 3 (family 25, model 80). [Source](https://docs.amd.com/v/u/en-US/24594_3.37).

**`repeat-with-32-bit-registers`** (native, only with Intel). A repeat with the prefix 67 that does no iteration, because ECX is 0 or because of an exception, clears the upper halves of RCX and of the pointers of `movs` and `stos`. Nothing should change without an iteration, and with a processor of AMD nothing does. For ECX = 0 it is known from KVM, which imitates it. After an exception it was only measured. The emulator does what AMD does. Observed with Intel Xeon 6 (family 6, model 173). [Source](https://github.com/torvalds/linux/commit/428e3d08574b).

**`scas-flags-between-iterations`** (native, only with Intel). When a repeated `scas` or `cmps` stops after an iteration that is not the last, the flags are still those from before the instruction. The manual says it of a fault in the middle (volume 2, REP): the flags are restored, because the instruction does not read them when it continues. The stop after each iteration shows the same. They are right when it ends. A processor of AMD, and the emulator, update them in every iteration. It was observed with `scas`. The manual says the same of `cmps`. Observed with Intel Xeon 6 (family 6, model 173). [Source](https://www.intel.com/content/www/us/en/developer/articles/technical/intel-sdm.html).

**`call-writes-before-it-fails`** (native, only with Intel). An indirect `call` to an address that is not canonical is #GP, with RSP as it was, but the return address is already in the 8 bytes below it. The processor writes the return address and then checks the destination. One of AMD leaves the memory alone, and so does the emulator. Observed with Intel Xeon 6 (family 6, model 173). [Source](https://www.intel.com/content/www/us/en/developer/articles/technical/intel-sdm.html).

**`native-movsxd-operand-read`** (native, only with AMD). `movsxd` with a destination of 16 bits reads 4 bytes of memory, and a page fault can be about the last two. The manual of Intel gives it an operand of 16 bits, and so do the decoder of the project and the emulator. The result is the same. Observed with AMD Zen 3 (family 25, model 80). [Source](https://www.intel.com/content/www/us/en/developer/articles/technical/intel-sdm.html).

**`unicorn-movsxd-operand-read`** (unicorn). The same in Unicorn. It is needed to compare it with an implementation that follows Intel. Observed with AMD Zen 3 (family 25, model 80) and Intel Xeon 6 (family 6, model 173). [Source](https://github.com/unicorn-engine/unicorn/blob/9efb73db65a789def3a0c2a5e3c6825660cc92b1/qemu/target/i386/translate.c#L8395).

**`offset-not-canonical`** (native, only with AMD). An access with FS or GS is #GP if the offset is not canonical, even if the sum with the base is. The manual defines the check for the sum. It was measured on an AMD Zen 3: with the base 6E81971F8D62 the offset FFFF777035EA19AB is #GP and FFFF877035EA19AB is a page fault. The sum is an address of the kernel in every case, so what changes is only the kind of exception. Observed with AMD Zen 3 (family 25, model 80). [Source](https://www.intel.com/content/www/us/en/developer/articles/technical/intel-sdm.html).

**`cmps-operand-order`** (native, only with AMD). When neither operand of `cmps` can be read, the exception is about RSI and not about RDI. The manuals do not say which operand is read first, and it depends on the model. AMD Zen 3 (family 25, models 1 and 80) reports RDI in every form, and so do Intel Xeon 6, Unicorn and the emulator. AMD Zen 4 reports RSI only in `repe cmpsb`: in the 10,000 cases of the CI, in the 16 with that form and two operands that fail in different ways, and in no other. AMD Zen 5 reports RSI in `cmpsb` without a prefix, and its other forms were not seen yet. The entry is for every form, because the model is not known here. The machine where the tests were written is a Zen 3, so they use the results of the reports. Observed with AMD Zen 4 (family 25, model 17) and AMD Zen 5 (family 26, model 2). [Source](https://docs.amd.com/v/u/en-US/24594_3.37).

**`wide-addresses`** (native). Addresses that need more than 48 bits are canonical. The processor and the kernel use five levels of page tables, with addresses of 57 bits. The first line of the report says so. The other implementations have 48. Not observed yet. [Source](https://www.intel.com/content/www/us/en/developer/articles/technical/intel-sdm.html).

<!-- generated by cargo xtask difftest --write-doc: end -->
