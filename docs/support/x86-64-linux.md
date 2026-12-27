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
| `dec` | `dec` |
| `div` | `div` |
| `endbr64` | `endbr64` |
| `hlt` | `hlt` |
| `imul` | `imul` |
| `inc` | `inc` |
| `jcc` | `jo`, `jno`, `jb`, `jae`, `je`, `jne`, `jbe`, `ja`, `js`, `jns`, `jp`, `jnp`, `jl`, `jge`, `jle`, `jg` |
| `jmp` | `jmp` |
| `lea` | `lea` |
| `leave` | `leave` |
| `lods` | `lods` |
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
| `xchg` | `xchg` |
| `xor` | `xor` |

## System calls

Any other one returns `ENOSYS` and is in the report, or ends the run with `--strict-syscalls`.

| Number | Name | What it does |
| ---: | --- | --- |
| 1 | `write` | descriptors 1 and 2, whose output is captured; the others are not open |
| 60 | `exit` | ends the program, which has one thread |
| 231 | `exit_group` | ends the program |
