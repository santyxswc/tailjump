# tailjump

Inspects x86-64 ELF files the way the Linux kernel sees them, looks for signs that they are packed, disassembles them, runs them inside an emulator, and unpacks them there. The file never runs on the host.

This is the library behind the [`tailjump`](https://github.com/santyxswc/tailjump) command. It has four operations. `inspect` describes a file:

```rust
use tailjump::{Rejected, Verdict, inspect};

fn describe(file: &[u8]) -> Result<(), Rejected> {
    let inspection = inspect(file)?;
    if let Verdict::KilledWhileLoading { reason } = &inspection.verdict {
        println!("the kernel would kill it: {}", reason.message);
    }
    println!("packing: {}", inspection.packing.message);
    for sign in &inspection.packing.evidence {
        println!("{}: {}", sign.kind, sign.message);
    }
    Ok(())
}
```

`Inspection` implements `serde::Serialize` and serializes to the report with the schema `tailjump.info/1`. In that report:

* 64-bit values of the file are strings in hexadecimal, because many JSON readers round large numbers. Counts, indexes and the size of the file are numbers.
* Text that comes from the file is escaped: every byte that is not printable, and the backslash, appears as `\xNN`.
* `kind` is stable and meant for programs. `message` is meant for people and can change.

`Program` maps a file as the kernel does and disassembles its executable memory. The lines come one at a time and are not stored:

```rust
use tailjump::{Line, NoListing, Program, SweepOptions};

fn list(file: &[u8]) -> Result<(), NoListing> {
    let program = Program::load(file)?;
    let options = SweepOptions {
        start: Some(program.executable_entry()?),
        max_instructions: 100,
        ..SweepOptions::default()
    };
    let mut sweep = program.sweep(&options);
    for line in &mut sweep {
        if let Line::Instruction { address, text, .. } = line {
            println!("{address} {text}");
        }
    }
    if sweep.summary().stopped_by.is_some() {
        println!("there is more");
    }
    Ok(())
}
```

It is a linear sweep. What that means, and how it compares with `objdump`, is in [the disassembly document](https://github.com/santyxswc/tailjump/blob/main/docs/disassembly.md).

`ImageSummary`, `Line` and `Summary` serialize to the records of the schema `tailjump.disasm/1`. Each one is an object with a field `record`:

| `record` | Fields |
| --- | --- |
| `image` | `schema`, `entry` and `load_bias`. It is the first one |
| `mapping` | `start`, `end`, `permissions`, `file_offset` (`null` if it is not from the file) and `file_size`, the bytes that come from the file |
| `instruction` | `address`, `bytes`, `text`, and `supported`, which says whether the emulator represents it |
| `data` | `address` and `bytes`: one byte that does not start an instruction |
| `skipped` | `address`, `size` and `reason`: `zeros`, at least 16 up to the end of a page or of the range, or whole pages; or `beyond_file`, past the end of the file |
| `summary` | `instructions`, `unsupported`, `undecodable`, `skipped`, `unsupported_mnemonics` and `stopped_by`: `null`, `max_instructions` or `zero_pages`. It is the last one |

`run` executes a static program inside the emulator:

```rust
use tailjump::{NoRun, Outcome, RunOptions, run};

fn execute(file: &[u8]) -> Result<(), NoRun> {
    let options = RunOptions {
        max_instructions: 1_000_000,
        ..RunOptions::default()
    };
    let result = run(file, &options)?;
    if let Outcome::Exited { code } = result.outcome {
        println!("it ended with code {code}");
    }
    for piece in &result.output {
        // Escaped. `piece.data.as_bytes()` has the bytes.
        println!("{}: {}", piece.stream, piece.data);
    }
    Ok(())
}
```

`Run` serializes to the report with the schema `tailjump.run/1`, described in [the document about running](https://github.com/santyxswc/tailjump/blob/main/docs/running.md) with what runs and what does not. `support` lists the instructions and the system calls that the emulator has, and serializes to `tailjump.support/1`.

`unpack` runs a packed program until the original one is in memory, and makes a file of it:

```rust
use tailjump::{NoRun, UnpackOptions, UnpackVerdict, unpack};

fn original(file: &[u8]) -> Result<Option<Vec<u8>>, NoRun> {
    let result = unpack(file, &UnpackOptions::default())?;
    if let UnpackVerdict::Confirmed { address, .. } = result.verdict {
        println!("it starts at {address}");
    }
    // Live code. There is none if the entry point is not confirmed.
    Ok(result.file.map(|file| file.contents))
}
```

`Unpacking` serializes to the report with the schema `tailjump.unpack/1`, described in [the document about unpacking](https://github.com/santyxswc/tailjump/blob/main/docs/unpacking.md#the-report-in-json) with the method, the results and how it fails.

`unpack` calls the initialization of a file that can only be a shared library, and starts any other as a program. `unpack_as` takes a `StartAs` that says which one it is.

`run_with`, `unpack_with` and `unpack_as` also take an `Observation`: where to write a trace, how much it has, and whether to collect the code that was executed for a tool that shows coverage. [The document about traces](https://github.com/santyxswc/tailjump/blob/main/docs/tracing.md) has both formats. With `RunOptions::raw` the file is bare code, such as shellcode, and not an ELF file.

## Packing

`packing` says whether the file looks packed. It is a heuristic, described with its measurements and its limits in [the triage document](https://github.com/santyxswc/tailjump/blob/main/docs/triage.md).

| Field | Contents |
| --- | --- |
| `verdict` | `packed`, `inconclusive` or `not_packed`. It is apart from the `verdict` of the report, which is about the kernel. More values can appear |
| `message` | The verdict as a sentence |
| `evidence` | The signs that were found: `compressed_code`, `reserved_memory` and `address_gap` |
| `measured` | What was compared with the limits, also when it is below them |
| `attribution` | The packer and the version that the marks in the file name, or `null`. The verdict does not depend on it, and the marks can be forged |

## Indicators

They are evidence that a file may be packed, and never a conclusion. `packing` does not use them. Ordinary programs show some of them, and a packer can avoid all of them.

| `kind` | Reported when |
| --- | --- |
| `no_section_table` | The file declares no sections |
| `high_entropy` | A loadable segment has 7.2 bits of entropy per byte or more |
| `writable_and_executable` | A loadable segment is both writable and executable |
| `upx_magic` | The bytes `UPX!` are somewhere in the file |
| `entry_in_last_segment` | There are several loadable segments and the entry point is in the one with the highest address |
