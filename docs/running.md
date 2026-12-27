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

Static programs that need nothing of Linux but memory, their own file and an output. In practice, small programs without a C library, and the stubs of UPX. The instructions and the system calls are in [a list made from the code](support/x86-64-linux.md), which `tailjump support` also prints.

What `samples/run.sh` finds in each kind of sample:

| Sample | How it ends today | What is missing |
| --- | --- | --- |
| Assembly, and C without a C library | Exits with the same code and output as on a real processor | |
| The same, packed with UPX 3.96, 4.2.4, 5.0.0 or 5.3.1 | It unpacks itself, and exits with the same code and output as on a real processor | |
| C with musl, static | Killed by `SIGSEGV`: musl executes `hlt` on purpose when it cannot start | `arch_prctl`, the first system call it makes |
| The same, packed | It unpacks itself and gets to the original program, which ends as the one above. [`tailjump unpack`](unpacking.md) rebuilds it | `arch_prctl` |
| Dynamically linked | Does not start, exit code 6 | The interpreter |
| The same, packed with UPX | Exits with code 127, which is what the stub does when it cannot open the interpreter | The interpreter |
| Shared libraries, run as if they were programs | Killed by `SIGSEGV`, or by `SIGTRAP` if they are packed. They are not meant to be started | |

**A program that fails after an unknown system call may only be reacting to the emulator.** A missing call returns `ENOSYS`, and many programs give up or crash then, as the table shows. Look at the list of unknown calls before believing an exit code or a signal. `--strict-syscalls` stops at the first one instead. The same goes for a file that does not exist for the program.

## How the program starts

The file is loaded as the kernel does it, at the addresses of a process without randomization ([ADR 0012](adr/0012-addresses-without-randomization.md)). A stack of 8 MiB ends at `0x7ffffffff000`, with nothing in the 1 MiB below it. It has what Linux puts there, in the same order and at the same addresses:

| What | Default | Option |
| --- | --- | --- |
| The path of the program, in `AT_EXECFN` and in `/proc/self/exe` | `/home/user/program` | `--program-path` |
| Its name, `argv[0]` | The path | `--argv0` |
| Its arguments | None | After `--` |
| The environment | `SHELL`, `PWD`, `LOGNAME`, `HOME`, `LANG`, `USER` and `PATH`, of a user called `user` | `--env NAME=VALUE` adds or replaces one, `--clear-env` starts without them |

The path of the file on your machine is not there, because the program can read all of this ([ADR 0016](adr/0016-virtual-files-and-own-path.md)).

The auxiliary vector has the entries of a current kernel. These have a value that a program can recognize:

| Entry | Value |
| --- | --- |
| `AT_SYSINFO_EHDR` | 0. There is no vDSO. The addresses where it would be are reserved and cannot be read, so that everything else is where Linux puts it |
| `AT_HWCAP` | Only the bit of `cmov`, the one extension that the emulator executes. `AT_HWCAP2` is 0 |
| `AT_MINSIGSTKSZ` | 2048, the constant. A real processor needs more for its registers |
| `AT_RANDOM` | Always the same 16 bytes |
| `AT_UID`, `AT_EUID`, `AT_GID`, `AT_EGID` | 1000 |

The registers are zero, except RSP, RIP and the flags.

## System calls

What each one does, and what it does not, is in [the list](support/x86-64-linux.md). They follow the checks of Linux in the same order, because which error goes first is visible to the program.

* **Output.** What goes to descriptors 1 and 2 is in the report, in the order in which it was written. A buffer that can be read only in part is written in part, as Linux does for a file.
* **Memory.** `mmap` chooses the same addresses as Linux without randomization. What Linux would refuse is an error for the program, and a limit of the emulator ends the run ([ADR 0017](adr/0017-errors-of-linux-and-limits-of-the-emulator.md)).
* **Files.** The program can open itself, by its path or as `/proc/self/exe`, and the files that the analyst gives with `RunOptions::files` of the library. The command has no option for that yet. It cannot write any of them. Any other path gives `ENOENT`, and is in the report. `memfd_create` makes files in the memory of the emulator, which can be written, mapped and executed.
* **Any other call** returns `ENOSYS`, and is in the report with its number, its name and the six registers that can have arguments.

The first 256 unknown calls and the first 256 missing files are kept, and all are counted.

## Limits

| Limit | Default | Option |
| --- | --- | --- |
| Instructions. Each iteration of a `rep` is one | 500,000,000 | `--max-instructions` |
| Time | 60 seconds | `--timeout` |
| Bytes that the program writes | 1 MiB | `--max-output` |
| Memory that the program fills, apart from its file | 256 MiB | `max_memory` in the library |
| Mappings of the memory | 4096 | |
| Open descriptors. One more is an error for the program, as in Linux | 1024 | |
| Size of the file | 256 MiB | `--max-size` |

The time is looked at every 262,144 instructions and after each system call. It counts from the first instruction. With `--timeout 0` the program runs until the first look.

What was collected until a limit is in the report. Memory that is reserved and not touched costs nothing, so a program with a terabyte of `.bss` starts, and one that reserves a terabyte with `mmap` gets it.

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | The program ran until it ended by itself. Its own exit code is in the report |
| 1 | The file could not be read, the report could not be written, or an internal error |
| 2 | The arguments are wrong, or too long for the program |
| 3 | Linux would not execute the file, or would kill it while loading |
| 4 | The file is larger than `--max-size`, or needs more than the emulator gives before it starts |
| 5 | A limit was reached: instructions, time, output, memory or mappings |
| 6 | The program needs something that the emulator does not have: an instruction, a system call with `--strict-syscalls`, or an interpreter |
| 7 | Linux would have killed the program with a signal |

8 is only for `unpack`, which uses the others in a slightly different way ([ADR 0020](adr/0020-only-an-accepted-entry-point-gives-a-file.md)). The reasons are in [ADR 0015](adr/0015-exit-codes-and-escaped-output.md).

## The report in JSON

`--format json` writes one object with the schema `tailjump.run/1`. Two runs of one file with the same arguments and options give the same bytes, unless the time ended one of them.

| Field | Contents |
| --- | --- |
| `schema` | `tailjump.run/1` |
| `outcome` | An object with `kind`, and the fields of the next table |
| `instructions` | How many were executed. `null` if the time ended the run, because the number would change each time |
| `output` | A list of objects with `stream` (`stdout` or `stderr`) and `data`, in order. Consecutive writes to one stream are together |
| `unknown_system_calls` | `total`, and `first`: a list of objects with `address`, `number`, `name` (`null` if Linux has no such call) and `arguments` |
| `missing_files` | `total`, and `first`: a list of the paths that the program asked for and do not exist for it, with the escapes of `data` |

| `kind` | Fields |
| --- | --- |
| `exited` | `code` |
| `killed` | `signal`, such as `SIGSEGV`; `exception`: `divide_error`, `breakpoint`, `invalid_opcode`, `stack_fault`, `general_protection` or `page_fault`; `message`; `address` of the instruction, or of the next one if it was a breakpoint |
| `unsupported_instruction` | `address`, `bytes`, `mnemonic` |
| `unsupported_system_call` | The same as an element of `first` |
| `limit` | `limit`: `instructions`, `time`, `output`, `memory` or `mappings` |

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

`cargo xtask syscall-diff` runs every packed static sample on the kernel, under `ptrace`, and in the emulator, up to the first instruction of the original program. It fails if anything is different:

* the registers and the stack before the first instruction, field by field;
* every system call: its number, the address it was made from, its six arguments, the strings and the bytes that they point at, its result, and what it left in memory;
* at the original entry point, the registers, the stack, the map of the memory with its permissions, and every byte of it.

Only these differences are allowed, and only in the first stack: the user, `AT_HWCAP` and `AT_HWCAP2`, `AT_MINSIGSTKSZ`, the two entries about `rseq`, the address of the vDSO, and the random bytes. The emulator then takes the values of the kernel, so nothing is allowed after that.

| UPX | Samples | Reach the original program, on the kernel and here | Without a difference | System calls |
| --- | --- | --- | --- | --- |
| 3.96 | 49 | 49, 49 | 49 | 792 |
| 4.2.4 | 107 | 107, 107 | 107 | 1,837 |
| 5.0.0 | 107 | 107, 107 | 107 | 2,517 |
| 5.3.1 | 107 | 107, 107 | 107 | 2,517 |

```sh
TAILJUMP_SECCOMP=unconfined ./dev.sh sh -c 'TAILJUMP_KERNEL_DIFF=1 cargo xtask syscall-diff'
```

It needs the samples (`./dev.sh samples sh samples/build.sh`) and a process without randomization, which is what the variable is for. The count includes the four programs of UPX, which are distributed packed.

`samples/run.sh` runs the programs that the emulator supports both on the processor of the machine and in the emulator, and compares the output and the exit code; 153 of them are packed. Four were written for this: string instructions, the errors of `write`, the initial stack, and a table of 131 system calls about memory and files, most of them wrong, whose results have to be the same. It leaves out those that depend on the settings of the kernel or on the levels of its page tables. If an output is another one, the script prints the lines that differ. Then it runs every sample, and fails if one ends with a code that is not in the table above. It prints what stops each kind.

`crates/tailjump-cli/tests/suite/run.rs` has a test for each promise of the [threat model](threat-model.md) about running. The fuzz target `syscall` makes any sequence of system calls with any argument, and checks that each one changes what it says and nothing else.
