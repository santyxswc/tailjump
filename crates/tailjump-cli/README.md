# tailjump-cli

The `tailjump` command. It inspects x86-64 ELF files for Linux. It never executes them.

```text
tailjump info <FILE> [--format text|json] [--max-size BYTES]
```

`info` shows the headers, what the kernel would do with the file, the malformed fields that the kernel ignores, and whether the file looks packed, with the evidence. The verdict `runs` means that the kernel would load the file and start it. It does not mean that the program works, and nothing in the report says that a file is harmless.

The line `packing` says `packed`, `inconclusive` or `not packed`. It is a heuristic: [this document](https://github.com/santyxswc/tailjump/blob/main/docs/triage.md) says what it looks at and how it fails. The line `packer` appears when the file has the marks of UPX, which are easy to forge.

`--max-size` is 256 MiB unless it is given. The limit applies while reading, so a file that grows or a device such as `/dev/zero` cannot exhaust the memory.

## Output

`--format json` writes one object with the schema `tailjump.info/1`, described in the [library](https://github.com/santyxswc/tailjump/tree/main/crates/tailjump). If the input is refused, the object has the schema `tailjump.error/1`:

```json
{
  "schema": "tailjump.error/1",
  "kind": "refused",
  "errno": "ENOEXEC",
  "message": "e_machine is 40 and not 62 (x86-64)"
}
```

Every other error is one line on the standard error that starts with `tailjump: `. Bytes that a terminal could interpret are written as `\xNN` in all the output, so a file cannot send control sequences to the terminal or add lines to the report.

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | The file was described, even if the kernel would kill it while loading |
| 1 | The input could not be read, the output could not be written, or an internal error |
| 2 | The arguments are wrong |
| 3 | The input was refused: it is not a program that Linux would execute on x86-64 |
| 4 | A limit was exceeded: the input is larger than `--max-size` |

A reader that closes the pipe early, as in `tailjump info FILE | head -1`, does not change the exit code.
