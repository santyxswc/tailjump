# tailjump

Inspects x86-64 ELF files the way the Linux kernel sees them, and looks for signs that they are packed. It never executes the file.

This is the library behind the [`tailjump`](https://github.com/santyxswc/tailjump) command. Version 0.1 has one operation:

```rust
use tailjump::{Rejected, Verdict, inspect};

fn describe(file: &[u8]) -> Result<(), Rejected> {
    let inspection = inspect(file)?;
    if let Verdict::KilledWhileLoading { reason } = &inspection.verdict {
        println!("the kernel would kill it: {}", reason.message);
    }
    for indicator in &inspection.indicators {
        println!("{}: {}", indicator.kind, indicator.message);
    }
    Ok(())
}
```

`Inspection` implements `serde::Serialize` and serializes to the report with the schema `tailjump.info/1`. In that report:

* 64-bit values of the file are strings in hexadecimal, because many JSON readers round large numbers. Counts, indexes and the size of the file are numbers.
* Text that comes from the file is escaped: every byte that is not printable, and the backslash, appears as `\xNN`.
* `kind` is stable and meant for programs. `message` is meant for people and can change.

## Indicators

They are evidence that a file may be packed, and never a conclusion. Ordinary programs show some of them, and a packer can avoid all of them.

| `kind` | Reported when |
| --- | --- |
| `no_section_table` | The file declares no sections |
| `high_entropy` | A loadable segment has 7.2 bits of entropy per byte or more |
| `writable_and_executable` | A loadable segment is both writable and executable |
| `upx_magic` | The bytes `UPX!` are somewhere in the file |
| `entry_in_last_segment` | There are several loadable segments and the entry point is in the one with the highest address |
