# What the emulator executes

`tailjump support` prints this list, which is made from the code of the emulator.

## Instructions

They are the integer forms with registers of 8 to 64 bits. A form with vector registers, such as the `movsd` that copies a floating-point number, is another instruction. A program that reaches an instruction that is not here stops there.

| Name | Members |
| --- | --- |
| `adc` | `adc` |
| `add` | `add` |
| `and` | `and` |
| `bsf` | `bsf` |
| `bswap` | `bswap` |
| `bt` | `bt` |
| `call` | `call` |
| `cdqe` | `cdqe` |
| `cld` | `cld` |
| `cmovcc` | `cmovo`, `cmovno`, `cmovb`, `cmovae`, `cmove`, `cmovne`, `cmovbe`, `cmova`, `cmovs`, `cmovns`, `cmovp`, `cmovnp`, `cmovl`, `cmovge`, `cmovle`, `cmovg` |
| `cmp` | `cmp` |
| `cmps` | `cmps` |
| `dec` | `dec` |
| `div` | `div` |
| `endbr64` | `endbr64` |
| `hlt` | `hlt` |
| `imul` | `imul` |
| `inc` | `inc` |
| `int3` | `int3` |
| `jcc` | `jo`, `jno`, `jb`, `jae`, `je`, `jne`, `jbe`, `ja`, `js`, `jns`, `jp`, `jnp`, `jl`, `jge`, `jle`, `jg` |
| `jmp` | `jmp` |
| `lea` | `lea` |
| `leave` | `leave` |
| `lods` | `lods` |
| `loop` | `loop` |
| `mov` | `mov` |
| `movs` | `movs` |
| `movsx` | `movsx` |
| `movzx` | `movzx` |
| `mul` | `mul` |
| `neg` | `neg` |
| `nop` | `nop` |
| `not` | `not` |
| `or` | `or` |
| `pop` | `pop` |
| `push` | `push` |
| `ret` | `ret` |
| `sar` | `sar` |
| `sbb` | `sbb` |
| `scas` | `scas` |
| `setcc` | `seto`, `setno`, `setb`, `setae`, `sete`, `setne`, `setbe`, `seta`, `sets`, `setns`, `setp`, `setnp`, `setl`, `setge`, `setle`, `setg` |
| `shl` | `shl` |
| `shld` | `shld` |
| `shr` | `shr` |
| `shrd` | `shrd` |
| `std` | `std` |
| `stos` | `stos` |
| `sub` | `sub` |
| `syscall` | `syscall` |
| `test` | `test` |
| `ud2` | `ud2` |
| `xchg` | `xchg` |
| `xor` | `xor` |

## System calls

Any other one returns `ENOSYS` and is in the report, or ends the run with `--strict-syscalls`.

| Number | Name | What it does |
| ---: | --- | --- |
| 0 | `read` | files; the standard input is empty |
| 1 | `write` | the two outputs, which are captured, and memfds |
| 2 | `open` | the program, `/proc/self/exe` and the files that were given, to read; nothing else exists |
| 3 | `close` | any descriptor |
| 8 | `lseek` | files, from the start, the position and the end; not SEEK_DATA and SEEK_HOLE |
| 9 | `mmap` | anonymous memory, files and memfds; without huge pages, and a mapping with MAP_GROWSDOWN does not grow |
| 10 | `mprotect` | complete, except PROT_GROWSDOWN and PROT_GROWSUP |
| 11 | `munmap` | complete |
| 12 | `brk` | complete |
| 17 | `pread64` | files |
| 26 | `msync` | only checks its arguments: a shared mapping and its file are always equal |
| 60 | `exit` | ends the program, which has one thread |
| 77 | `ftruncate` | memfds |
| 89 | `readlink` | `/proc/self/exe`, which gives the path of the program |
| 231 | `exit_group` | ends the program |
| 257 | `openat` | as `open`; no descriptor is a directory |
| 319 | `memfd_create` | without huge pages; the seals are accepted and there is no call to use them |
