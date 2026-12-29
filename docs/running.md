# Running a program

`tailjump run` executes a program inside the emulator and says how it ended, what it wrote and what it asked for in vain. The program never runs on the host: each of its instructions is interpreted, and its system calls are answered from the state of the emulator.

```sh
./dev.sh target/release/tailjump run samples/out/hello-asm
```

```text
file         samples/out/hello-asm
confinement  Landlock and seccomp
outcome      exited with code 0
instructions 8

output
  stdout  hello from tailjump

system calls: 2
  0x401016  write(fd=1, buf="hello from tailjump\x0a", count=20) = 20
  0x40101f  exit(status=0)
```

[Traces and coverage](tracing.md) have a page of their own.

## What runs today

Static programs in C and in assembly, plain or packed with UPX, that do not use x87. The instructions and the system calls are in [a list made from the code](support/x86-64-linux.md), which `tailjump support` also prints.

What `samples/run.sh` finds in each kind of sample:

| Sample | How it ends today | What is missing |
| --- | --- | --- |
| Assembly, C without a C library, and C with musl, all static | Exits with the same code and output as on a real processor | |
| The same, packed with UPX 3.96, 4.2.4, 5.0.0 or 5.3.1 | It unpacks itself, and exits with the same code and output as on a real processor. [`tailjump unpack`](unpacking.md) rebuilds it | |
| C with glibc, static | The same. They ask for `rseq`, which does not exist here, and go on without it. With `--strict-syscalls` they stop there. With `LANG=C.UTF-8` they stop at `pminub`, exit code 6 | `rseq`, `pminub` |
| The programs of UPX themselves, packed by their authors | The same. Since 4.2.4 they calculate their progress with floating-point numbers | |
| `float.c`, which prints a floating-point number | Stops at the first instruction of x87, exit code 6: `fld` with musl, and `fnstcw` with glibc | x87, which 1.0 does not have |
| Dynamically linked | Does not start, exit code 6 | The interpreter |
| The same, packed with UPX | Exits with code 127, which is what the stub does when it cannot open the interpreter. [`tailjump unpack`](unpacking.md#how-a-dynamic-program-is-unpacked) rebuilds it | The interpreter |
| C with glibc, static and position-independent | Stops at `paddq`, exit code 6, while it relocates itself | That instruction |
| Rust with the standard library, static | Its runtime calls `poll` before `main`, gets `ENOSYS` and aborts. `tgkill` does not exist here either, so it ends in a privileged instruction, killed by `SIGSEGV`. The position-independent one stops before, at `paddq` | `poll`, and what comes later was not seen |
| Go, static | Stops at `addsd`, exit code 6, after 26,639 instructions and 18 system calls, when it has asked for the memory of its heap. Its scheduler comes later, and needs threads | `addsd`, `sched_getaffinity`, and `clone` and `futex`, which 1.0 does not have |
| Shared libraries, run as if they were programs | Killed by `SIGSEGV`, or by `SIGTRAP` if they are packed. They are not meant to be started. `tailjump unpack` [calls them as a linker does](unpacking.md#how-a-library-is-unpacked) | |

The programs of glibc are few. It is less evidence than the one about musl. What stops a program does not matter for unpacking it: those of Rust and Go [are unpacked](unpacking.md#programs-in-go-in-rust-and-with-glibc) like the others.

**A program that fails after an unknown system call may only be reacting to the emulator.** A missing call returns `ENOSYS`, and many programs give up or crash then. Look at the list of unknown calls before believing an exit code or a signal. `--strict-syscalls` stops at the first one instead. The same goes for a file that does not exist for the program.

## What a program asks for

The report has the system calls with what their arguments mean, also those that the emulator does not have. This is `connect.asm`, one of the [samples](../samples/src/shellcode), with the shape of a reverse shell:

```sh
./dev.sh target/release/tailjump run --raw samples/out/raw/connect.bin
```

```text
file         samples/out/raw/connect.bin
confinement  Landlock and seccomp
outcome      asked to run another program, /bin/sh, which the emulator does not run
instructions 42
output       none

system calls: 6
  0x40000b  socket(domain=AF_INET, type=SOCK_STREAM, protocol=0) = 3
  0x40001c  connect(sockfd=3, addr=192.0.2.1:4444, addrlen=16) = -1 ENETUNREACH
  0x400024  dup2(oldfd=3, newfd=2) = -1 ENOSYS
  0x400024  dup2(oldfd=3, newfd=1) = -1 ENOSYS
  0x400024  dup2(oldfd=3, newfd=0) = -1 ENOSYS
  0x400043  execve(pathname="/bin/sh", argv=["/bin/sh", "-i"], envp=0x0)
```

That is the start of the output; the list of what the emulator does not have follows. Nothing is connected and no shell starts. The list says what the program wanted, and the name of each argument is the one of the manual of Linux. An argument that points to memory that cannot be read is `unreadable`, and one that is not described is its value. About 110 calls are described. For any other one there are the six registers.

* The JSON report has the first 64 calls with each number, up to 1024, and the number of calls. The text shows the first 50 of those. `--trace` writes all of them.
* A path is shown up to 512 bytes, and the data of a `write` or of all the pieces of a `writev` up to 64. If there is more, `...` follows. A time that the program gives is `{1 s, 500000000 ns}`. What a call writes for the program, such as a `struct stat`, is only an address.
* `execve` and `execveat` **end the run**, with code 0, since the program would be replaced by another one that the emulator does not have. The outcome has the path and the arguments. Whether the file exists is not looked at ([ADR 0025](adr/0025-describe-system-calls-and-end-at-execve.md)).

## Shellcode

`--raw` runs a file that is code and nothing else. `unpack` and `disasm` have the option too.

| What | Default | Option |
| --- | --- | --- |
| Address of the first byte, a multiple of 4096 | `0x400000` | `--base` |
| First instruction, as a distance from there | 0 | `--entry`, in `run` and `unpack` |

The memory of the code can be read, written and executed, and so can the stack. Everything else is as for a program, except for what comes from an ELF file: `AT_PHDR` is 0. The registers are zero, so shellcode that expects one of them to have its address, or a socket that is already open, does not work ([ADR 0024](adr/0024-raw-code-as-a-process-without-an-elf-file.md)).

Shellcode that decrypts itself is a packed program, and `unpack --raw` finds what it hides:

```text
file         samples/out/raw/encoded.bin
confinement  Landlock and seccomp
verdict      confirmed, the program starts at 0x40001f
packer type  I
outcome      exited with code 0
instructions 233
```

It confirms an entry point with the evidence that a program leaves when it starts. Most shellcode does not start as a program does, so `inconclusive` is a common answer for it. The report then has the candidates, and `--oep` takes one of them.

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
| `AT_HWCAP` | `0x78bfbff`, the features of the processor that the emulator says it is. `AT_HWCAP2` is 0 |
| `AT_MINSIGSTKSZ` | 2048, the constant. A real processor needs more for its registers |
| `AT_RANDOM` | 16 bytes that come from `--seed`, always the same for one seed |
| `AT_UID`, `AT_EUID`, `AT_GID`, `AT_EGID` | 1000 |

The registers are zero, except RSP, RIP and the flags.

## The processor

`cpuid` answers as an AMD Athlon 64 of the first generation: SSE2 and nothing later ([ADR 0021](adr/0021-cpuid-as-a-contract.md)). A program that executes something that this processor does not have, such as AVX, receives `SIGILL`, as it would there. If the processor has it and the emulator does not, the run stops with exit code 6.

That is the case of x87, which is out of 1.0. The C libraries print floating-point numbers with it, so `printf` with `%f` stops there. Of the operations of SSE2 with floating-point numbers, the emulator has those that the samples execute: the copy, the division, the comparison and the conversion of an integer. They round and find exceptions as MXCSR says ([ADR 0026](adr/0026-floating-point-with-integers.md)). A program with another one, such as an addition, also ends with exit code 6.

## Time and random bytes

Nothing comes from the host ([ADR 0022](adr/0022-determinism-and-the-virtual-clock.md)). Each instruction takes a nanosecond, and is one unit of `rdtsc`. The machine has been on for three hours when the program starts, since the first of January of 2026. A program that sleeps goes on at once, and all its clocks say that the time has passed.

`getrandom` gives bytes made from `--seed`, which is 0 unless it is given. Another number gives other bytes, also in `AT_RANDOM`.

## System calls

What each one does, and what it does not, is in [the list](support/x86-64-linux.md). They follow the checks of Linux in the same order, because which error goes first is visible to the program.

* **Output.** What goes to descriptors 1 and 2 is in the report, in the order in which it was written. A buffer that can be read only in part is written in part, as Linux does for a file.
* **Memory.** `mmap` chooses the same addresses as Linux without randomization. What Linux would refuse is an error for the program, and a limit of the emulator ends the run ([ADR 0017](adr/0017-errors-of-linux-and-limits-of-the-emulator.md)).
* **Files.** The program can open itself, by its path or as `/proc/self/exe`, and the files that the analyst gives with `--file GUEST=HOST`, once for each one, or with `RunOptions::files` of the library. `GUEST` is the path that the program sees and `HOST` the file of this machine, which is read once, before the program starts. All of them together can have the bytes of `--max-size`. The program never learns `HOST`, and cannot write any of them. `/proc/self/status` is made when it is opened, and says that nobody traces the program ([ADR 0028](adr/0028-files-of-proc-that-the-emulator-makes.md)). `/proc/self/auxv` is made too, with the auxiliary vector that the program got. Any other path gives `ENOENT`, and is in the report. `memfd_create` makes files in the memory of the emulator, which can be written, mapped and executed.
* **The network.** A program can make a socket, as in a machine that has no network. `connect` and `sendto` fail with `ENETUNREACH`. A TCP `connect` to the machine itself, such as 127.0.0.1, fails with `ECONNREFUSED`, because nobody listens there. The report has where it wanted to go, in the arguments of each call. `Process::network` in `tailjump-linux` has it too, for a program that uses the library without descriptions.
* **Signals.** A handler is kept and given back, and never called. A program that handles its own `SIGSEGV` or `SIGTRAP` is reported as killed, and on Linux it would go on.
* **The process** has the number 4242 and one thread. Its input is empty, and its input and outputs are pipes and not a terminal.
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
| 0 | The program ran until it ended by itself, or asked for another one with `execve`. Its own exit code is in the report |
| 1 | The file could not be read, the report, the trace or the coverage could not be written, or an internal error |
| 2 | The arguments are wrong, or too long for the program, or bare code cannot be at `--base` |
| 3 | Linux would not execute the file, or would kill it while loading |
| 4 | The file is larger than `--max-size`, or needs more than the emulator gives before it starts |
| 5 | A limit was reached: instructions, time, output, memory or mappings |
| 6 | The program needs something that the emulator does not have: an instruction, a system call with `--strict-syscalls`, or an interpreter |
| 7 | Linux would have killed the program with a signal |
| 9 | This machine cannot confine tailjump, so it did not look at the file ([ADR 0033](adr/0033-confine-the-process-before-the-analysis.md)) |

8 is only for `unpack`, which uses the others in a slightly different way ([ADR 0020](adr/0020-only-an-accepted-entry-point-gives-a-file.md)). The reasons are in [ADR 0015](adr/0015-exit-codes-and-escaped-output.md).

## The report in JSON

`--format json` writes one object with the schema `tailjump.run/1`. Two runs of one file with the same arguments and options give the same bytes, in any machine, unless the time ended one of them. [`schema/run-1.schema.json`](schema/run-1.schema.json) describes it, and [`schema/unpack-1.schema.json`](schema/unpack-1.schema.json) the one of `unpack`. A later version can add fields without changing the number of the schema, so a reader ignores those that it does not know.

| Field | Contents |
| --- | --- |
| `schema` | `tailjump.run/1` |
| `format`, `os`, `arch` | `elf64`, or `raw` for bare code; `linux`; `x86-64` |
| `outcome` | An object with `kind`, and the fields of the next table |
| `instructions` | How many were executed. `null` if the time ended the run, because the number would change each time |
| `output` | A list of objects with `stream` (`stdout` or `stderr`) and `data`, in order. Consecutive writes to one stream are together |
| `unknown_system_calls` | `total`, and `first`: a list of objects with `address`, `number`, `name` (`null` if Linux has no such call) and `arguments` |
| `missing_files` | `total`, and `first`: a list of the paths that the program asked for and do not exist for it, with the escapes of `data` |
| `system_calls` | `total`, and `calls`: a list of objects with `index`, the place among all of them, `address`, `number`, `name`, `arguments`, `result` and `error`. An argument has `name`, `value` and `text`, which is `null` if the value says it all, `truncated` if the text has only the start, and `socket` with `family`, `address`, `port` and `path` |
| `trace`, `coverage` | What was written with `--trace` and `--cov`, or `null` |
| `confinement` | Which confinement the process of tailjump had: `landlock`, `seccomp` and `no_new_privs`. All of them are `true`, or `false` with `--no-sandbox` |

| `kind` | Fields |
| --- | --- |
| `exited` | `code` |
| `executed` | `path`, `arguments`, and `truncated` if something of them is missing |
| `killed` | `signal`, such as `SIGSEGV`; `exception`: `divide_error`, `breakpoint`, `invalid_opcode`, `stack_fault`, `general_protection`, `page_fault` or `floating_point`; `message`; `address` of the instruction, or of the next one if it was a breakpoint |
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

A program that does not start gives an object with the schema `tailjump.error/1`. Its `kind` is `refused`, `killed_while_loading`, `limit`, `arguments`, `raw_code` or `interpreter`.

In the text format, each line of the program goes after the name of its stream, with the same escapes, so it cannot pass for a line of the report. The text format does not say whether the last line ended in a line break.

## How it is checked

`cargo xtask syscall-diff` runs every static sample on the kernel, under `ptrace`, and in the emulator, to its end. It fails if anything is different:

* the registers and the stack before the first instruction, field by field;
* every system call: its number, the address it was made from, its six arguments, the strings and the bytes that they point at, its result, and what it left in memory;
* how it ends, with which code or signal.

A program that uses x87 has to do the same until it stops. The packed ones run a second time, up to the first instruction of the original program. There the registers, the stack, the map of the memory with its permissions and every byte of it have to be the same.

Only differences with a name are allowed. The table has all of them:

| What | Where |
| --- | --- |
| The user, the random bytes, the two entries about `rseq` | In the first stack |
| The announced processor: `AT_HWCAP`, `AT_HWCAP2` and `AT_MINSIGSTKSZ` | In the stack, also later. The emulator keeps its own values |
| The numbers of the process, the user, the names of `uname`, the time, the bytes of `getrandom`, the resource limits | In what a system call answers |
| The device, the inode, the user and the dates of a file | In what `stat`, `lstat` and `fstat` answer |

Except for the processor, the emulator takes the value of the kernel where one of them appears, so what the program does with it has to be the same. The address of the vDSO is hidden from the program on the kernel, because with it the program would not ask the kernel for the time.

| UPX | Packed samples | Without a difference at the original program | Static programs | Without a difference | Of them, stop at x87 | System calls to the end |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 3.96 | 67 | 67 | 55 | 55 | 2 | 1,385 |
| 4.2.4 | 125 | 125 | 113 | 113 | 2 | 2,675 |
| 5.0.0 | 125 | 125 | 113 | 113 | 2 | 3,397 |
| 5.3.1 | 175 | 175 | 153 | 153 | 2 | 4,538 |
| Not packed | | | 63 | 63 | 2 | 1,256 |

```sh
TAILJUMP_SECCOMP=unconfined ./dev.sh sh -c 'TAILJUMP_KERNEL_DIFF=1 cargo xtask syscall-diff'
```

It needs the samples (`./dev.sh samples sh samples/build.sh`) and a process without randomization, which is what the variable is for. The count includes the programs of UPX, which are distributed packed, and the programs that were written for this comparison. The packed samples include those of Go, Rust and glibc and those of the changed UPX, which are in the row of 5.3.1. Only the ones of C with musl are compared to their end, because the others need what the emulator does not have, such as `rseq`.

`samples/run.sh` runs every static sample both on the processor of the machine and in the emulator, and compares the output and the exit code. They are the same for all: 57 that are not packed, 422 that are, and the 5 programs of UPX. Those of Go and Rust and the position-independent ones with glibc are left out, because they stop before their end. Some programs were written for this: string instructions, the errors of `write`, the initial stack, two tables of system calls, most of them wrong, whose results have to be the same (131 about memory and files, and 237 about the process, the time and the network), a program that writes code and executes it, and two programs in C that use the memory, the text functions and the clocks of the library, compiled with musl and with glibc. A third one prints floating-point numbers, and has to stop at the first instruction of x87. Each program that ends is run twice more, and the two reports have to be the same. Then the script runs every sample, also the dynamic ones, and fails if one ends with a code that is not in the table above. It prints what stops each kind, and the lines that differ if an output is another one. `samples/raw.sh` checks what the report says about the shellcode. The tables leave out the calls that depend on the settings of the kernel or on the levels of its page tables.

`crates/tailjump-cli/tests/suite/run.rs` has a test for each promise of the [threat model](threat-model.md) about running. The fuzz target `syscall` makes any sequence of system calls with any argument, and checks that each one changes what it says and nothing else.
