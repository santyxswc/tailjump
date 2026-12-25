# tailjump-cli

The `tailjump` command. It inspects and disassembles x86-64 ELF files for Linux. It never executes them.

```text
tailjump info <FILE> [--format text|json] [--max-size BYTES]
tailjump disasm <FILE> [--format text|json] [--max-size BYTES]
                [--start-address ADDR | --entry] [--stop-address ADDR]
                [--max-instructions COUNT]
```

`info` shows the headers, what the kernel would do with the file, the malformed fields that the kernel ignores, and whether the file looks packed, with the evidence. The verdict `runs` means that the kernel would load the file and start it. It does not mean that the program works, and nothing in the report says that a file is harmless.

The line `packing` says `packed`, `inconclusive` or `not packed`. It is a heuristic: [this document](https://github.com/santyxswc/tailjump/blob/main/docs/triage.md) says what it looks at and how it fails. The line `packer` appears when the file has the marks of UPX, which are easy to forge.

`--max-size` is 256 MiB unless it is given. The limit applies while reading, so a file that grows or a device such as `/dev/zero` cannot exhaust the memory.

`disasm` lists the instructions of the executable memory of the file, as the kernel would map it. Addresses are those of memory, with the load bias of a position-independent file, and are given in decimal or in hexadecimal with `0x`. The listing starts at `--start-address`, or at the entry point with `--entry`, and ends before `--stop-address`. A `!` marks the instructions that the emulator does not execute yet. Zeros that reach the end of a page are one line and not thousands of instructions. It is a linear sweep: data inside code is shown as instructions. [This document](https://github.com/santyxswc/tailjump/blob/main/docs/disassembly.md) explains it and compares it with `objdump`.

`--max-instructions` is ten million unless it is given. A listing that reaches it ends there, says so, and exits with 5.

## Output

`--format json` writes one object with the schema `tailjump.info/1`, described in the [library](https://github.com/santyxswc/tailjump/tree/main/crates/tailjump). `disasm` writes one object in each line, with the schema `tailjump.disasm/1` in the first one. If there is no result, the object has the schema `tailjump.error/1`:

```json
{
  "schema": "tailjump.error/1",
  "kind": "refused",
  "errno": "ENOEXEC",
  "message": "e_machine is 40 and not 62 (x86-64)"
}
```

`kind` is `refused` for a file that the kernel does not execute, and only then there is an `errno`. `disasm` has three more: `killed_while_loading`, `limit` when the image exceeds a limit of the loader, and `entry_not_executable` when `--entry` is given and the entry point is not in executable memory.

Every other error is one line on the standard error that starts with `tailjump: `. Bytes that a terminal could interpret are written as `\xNN` in all the output, so a file cannot send control sequences to the terminal or add lines to the report.

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | `info` described the file, even if the kernel would kill it while loading. `disasm` listed everything that was asked |
| 1 | The input could not be read, the output could not be written, or an internal error |
| 2 | The arguments are wrong |
| 3 | The input was refused: it is not a program that Linux would execute on x86-64. In `disasm`, also a file that the kernel would kill while loading, and `--entry` with an entry point outside executable memory |
| 4 | A limit was exceeded: the input is larger than `--max-size`, or its image exceeds a limit of the loader |
| 5 | The listing of `disasm` is not complete: it reached `--max-instructions` or the fixed limit of pages of zeros |

The two commands differ on a file that the kernel kills while loading. `info` describes the file, and that it would be killed is part of the description. `disasm` shows the memory of the process, and there is none.

A reader that closes the pipe early, as in `tailjump info FILE | head -1`, does not change the exit code.
