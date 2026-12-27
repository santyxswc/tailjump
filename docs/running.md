# Running a program

`tailjump run` executes a program inside the emulator and says how it ended, what it wrote and what it asked for in vain. The program never runs on the host: each of its instructions is interpreted, and its system calls are answered from the state of the emulator.

```sh
./dev.sh target/release/tailjump run samples/out/hello-asm
```

```text
file         samples/out/hello-asm
outcome      exited with code 0
instructions 8

output
  stdout  hello from tailjump
```

## What runs today

Static programs that need nothing of Linux but `write`, `exit` and `exit_group`. In practice, small programs without a C library. The instructions and the system calls are in [a list made from the code](support/x86-64-linux.md), which `tailjump support` also prints.

What does not run yet, and what `samples/run.sh` finds in each kind of sample:

| Sample | How it ends today | What is missing |
| --- | --- | --- |
| Assembly, and C without a C library | Exits with the same code and output as on a real processor | |
| C with musl, static | Killed by `SIGSEGV`: musl executes `hlt` on purpose when it cannot start | `arch_prctl`, the first system call it makes |
| Dynamically linked | Does not start, exit code 6 | The interpreter |
| Packed with UPX 3.96 | Exits with code 127, which is what its stub does on an error | `open` |
| Packed with UPX 4.2.4 | Killed by `SIGSEGV`: its stub uses the error of `mmap` as an address | `open`, `mmap` |
| Packed with UPX 5.0.0 and 5.3.1 | Killed by `SIGSEGV`: its stub executes `hlt` on an error | `memfd_create`, `open` |
| Shared libraries, run as if they were programs | Killed by `SIGSEGV`, or stopped at an `int3` if they are packed. They are not meant to be started | |

**A program that fails after an unknown system call may only be reacting to the emulator.** A missing call returns `ENOSYS`, and many programs give up or crash then, as the table shows. Look at the list of unknown calls before believing an exit code or a signal. `--strict-syscalls` stops at the first one instead.

## How the program starts

The file is loaded as the kernel does it, at the addresses of a process without randomization ([ADR 0012](adr/0012-addresses-without-randomization.md)). A stack of 8 MiB ends at `0x7ffffffff000`, with nothing in the 1 MiB below it. It has:

* the arguments: the path exactly as it was given to `tailjump`, and what follows `--`. The program can read them, so give a relative path if the full one says something about you;
* an empty environment;
* an auxiliary vector with `AT_PAGESZ`, `AT_PHDR`, `AT_PHENT`, `AT_PHNUM`, `AT_ENTRY`, `AT_RANDOM` and `AT_EXECFN`. The three about program headers are missing if no segment contains them.

This is well formed and it is not what Linux gives. The entries about the user, the processor and the vDSO are missing, and the 16 bytes at `AT_RANDOM` are always the same. A program can tell. The faithful version is planned for v0.4.

The registers are zero, except RSP and RIP.

## System calls

| Call | What it does |
| --- | --- |
| `write` | Descriptors 1 and 2 go to the report, in the order in which they were written. Any other is `EBADF`. A buffer that cannot be read is `EFAULT`; if only its start can be read, that part is written, as Linux does for a file |
| `exit`, `exit_group` | End the program. The code is the lowest 8 bits of the argument |
| Any other | Returns `ENOSYS`, and is in the report with its number, its name and the six registers that can have arguments. The first 256 are kept and all are counted |

## Limits

| Limit | Default | Option |
| --- | --- | --- |
| Instructions. Each iteration of a `rep` is one | 500,000,000 | `--max-instructions` |
| Time | 60 seconds | `--timeout` |
| Bytes that the program writes | 1 MiB | `--max-output` |
| Memory that the program fills, apart from its file | 256 MiB | `max_memory` in the library |
| Size of the file | 256 MiB | `--max-size` |

The time is looked at every 262,144 instructions and after each system call. It counts from the first instruction. With `--timeout 0` the program runs until the first look.

What was collected until a limit is in the report. Memory that is reserved and not touched costs nothing, so a program with a terabyte of `.bss` starts.

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | The program ran until it ended by itself. Its own exit code is in the report |
| 1 | The file could not be read, the report could not be written, or an internal error |
| 2 | The arguments are wrong, or too long for the program |
| 3 | Linux would not execute the file, or would kill it while loading |
| 4 | The file is larger than `--max-size`, or needs more than the emulator gives before it starts |
| 5 | A limit was reached: instructions, time, output or memory |
| 6 | The program needs something that the emulator does not have: an instruction, a system call with `--strict-syscalls`, or an interpreter |
| 7 | Linux would have killed the program with a signal |

8 is reserved for the unpacker, for when it finds no original entry point. The reasons are in [ADR 0015](adr/0015-exit-codes-and-escaped-output.md).

## The report in JSON

`--format json` writes one object with the schema `tailjump.run/1`. Two runs of one file with the same arguments and options give the same bytes, unless the time ended one of them.

| Field | Contents |
| --- | --- |
| `schema` | `tailjump.run/1` |
| `outcome` | An object with `kind`, and the fields of the next table |
| `instructions` | How many were executed. `null` if the time ended the run, because the number would change each time |
| `output` | A list of objects with `stream` (`stdout` or `stderr`) and `data`, in order. Consecutive writes to one stream are together |
| `unknown_system_calls` | `total`, and `first`: a list of objects with `address`, `number`, `name` (`null` if Linux has no such call) and `arguments` |

| `kind` | Fields |
| --- | --- |
| `exited` | `code` |
| `killed` | `signal`, such as `SIGSEGV`; `exception`: `divide_error`, `invalid_opcode`, `stack_fault`, `general_protection` or `page_fault`; `message`; `address` of the instruction |
| `unsupported_instruction` | `address`, `bytes`, `mnemonic` |
| `unsupported_system_call` | The same as an element of `first` |
| `limit` | `limit`: `instructions`, `time`, `output` or `memory` |

`data` is text in which every byte that is not printable, and the backslash, is `\xNN`. In JSON the backslash is doubled, so a line break is `\\x0a`. No byte is lost. To get the original bytes, replace each `\xNN` with its byte and encode the rest as UTF-8:

```python
import json, re, sys

for piece in json.load(sys.stdin)["output"]:
    data = piece["data"].encode()
    data = re.sub(rb"\\x([0-9a-f]{2})", lambda m: bytes([int(m[1], 16)]), data)
    print(piece["stream"], data)
```

A program that does not start gives an object with the schema `tailjump.error/1`. Its `kind` is `refused`, `killed_while_loading`, `limit`, `arguments` or `interpreter`.

In the text format, each line of the program goes after the name of its stream, with the same escapes, so it cannot pass for a line of the report. The text format does not say whether the last line ended in a line break.

## How it is checked

`samples/run.sh` runs the programs that the emulator supports both on the processor of the machine and in the emulator, and compares the output and the exit code. Three of them were written for this: string instructions, the errors of `write`, and the initial stack. Then it runs every sample, and fails if one ends with a code that is not in the table above. It prints what stops each kind.

`crates/tailjump-cli/tests/suite/run.rs` has a test for each promise of the [threat model](threat-model.md) about running. The fuzz target `syscall` makes any system call with any argument.
