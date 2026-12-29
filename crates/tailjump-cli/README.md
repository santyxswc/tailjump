# tailjump-cli

The `tailjump` command. It inspects, disassembles and unpacks x86-64 ELF files for Linux, and runs them inside an emulator. They never run on the host.

```text
tailjump info <FILE> [--format text|json] [--max-size BYTES]
tailjump disasm <FILE> [--format text|json] [--max-size BYTES]
                [--start-address ADDR | --entry] [--stop-address ADDR]
                [--max-instructions COUNT] [--raw [--base ADDR]]
tailjump run <FILE> [--format text|json] [--max-size BYTES]
             [--max-instructions COUNT] [--timeout SECONDS] [--max-output BYTES]
             [--seed NUMBER] [--strict-syscalls] [--program-path PATH]
             [--argv0 NAME] [--env NAME=VALUE]... [--clear-env]
             [--raw [--base ADDR] [--entry OFFSET]]
             [--trace TRACE [--trace-detail calls|blocks|instructions] [--max-trace BYTES]]
             [--cov COVERAGE] [--file GUEST=HOST]... [-- ARGS...]
tailjump unpack <FILE> [-o OUT] [--report REPORT] [--oep ADDR]
                [--lookahead COUNT] [the options of run] [-- ARGS...]
tailjump support [--format md|json]
tailjump doctor [--json]
```

`info`, `disasm`, `run` and `unpack` also have `--no-sandbox`, which is explained [below](#confinement).

`info` shows the headers, what the kernel would do with the file, the malformed fields that the kernel ignores, and whether the file looks packed, with the evidence. The verdict `runs` means that the kernel would load the file and start it. It does not mean that the program works, and nothing in the report says that a file is harmless.

The line `packing` says `packed`, `inconclusive` or `not packed`. It is a heuristic: [this document](https://github.com/santyxswc/tailjump/blob/main/docs/triage.md) says what it looks at and how it fails. The line `packer` appears when the file has the marks of UPX, which are easy to forge.

`--max-size` is 256 MiB unless it is given. The limit applies while reading, so a file that grows or a device such as `/dev/zero` cannot exhaust the memory.

`disasm` lists the instructions of the executable memory of the file, as the kernel would map it. Addresses are those of memory, with the load bias of a position-independent file, and are given in decimal or in hexadecimal with `0x`. The listing starts at `--start-address`, or at the entry point with `--entry`, and ends before `--stop-address`. A `!` marks the instructions that the emulator does not execute yet. Zeros that reach the end of a page are one line and not thousands of instructions. It is a linear sweep: data inside code is shown as instructions. [This document](https://github.com/santyxswc/tailjump/blob/main/docs/disassembly.md) explains it and compares it with `objdump`.

`--max-instructions` is ten million unless it is given. A listing that reaches it ends there, says so, and exits with 5.

`run` executes a static program and reports how it ended, what it wrote and what it asked the kernel for: each system call with its paths, flags and network addresses, and which of those calls and files do not exist in the emulator. It stops after 500 million instructions, 60 seconds or 1 MiB of output unless other limits are given. The program receives what follows `--`, and sees `/home/user/program` as its path unless `--program-path` or `--argv0` say something else. Static programs in C run to their end, also packed with UPX, unless they use x87, as those that print floating-point numbers do. The time and the random bytes that they see are always the same: `--seed` gives other bytes. [This document](https://github.com/santyxswc/tailjump/blob/main/docs/running.md) says what runs, and describes the report.

`unpack` runs a packed program inside the emulator, finds where the original one starts, and writes it to `-o` as a new file. It says why it chose that address, and what the other candidates were. Without `-o` it only reports.

* **The new file is the program that was hidden.** If that was malware, this is malware. It is created for its owner only and without permission to execute. A file or a link that exists is never replaced.
* **There is a file only if the entry point is confirmed.** Otherwise the report has the best candidate and what is missing, and the exit code is 8. `--oep` takes an address of the analyst instead, which can be that one.
* `--report` writes the report in JSON to another new file.
* The analysis goes on after the original program starts, inside the emulator, to see what happens. It ends with the program, at a limit, or after `--lookahead` instructions without new code, 200 million unless it is given. That the program fails there does not change what was found.

[This document](https://github.com/santyxswc/tailjump/blob/main/docs/unpacking.md) has the method, what it unpacks and what it does not, and the report. It works with static programs and with dynamically linked ones. Those are unpacked up to the moment in which their dynamic linker would start, which never does: the verdict is `handed off`, and the report has the entry point of the program and that of the linker. If the linker is not given with `--file`, a stand-in that does nothing takes its place. A shared library is started as a dynamic linker does it, by calling its `DT_INIT`. The file says if it is one, and `--as library` or `--as program` says it instead.

`--file GUEST=HOST` lets the program open the file `HOST` of this machine with the name `GUEST`, as in `--file /lib64/ld-linux-x86-64.so.2=ld.so`. It can be repeated. The files are read once, before the program starts, and all of them together cannot be larger than `--max-size`. The program cannot open any other.

`--raw` says that the file is bare code, such as shellcode, and not an executable. It goes to `0x400000` unless `--base` says something else, and starts at its first byte or at `--entry` bytes from there. If a program asks for another one with `execve`, the run ends there and the report says which one.

`--trace` writes what the program does to a new file, one JSON object in each line: its system calls, the changes of its memory, and each block of code the first time that it runs. `--trace-detail` chooses less or more. The file is cut at `--max-trace`, 64 MiB unless it is given, and its last record says so. `--cov` writes the code that was executed in the format of drcov, which Lighthouse and Cartographer read. `unpack` has these options too, and its coverage has the rebuilt program. [This document](https://github.com/santyxswc/tailjump/blob/main/docs/tracing.md) has the format and how to open the coverage. Both files are created as those of `unpack`: only for their owner, and never in the place of another one.

`support` lists the instructions and the system calls that the emulator has.

`doctor` says whether this machine can confine the program: the version of the kernel, that of Landlock and what it controls, seccomp, and what each command would do. It only reports, and its exit code is always 0. `--json` writes an object with the schema `tailjump.doctor/1`.

## Confinement

The four commands that look at a hostile file confine themselves first, with Landlock and seccomp. They read the file and those of `--file`, make the new files without a name, and give up the rest: from there the process cannot open a file, connect to something or start a program, and a system call that it does not need ends it with `SIGSYS`, which a shell shows as 159. That is for a sample that finds an error in the emulator. One that does not find any has no way out in the first place.

* **Without confinement there is no analysis.** If the kernel cannot do it, the exit code is 9 and nothing is looked at. Landlock is in Linux since 5.13, and can be disabled there. Some containers forbid it.
* `--no-sandbox` goes on without any confinement. Use it only in a machine that can be lost. It is the only way outside of Linux. The report says which confinement there was.
* A new file appears with its name when it is complete. If the program is killed, there is none, and that includes the trace. With `--no-sandbox` the trace has its name from the start.
* The new files need a file system with `O_TMPFILE`, as ext4, XFS, Btrfs and tmpfs are. If it does not have it, as NFS, the command says so before the analysis.

## Output

`--format json` writes one object with the schema `tailjump.info/1`, described in the [library](https://github.com/santyxswc/tailjump/tree/main/crates/tailjump). `disasm` writes one object in each line, with the schema `tailjump.disasm/1` in the first one. `run` writes one object with the schema `tailjump.run/1`, `unpack` one with `tailjump.unpack/1`, and `support` one with `tailjump.support/1`. The [schemas](https://github.com/santyxswc/tailjump/tree/main/docs/schema) of `run`, `unpack`, `doctor` and the trace are in the repository. If there is no result, the object has the schema `tailjump.error/1`:

```json
{
  "schema": "tailjump.error/1",
  "kind": "refused",
  "errno": "ENOEXEC",
  "message": "e_machine is 40 and not 62 (x86-64)"
}
```

`kind` is `refused` for a file that the kernel does not execute, and only then there is an `errno`. `disasm` has four more: `killed_while_loading`, `limit` when the image exceeds a limit of the loader, and `entry_not_executable` when `--entry` is given and the entry point is not in executable memory; and `raw_code`. `run` and `unpack` have `killed_while_loading`, `limit`, `arguments` when they are too long for a program, `raw_code` when bare code cannot be where it was asked, and `interpreter` when the file is dynamically linked.

Every other error is one line on the standard error that starts with `tailjump: `. Bytes that a terminal could interpret are written as `\xNN` in all the output, so a file cannot send control sequences to the terminal or add lines to the report.

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | `info` described the file, even if the kernel would kill it while loading. `disasm` listed everything that was asked. In `run`, the program ran until it ended by itself, or asked for another one; its own exit code is in the report. `unpack` found the original program and rebuilt it, also if it failed afterwards |
| 1 | The input could not be read, the output could not be written, a file that `run` or `unpack` has to create exists already, or an internal error |
| 2 | The arguments are wrong, or too long for the program that `run` or `unpack` starts, or bare code cannot be at `--base` |
| 3 | The input was refused: it is not a program that Linux would execute on x86-64. In `disasm`, `run` and `unpack`, also a file that the kernel would kill while loading, and in `disasm` `--entry` with an entry point outside executable memory |
| 4 | A limit was exceeded: the input is larger than `--max-size`, or its image exceeds a limit of the loader |
| 5 | The listing of `disasm` is not complete: it reached `--max-instructions` or the fixed limit of pages of zeros. In `run`, the program reached a limit of instructions, time, output, memory or mappings. In `unpack`, the start is accepted and no file can be made: the original program does not fit in the limits of a file, or the original headers of a library were not found or contradict each other |
| 6 | `run` needs something that the emulator does not have: an instruction, a system call with `--strict-syscalls`, or the interpreter of a dynamically linked program. `unpack` ends with it only for the interpreter |
| 7 | In `run`, the program did something for which Linux would kill it |
| 8 | In `unpack`, no original entry point was confirmed, or execution did not arrive at the one of `--oep`. There is a report and no file |
| 9 | This machine cannot confine the program, so it did not look at the file. `tailjump doctor` says what is missing |

`info` and `disasm` differ on a file that the kernel kills while loading. `info` describes the file, and that it would be killed is part of the description. `disasm` shows the memory of the process, and there is none.

A reader that closes the pipe early, as in `tailjump info FILE | head -1`, does not change the exit code.
