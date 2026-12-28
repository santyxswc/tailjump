# tailjump-unpack

Finds where a packed program really starts, inside the [tailjump](https://github.com/santyxswc/tailjump) emulator, and dumps its memory at that moment.

`tailjump unpack` is the command that uses it. [What it unpacks and what it does not](https://github.com/santyxswc/tailjump/blob/main/docs/unpacking.md) is measured on every version of UPX of the samples.

* **Layers.** Each byte that the program writes is in the layer after the one of the code that wrote it. This is known for the physical page, so it is right when a page is written through one address and executed through another.
* **Candidates.** Each arrival at generated code that is new is a candidate. There are many, and neither the first nor the last one is the answer by itself.
* **Snapshots.** The state of the program at the best candidates is kept, and the run goes on to see what happens after them.
* **Evidence.** Strategies look for evidence about each candidate. The verdict is `Confirmed` with two pieces that are independent, and `Inconclusive` with a reason otherwise. The report has all of it.
* **Dump.** The memory at the chosen moment. The program has not executed anything.
* **Watcher.** Somebody else can see the same run, for a trace or its coverage. Without one there is no code for it.

The crate knows no file format and no operating system. [`tailjump-unpack-elf`](https://crates.io/crates/tailjump-unpack-elf) has the evidence that a Linux program leaves and makes an ELF file from the dump. Whoever implements `System` answers the system calls.

```rust
use tailjump_core::inst::Decoder;
use tailjump_core::machine::{Budget, Machine};
use tailjump_unpack::{Config, Dump, Pause, Session, System, Verdict};

/// Runs a packed program and gives its memory when the hidden one starts.
fn unpack<D: Decoder + Clone, S: System>(machine: Machine<D>, system: S) -> Option<Dump> {
    let mut session = Session::new(machine, system, Config::default()).start();
    let mut budget = Budget::new(500_000_000);
    while session.run(&mut budget) == Pause::Slice {}

    let (report, entry) = session.conclude();
    for candidate in &report.candidates {
        println!("{:#x}: {:?}", candidate.address, candidate.standing);
    }
    match report.verdict {
        Verdict::Confirmed { .. } => Some(entry?.dump().ok()?.dump().clone()),
        _ => None,
    }
}
```

The steps are types: a session that has no dump has no method to rebuild one.

A sample chooses how much it writes, how many layers it makes and how often it jumps into them. Each of these has a limit in `AnalysisLimits`, and reaching one is a result.

The crate is `no_std` with `alloc`, depends only on `tailjump-core` and is written for hostile input: its lints deny panics, unchecked indexing and unchecked arithmetic. [`docs/design.md`](https://github.com/santyxswc/tailjump/blob/main/docs/design.md) explains the design, and [`docs/unpacking.md`](https://github.com/santyxswc/tailjump/blob/main/docs/unpacking.md) has the method, the results and how it fails.
