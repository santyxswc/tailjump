---
status: accepted
date: 2026-12-24
---

# Return from the CPU with a reason instead of calling handlers

## Context and Problem Statement

Most instructions only change registers and memory. A few need something the CPU does not know about: a system call needs a simulated Linux, a transfer into generated code interests the unpacker, and an exhausted limit has to end the analysis. All of them need access to the state of the machine, and some of them change it.

How does the CPU hand control to the code that deals with these events?

## Decision Drivers

* The core must not know about Linux, ELF or unpacking, so it cannot depend on the crates that handle the events.
* Whoever handles a system call needs mutable access to registers and memory.
* The analysis must be able to stop at any event, take a snapshot, go back to it and continue.
* The core has no clock, and a time limit still has to work.
* A run that nobody observes should not pay for observation.

## Considered Options

1. Exits: the CPU runs until something needs attention and returns the reason
2. Callbacks: handlers are registered and the CPU calls them

## Decision Outcome

Chosen option: "Exits".

The CPU runs until something needs attention and returns the reason as a value. An outer loop, which owns the machine and the handlers, decides what to do and calls the CPU again. This is the design of KVM, where `KVM_RUN` returns to user space with an `exit_reason`.

| Exit | Meaning | Who decides |
| --- | --- | --- |
| System call | The sample executed `syscall` | The simulated Linux |
| Hook | An observer asked to stop at this event | The unpacker |
| Fault | Invalid access, division by zero, invalid or unsupported instruction | The outer loop, which ends the run |
| Limit | A budget is exhausted | The outer loop, which ends the run |
| Time slice | A fixed number of steps has passed | The outer loop, which looks at the clock |
| Halt | The run is over | The outer loop, which ends the run |

The shape of the loop is:

```text
loop {
    match machine.run(&mut limits) {
        Exit::Syscall    => os.dispatch(&mut machine)?,
        Exit::Hook(e)    => unpacker.on_event(e, &machine)?,
        Exit::Fault(f)   => return Outcome::Fault(f),
        Exit::Limit(k)   => return Outcome::Limit(k),
        Exit::Slice      => if deadline.expired() { return Outcome::Limit(Time) },
        Exit::Halt(code) => return Outcome::Exit(code),
    }
}
```

Observation inside the CPU still exists, in a restricted form. The core defines a `Hooks` trait with one method per event, resolved at compile time. A hook receives a description of the event and may record it or ask for a stop. It does not receive the machine, so it cannot change it.

### Consequences

* Good, because when the CPU returns nothing is borrowed. The handler takes the machine as an ordinary mutable argument.
* Good, because dependencies point one way. The core defines the reasons and never names who handles them.
* Good, because the machine is at rest between two calls, which is when a snapshot is meaningful.
* Good, because faults and limits are values, and the compiler checks that the loop handles each one.
* Bad, because each exit leaves the execution loop and enters it again. For an event on every instruction that would be too slow, which is why the restricted hooks exist.
* Bad, because an instruction that is interrupted, such as a `rep movsb` that reaches a limit, has to leave a state from which it can resume.
* Bad, because whoever uses the core directly has to write the loop. The facade crate provides one.

### Confirmation

The project check on the dependency graph will fail if the core depends on any other crate of the project. Tests will check that a program run in slices of different lengths ends in the same state, that a run with hooks and a run without them end in the same state, and that an interrupted `rep` resumes correctly.

## Pros and Cons of the Options

### Exits

* Good, because control flow is in one place and can be read from top to bottom.
* Bad, because of the cost of each exit.

### Callbacks

* Good, because it is the interface most emulation libraries offer, and users know it.
* Good, because an event is handled without leaving the execution loop.
* Bad, because the handler needs the CPU and memory while the running CPU has them borrowed. In Rust that leads to shared cells with checks at run time, or to `unsafe`.
* Bad, because the core would call code that knows Linux, and that code needs the types of the core. The way out of that cycle between crates is a layer of traits that exists only for that.
* Bad, because a handler that wants to stop, or to go back to a snapshot, is several calls deep inside the machine it wants to replace.

## More Information

* Linux kernel documentation, "The Definitive KVM (Kernel-based Virtual Machine) API Documentation": <https://docs.kernel.org/virt/kvm/api.html>
