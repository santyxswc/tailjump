# tailjump-unpack-elf

What the [tailjump](https://github.com/santyxswc/tailjump) unpacker knows of ELF files and Linux programs. [`tailjump-unpack`](https://crates.io/crates/tailjump-unpack) finds where a packed program starts without knowing any file format, and this crate adds what one says.

**Evidence** that a program starts at an address, in `strategies()`:

| Signal | What it means |
| --- | --- |
| `start_stack` | RSP points to the arguments, the environment and the auxiliary vector |
| `auxiliary_entry` | `AT_ENTRY` has the address, and the file started somewhere else |
| `header_entry` | There is an ELF header in memory whose entry point is the address |
| `start_code` | The code starts as `_start` does |

**Evidence** that the initialization of a shared library starts at an address, in `library_strategies()`:

| Signal | What it means |
| --- | --- |
| `library_call` | The registers have the arguments that a dynamic linker gives |
| `library_header` | The stack of the packer has other headers of this library, and the address is code of it |

**Rebuilders** that make a file from the dump:

* `ReuseHeader` writes the ELF header that the program has in memory, after checking that it describes the memory. Each loaded segment is what was in memory, byte by byte.
* `SynthesizeHeader` makes a header with a segment for each mapping. It needs nothing of the original one, and what is left of the packer is in the file too.
* `RebuildLibrary` makes a library, with the headers that the packer has in its stack and the initialization where it was called.

The first two write zeros over the trampoline that led to the program. What is not in memory, such as the section table and the symbols, cannot be recovered.

```rust
use tailjump_unpack::Config;
use tailjump_unpack::session::{Dumped, Session};
use tailjump_unpack_elf::{RebuildError, ReuseHeader, SynthesizeHeader, strategies};

/// How to analyse a Linux program.
fn config() -> Config {
    Config { strategies: strategies(), ..Config::default() }
}

/// Makes a file, with the original header if it is there.
fn rebuild(session: &Session<Dumped>) -> Result<Vec<u8>, RebuildError> {
    let limit = 64 << 20;
    session
        .rebuild(&ReuseHeader { limit })
        .or_else(|_| session.rebuild(&SynthesizeHeader { limit }))
}
```

The dump is as hostile as the sample. The crate is `no_std` with `alloc`, and its lints deny panics, unchecked indexing and unchecked arithmetic.
