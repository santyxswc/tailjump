# tailjump-trace

Execution traces and coverage for the [tailjump](https://github.com/santyxswc/tailjump) emulator.

`tailjump run --trace` and `--cov` are the options that use it. [The format, its levels and how to open the coverage](https://github.com/santyxswc/tailjump/blob/main/docs/tracing.md) are documented apart.

* **Traces.** JSON Lines with the schema `tailjump.trace/1`: system calls, mappings, basic blocks and instructions, with a level that says how much there is. A trace has a limit of bytes, and says so in its last record if it reached it.
* **Hash.** SHA-256 of what the trace says, whatever the order of the members or the white space. Two runs of a program with the same options have the same one.
* **Coverage.** The basic blocks that were executed, as a drcov file for Lighthouse (IDA, Binary Ninja) and Cartographer (Ghidra). Code that a packer generated is in a module that starts where the hidden program does.

```rust
use tailjump_trace::{Checked, Last, ReadError, Reader};

/// Reads a trace, and tells whether it is whole and has the hash of the report.
fn is_the_one_of_the_report(trace: &str, hash: &str) -> Result<bool, ReadError> {
    let mut reader = Reader::default();
    for line in trace.lines() {
        reader.line(line)?;
    }
    let Checked { hash: found, end, .. } = reader.finish();
    Ok(end == Some(Last::End) && found.to_string() == hash)
}
```

The crate is `no_std` with `alloc`, depends only on `tailjump-core` and is written for hostile input: its lints deny panics, unchecked indexing and unchecked arithmetic. [`docs/design.md`](https://github.com/santyxswc/tailjump/blob/main/docs/design.md) explains the design.
