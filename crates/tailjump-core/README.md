# tailjump-core

The domain of the tailjump emulator: what an x86-64 machine is, without any file format or operating system.

It is under construction. It can run a program until it calls the kernel, and there is no kernel yet.

* `inst` has the instructions: a closed set of mnemonics with their operands, and the trait of the decoder that produces them.
* `cpu` has the state of the processor: the general-purpose registers, the instruction pointer, the flags and the bases of FS and GS.
* `exec` has what each instruction does. `step` executes the one at RIP, or one iteration of a repeated string instruction, and returns a system call to the caller. An instruction that fails changes nothing, and says whether the processor raised an exception, the engine does not have the instruction or a limit of the host was reached. `undefined` tells which results the architecture does not define.
* `machine` puts the processor and the memory together. `Machine::run` executes until something needs attention: a system call, an exception, an exhausted budget, a time slice or a hook that asked to stop. The caller decides what to do and calls it again.
* `mem` has the memory of an emulated program.

```rust
use core::ops::ControlFlow;
use tailjump_core::inst::Decoder;
use tailjump_core::machine::{Budget, Events, Exit, Hooks, Machine, Write};

/// Stops when the program writes to an address.
struct Watchpoint(u64);

impl Hooks for Watchpoint {
    type Stop = Write;
    const EVENTS: Events = Events::WRITE;

    fn write(&mut self, event: &Write) -> ControlFlow<Write> {
        match self.0.checked_sub(event.address) {
            Some(distance) if distance < event.length.into() => ControlFlow::Break(*event),
            _ => ControlFlow::Continue(()),
        }
    }
}

/// Finds the first write to an address, and leaves the machine as it was.
fn first_write<D: Decoder + Clone>(machine: &Machine<D>, address: u64) -> Option<Write> {
    let mut snapshot = machine.clone();
    match snapshot.run(&mut Budget::new(1_000_000), &mut Watchpoint(address)) {
        Exit::Hook(write) => Some(write),
        _ => None,
    }
}
```

About a run:

* **Limits.** Every iteration of a `rep` counts as an instruction, so a sample cannot hide work in one. There is no clock: a run returns after a number of instructions, and the caller looks at the time.
* **Code that changes itself.** Decoded instructions are kept, and used only if the page they came from has not changed since, whatever address the change came through.
* **Determinism.** The state and the events do not depend on the cache, on the hooks or on how the run was cut.
* **Snapshots.** A clone of the machine continues exactly as the original.

About the memory:

* **Objects and mappings.** A mapping is private, with a copy of each page it writes, or shared. Two shared mappings of an object are aliases.
* **Every failure is a value.** A write that faults in its second page has not changed the first one.
* **Snapshots.** Cloning the address space freezes everything, shared objects included, and copies no page.
* **Identity of the page.** An access can tell which page it reached. The answer is the same after the object is unmapped and mapped somewhere else.
* **Limits.** Pages, mappings and objects are limited, and exhausting a limit is a typed error.

```rust
use tailjump_core::mem::{
    AddressSpace, Backing, Fault, FaultKind, Overlap, PageRange, Permissions, WriteError,
};

fn demonstrate(space: &mut AddressSpace) -> Result<(), Box<dyn std::error::Error>> {
    // A terabyte takes no memory of the host until it is written.
    let range = PageRange::new(0x1000_0000, 1 << 40)?;
    let permissions = Permissions::READ | Permissions::WRITE;
    space.map(range, permissions, Backing::Anonymous, Overlap::Refuse)?;

    let snapshot = space.clone();
    space.write(0x1000_0000, b"written after the snapshot")?;
    *space = snapshot;

    let fault = Fault { address: range.end(), kind: FaultKind::Unmapped };
    assert_eq!(space.write(range.end() - 1, &[1, 2]), Err(WriteError::Fault(fault)));
    Ok(())
}
```

The crate is `no_std` with `alloc`, has no dependencies and is written for hostile input: its lints deny panics, unchecked indexing and unchecked arithmetic. The design is explained in [ADR 0010](https://github.com/santyxswc/tailjump/blob/main/docs/adr/0010-memory-as-objects-and-mappings.md) for the memory, in [ADR 0013](https://github.com/santyxswc/tailjump/blob/main/docs/adr/0013-one-instruction-per-call-complete-or-not-at-all.md) for an instruction and in [ADR 0014](https://github.com/santyxswc/tailjump/blob/main/docs/adr/0014-cache-by-page-version-and-hooks-that-stop.md) for a run.
