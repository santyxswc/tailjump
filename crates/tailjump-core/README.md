# tailjump-core

The domain of the tailjump emulator: what an x86-64 machine is, without any file format or operating system.

It is under construction. It can execute one instruction, and there is no run loop yet.

* `inst` has the instructions: a closed set of mnemonics with their operands, and the trait of the decoder that produces them.
* `cpu` has the state of the processor: the general-purpose registers, the instruction pointer, the flags and the bases of FS and GS.
* `exec` has what each instruction does. `step` executes the one at RIP, or one iteration of a repeated string instruction, and returns a system call to the caller. An instruction that fails changes nothing, and says whether the processor raised an exception, the engine does not have the instruction or a limit of the host was reached. `undefined` tells which results the architecture does not define.
* `mem` has the memory of an emulated program.

```rust
use tailjump_core::cpu::Cpu;
use tailjump_core::exec::{Step, StepError, step};
use tailjump_core::inst::Decoder;
use tailjump_core::mem::AddressSpace;

/// Executes until the program calls the kernel or fails, at most `limit` steps.
fn run<D: Decoder>(
    cpu: &mut Cpu,
    space: &mut AddressSpace,
    decoder: &D,
    limit: u64,
) -> Result<Option<Step>, StepError> {
    for _ in 0..limit {
        if step(cpu, space, decoder)? == Step::Syscall {
            return Ok(Some(Step::Syscall));
        }
    }
    Ok(None)
}
```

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

The crate is `no_std` with `alloc`, has no dependencies and is written for hostile input: its lints deny panics, unchecked indexing and unchecked arithmetic. The design is explained in [ADR 0010](https://github.com/santyxswc/tailjump/blob/main/docs/adr/0010-memory-as-objects-and-mappings.md) for the memory and in [ADR 0013](https://github.com/santyxswc/tailjump/blob/main/docs/adr/0013-one-instruction-per-call-complete-or-not-at-all.md) for the execution.
