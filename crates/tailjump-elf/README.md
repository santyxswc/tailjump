# tailjump-elf

A strict ELF64 parser for x86-64 that accepts exactly what the Linux kernel's loader accepts.

The parser reads the file header and the program header table, and nothing else. A file with a destroyed section table, a wrong class byte or overlapping headers still runs on Linux, so it still parses here. The parser keeps three results apart:

| Result | Meaning on Linux |
| --- | --- |
| `Refusal` | `execve` returns an error |
| `LoadFailure` | `execve` accepts the file and the process dies while it is mapped |
| `Anomaly` | A field is malformed and the kernel ignores it |

```rust
use tailjump_elf::{LoadLimits, parse};

fn describe(file: &[u8]) {
    match parse(file) {
        Err(refusal) => println!("{}: {refusal}", refusal.errno()),
        Ok(elf) => {
            if let Err(failure) = elf.load_check(&LoadLimits::default()) {
                println!("killed while loading: {failure}");
            }
            for anomaly in elf.anomalies() {
                println!("anomaly: {anomaly}");
            }
        }
    }
}
```

`write` does the opposite: it makes a file from its headers and the contents of its segments. The result is always the same for the same input, and it is an error if two parts disagree about a byte or if the file would be larger than a limit.

The crate is `no_std` with `alloc`, has no dependencies and is written for hostile input: its lints deny panics, unchecked indexing and unchecked arithmetic. The list of checks and the kernel functions they come from is in [`docs/elf-loading.md`](https://github.com/santyxswc/tailjump/blob/main/docs/elf-loading.md).
