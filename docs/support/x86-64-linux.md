# What the emulator executes

`tailjump support` prints this list, which is made from the code of the emulator.

## Processor

A program sees an AMD Athlon(tm) 64 Processor 3200+, which has: fpu, vme, de, pse, tsc, msr, pae, mce, cx8, apic, sep, mtrr, pge, mca, cmov, pat, pse36, clflush, mmx, fxsr, sse, sse2.

So there are three kinds of instruction:

1. Those of the table below. They are executed.
2. Those that this processor does not have, such as AVX, BMI or `rdrand`. They raise #UD, as they would there, and Linux sends `SIGILL`.
3. Those that it has and the emulator does not, such as x87 and most of the operations with floating-point numbers. The run stops there with exit code 6, because nothing true can be said about what comes later.

## Instructions

Integers have 8 to 64 bits, and the vectors of SSE2 have integers too. A floating-point number is alone in its register: `cvtsi2ss`, `divss`, `movss` and `ucomiss` are also `cvtsi2sd`, `divsd`, `movsd` and `ucomisd`, with 64 bits. `movs` and `cmps` are the instructions of strings.

| Name | Members |
| --- | --- |
| `adc` | `adc` |
| `add` | `add` |
| `and` | `and` |
| `bsf` | `bsf` |
| `bsr` | `bsr` |
| `bswap` | `bswap` |
| `bt` | `bt` |
| `btr` | `btr` |
| `bts` | `bts` |
| `call` | `call` |
| `cdqe` | `cdqe` |
| `cld` | `cld` |
| `cmovcc` | `cmovo`, `cmovno`, `cmovb`, `cmovae`, `cmove`, `cmovne`, `cmovbe`, `cmova`, `cmovs`, `cmovns`, `cmovp`, `cmovnp`, `cmovl`, `cmovge`, `cmovle`, `cmovg` |
| `cmp` | `cmp` |
| `cmps` | `cmps` |
| `cmpxchg` | `cmpxchg` |
| `cpuid` | `cpuid` |
| `cqo` | `cqo` |
| `cvtsi2ss` | `cvtsi2ss` |
| `dec` | `dec` |
| `div` | `div` |
| `divss` | `divss` |
| `endbr64` | `endbr64` |
| `hlt` | `hlt` |
| `idiv` | `idiv` |
| `imul` | `imul` |
| `inc` | `inc` |
| `int3` | `int3` |
| `jcc` | `jo`, `jno`, `jb`, `jae`, `je`, `jne`, `jbe`, `ja`, `js`, `jns`, `jp`, `jnp`, `jl`, `jge`, `jle`, `jg` |
| `jmp` | `jmp` |
| `lea` | `lea` |
| `leave` | `leave` |
| `lfence` | `lfence` |
| `lods` | `lods` |
| `loop` | `loop` |
| `mfence` | `mfence` |
| `mov` | `mov` |
| `movd` | `movd` |
| `movdqa` | `movdqa` |
| `movdqu` | `movdqu` |
| `movhps` | `movhps` |
| `movlps` | `movlps` |
| `movs` | `movs` |
| `movss` | `movss` |
| `movsx` | `movsx` |
| `movzx` | `movzx` |
| `mul` | `mul` |
| `neg` | `neg` |
| `nop` | `nop` |
| `not` | `not` |
| `or` | `or` |
| `paddd` | `paddd` |
| `pand` | `pand` |
| `pcmpeqb` | `pcmpeqb` |
| `pcmpeqd` | `pcmpeqd` |
| `pmovmskb` | `pmovmskb` |
| `pop` | `pop` |
| `por` | `por` |
| `pshufd` | `pshufd` |
| `pslld` | `pslld` |
| `pslldq` | `pslldq` |
| `psrld` | `psrld` |
| `psrldq` | `psrldq` |
| `psubb` | `psubb` |
| `punpckhbw` | `punpckhbw` |
| `punpckhdq` | `punpckhdq` |
| `punpckhwd` | `punpckhwd` |
| `punpcklbw` | `punpcklbw` |
| `punpckldq` | `punpckldq` |
| `punpcklqdq` | `punpcklqdq` |
| `punpcklwd` | `punpcklwd` |
| `push` | `push` |
| `pxor` | `pxor` |
| `rdtsc` | `rdtsc` |
| `ret` | `ret` |
| `rol` | `rol` |
| `ror` | `ror` |
| `sar` | `sar` |
| `sbb` | `sbb` |
| `scas` | `scas` |
| `setcc` | `seto`, `setno`, `setb`, `setae`, `sete`, `setne`, `setbe`, `seta`, `sets`, `setns`, `setp`, `setnp`, `setl`, `setge`, `setle`, `setg` |
| `sfence` | `sfence` |
| `shl` | `shl` |
| `shld` | `shld` |
| `shr` | `shr` |
| `shrd` | `shrd` |
| `shufps` | `shufps` |
| `std` | `std` |
| `stos` | `stos` |
| `sub` | `sub` |
| `syscall` | `syscall` |
| `test` | `test` |
| `ucomiss` | `ucomiss` |
| `ud2` | `ud2` |
| `xadd` | `xadd` |
| `xchg` | `xchg` |
| `xor` | `xor` |

## System calls

Any other one returns `ENOSYS` and is in the report, or ends the run with `--strict-syscalls`.

| Number | Name | What it does |
| ---: | --- | --- |
| 0 | `read` | files; the standard input is empty |
| 1 | `write` | the two outputs, which are captured, and memfds |
| 2 | `open` | the program, `/proc/self/exe`, `/proc/self/status`, `/proc/self/auxv` and the files that were given, to read; nothing else exists |
| 3 | `close` | any descriptor |
| 4 | `stat` | the files that `open` finds |
| 5 | `fstat` | the standard streams are pipes; the dates of a file are always the same |
| 6 | `lstat` | as `stat`, and `/proc/self/exe` is a link |
| 8 | `lseek` | files, from the start, the position and the end; not SEEK_DATA and SEEK_HOLE |
| 9 | `mmap` | anonymous memory, files and memfds; without huge pages, and a mapping with MAP_GROWSDOWN does not grow |
| 10 | `mprotect` | complete, except PROT_GROWSDOWN and PROT_GROWSUP |
| 11 | `munmap` | complete |
| 12 | `brk` | complete |
| 13 | `rt_sigaction` | what the program says is kept and given back; no signal is ever delivered |
| 14 | `rt_sigprocmask` | the mask is kept and given back; no signal is ever delivered |
| 16 | `ioctl` | FIOCLEX, FIONCLEX and FIONBIO, which change nothing; any other one is `ENOTTY`, because no descriptor is a terminal |
| 17 | `pread64` | files |
| 19 | `readv` | as `read` |
| 20 | `writev` | as `write` |
| 25 | `mremap` | a mapping becomes smaller or larger, and moves with MREMAP_MAYMOVE; with the other flags it is as a call that is not here |
| 26 | `msync` | only checks its arguments: a shared mapping and its file are always equal |
| 35 | `nanosleep` | it returns at once, and the virtual clock moves |
| 39 | `getpid` | the process is always 4242 |
| 41 | `socket` | local sockets, TCP and UDP, which reach nothing |
| 42 | `connect` | nothing can be reached; TCP to 127.0.0.0/8 is refused, as where nobody listens |
| 44 | `sendto` | nothing can be reached |
| 59 | `execve` | ends the run: the report has the path and the arguments of the program that was asked for, and nothing is executed |
| 60 | `exit` | ends the program, which has one thread |
| 63 | `uname` | always the same names: Linux 6.18.0 on a machine called `localhost` |
| 77 | `ftruncate` | memfds |
| 89 | `readlink` | `/proc/self/exe`, which gives the path of the program |
| 96 | `gettimeofday` | the virtual clock; the time zone is UTC |
| 97 | `getrlimit` | usual limits |
| 101 | `ptrace` | only `PTRACE_TRACEME`, which works once; the parent never does anything with it |
| 102 | `getuid` | always 1000 |
| 104 | `getgid` | always 1000 |
| 107 | `geteuid` | always 1000 |
| 108 | `getegid` | always 1000 |
| 110 | `getppid` | always 4200 |
| 158 | `arch_prctl` | the bases of FS and GS |
| 186 | `gettid` | the same as `getpid`: there is one thread |
| 201 | `time` | the virtual clock |
| 218 | `set_tid_address` | complete: no thread waits for the address |
| 228 | `clock_gettime` | the virtual clock, for every clock of Linux but those of a device or another process |
| 230 | `clock_nanosleep` | as `nanosleep`; the clocks of the processor time are not here |
| 231 | `exit_group` | ends the program |
| 257 | `openat` | as `open`; no descriptor is a directory |
| 267 | `readlinkat` | as `readlink`; no descriptor is a directory |
| 273 | `set_robust_list` | complete: there is no thread that could need the list |
| 302 | `prlimit64` | usual limits; a new one is kept and given back, and limits nothing |
| 318 | `getrandom` | bytes that come from the seed of the run |
| 319 | `memfd_create` | without huge pages; the seals are accepted and there is no call to use them |
| 322 | `execveat` | as `execve`, also with the descriptor of a file in memory |
