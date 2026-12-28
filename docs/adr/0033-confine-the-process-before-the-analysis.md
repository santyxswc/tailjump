---
status: accepted
date: 2026-12-28
---

# Confine the process with Landlock and seccomp before it looks at the file, or do not look at it

## Context and Problem Statement

The crates that serve a sample have no way to reach the host ([ADR 0004](0004-no-std-and-no-unsafe-for-what-touches-the-sample.md)). That is a property of the source. If the compiler, the standard library or a dependency has an error and a sample finds it, the process of the emulator is a normal process of the analyst: it can read their keys and open a connection.

How does the process give that up, what happens in a machine where it cannot, and how does it still write its files?

## Decision Drivers

* A control that is silently missing is worse than none, because the analyst counts on it.
* [ADR 0020](0020-only-an-accepted-entry-point-gives-a-file.md) stays: a file only if there is a result, never in the place of another one, and nothing is left of one that is not complete.
* No `unsafe` code in this repository, and no C code in what is published.
* Two runs give the same report in any machine ([ADR 0022](0022-determinism-and-the-virtual-clock.md)).
* It is one binary that a person starts by hand, without privileges and without a setup.

## Considered Options

For the confinement:

1. Landlock and seccomp together, on the process itself
2. Only one of them
3. Namespaces, as `bubblewrap` does
4. A second process that does the analysis and has nothing, and one that has the files

For the files that are written:

1. Make them before without a name (`O_TMPFILE`), and name them at the end (`linkat`)
2. Let the process create files in the directory of the output
3. Create them before with `O_EXCL`, and remove them if there is no result
4. A thread or a process that is not confined and writes them

## Decision Outcome

Chosen options: "Landlock and seccomp together", and "Make them before without a name".

### The order

1. Read the arguments, the file and those of `--file`. Nothing looks at what they say.
2. Make each new file, without a name and with the mode 0600, in its directory, which stays open.
3. `no_new_privs`, Landlock, seccomp.
4. Analyze, write, and name the files that have a result.

`info`, `disasm`, `run` and `unpack` do the same. The first two do not execute the sample, but the parser and the decoder read it, and one rule is easier to trust than two. `support` and `doctor` look at no file.

### Landlock

Every right of the version 10 of its interface is taken away: files, TCP, UDP, devices, signals to other processes and named sockets. An older kernel takes away those that it knows, and version 1, of Linux 5.13, is enough to go on, because seccomp covers the rest. The only rule is that a file can be added to the directories of the output.

### Seccomp

A list of what is allowed. It was measured with a tracer that starts to count when the filter is in place, on the 767 ELF files that `samples/build.sh` makes, with `info`, `disasm`, `run --trace --cov` and `unpack -o --report`, with the static program of the releases and with one that uses glibc:

| Call | For | musl | glibc |
| --- | --- | --- | --- |
| `write` | The output and the new files | yes | yes |
| `mmap`, `munmap`, `brk` | Memory | yes | yes |
| `mremap` | Memory | yes | no |
| `fsync`, `linkat`, `close` | The new files | yes | yes |
| `exit_group` | The end | yes | yes |

Nothing else was seen, also when the file is refused, a limit is reached, the disk is full or the output is taken. No analysis was ended by the filter. The list has these, and some that were not seen there:

* `writev`, `mprotect` without execution, `madvise`, `getrandom` and `clock_gettime`, which the libraries use in some versions or kernels;
* `futex`, `sigaltstack`, `rt_sigaction`, `rt_sigprocmask`, `rt_sigreturn`, `getpid`, `gettid`, and `tgkill` or `tkill` to abort itself and nobody else. They are for a panic and an overflow of the stack, whose message is needed to correct them. A test makes both;
* `fcntl(F_GETFD)`, only in a build with debug assertions, where the standard library uses it before it closes a file.

None of these reaches something outside of the process. `mmap` has to be anonymous, and neither it nor `mprotect` can ask for memory that is executed. So an exploit cannot bring its own code, and has to be made of what is there. `linkat` is only allowed if there is a file to name.

**Another call ends the process** with `SIGSYS`. The alternative is an error, `EPERM`. The process never needs the call, so making it is an error of tailjump or an exploit, and in both cases there is nothing to go on with: an error could be ignored, and the report would look normal. The price is that an update of a library that uses a new call breaks the command, loudly. The tests and every sample of the CI run with the filter on, and the program of a release has its library inside, so that is seen before a release.

### Without confinement

If Landlock or seccomp is missing, nothing is looked at. The exit code is 9, which is new in the list of [ADR 0015](0015-exit-codes-and-escaped-output.md). `--no-sandbox` goes on with no confinement at all. It does not try to have a part of it: a report that said "half" would need an explanation that nobody reads.

The report has `confinement`, with `landlock`, `seccomp` and `no_new_privs`. They are all true or all false, and do not say which version the kernel has, because the report would then depend on the machine. `tailjump doctor` says that. It really confines itself to find out, because a kernel can have both and a container can forbid them.

### The files

The kernel gives a name to a file with `linkat`, which fails if there is something with that name, also if it is a link that leads nowhere. So the promise of ADR 0020 is the same, and there are two more: nobody sees a file that is not complete, and if the process is killed there is nothing to remove.

The other options were tried in a container with Linux 7.3:

* **To create files in the directory** needs a right that also lets the process write to every file beneath that directory, now or later.
* **To remove them** needs the right to remove any file beneath it, and a process that is killed leaves an empty file.
* **A thread that is not confined** shares its memory with the one that is, so whoever controls one controls the other. **A process** would work, and is a protocol and a second program to defend. If this list has to grow one day, it is the next step.

One thing was found on the way. With the right to add files, Landlock refuses `open` with `O_CREAT` and leaves an empty file behind anyway. That is why neither of the two layers is enough alone, and a test has it.

### The crates

| Crate | For | Why |
| --- | --- | --- |
| `landlock` 0.4.8 | Landlock | It is the one of the authors of Landlock, and says what the kernel applied |
| `seccompiler` 0.5.0 | The filter | It is of Firecracker, needs only `libc`, and is in Rust. `libseccomp` is a library in C |
| `rustix` 1.1.6 | `O_TMPFILE`, `linkat`, `uname`, `prctl` | It has a safe function for each one. `nix` has them too, with more dependencies |

They bring `bitflags`, `enumflags2`, `libc`, `linux-raw-sys` and `thiserror`, and `errno` and `windows-sys` are only in the lock file. There is a second version of `syn`, that of the macros of `enumflags2`, which runs in the build. No audit of the organizations that this project imports covers those versions, so they are recorded as exemptions, except for `errno`.

They are used only by the new crate `tailjump-sandbox`, and that one only by the command. The library does not confine: that is for the whole process, and a library has no right to decide it.

### Measurements

| What | Result |
| --- | --- |
| `tailjump info` on a file of 4 KiB, from start to end, 4000 times each | 0.90 ms without confinement and 1.04 ms with it |
| System calls of `run` on UPX 5.3.1, 1 and 100 million instructions | 114 and 211. Those that grow are `mmap` and `munmap`, for the memory of the program |

The emulator makes no system call to execute an instruction, so the filter costs nothing there.

### Consequences

* Good, because an error in the emulator is no longer enough to reach the files or the network of the analyst.
* Good, because no analysis happens without confinement by accident.
* Bad, because the trace cannot be read while the program runs, and is lost if tailjump is killed. `--no-sandbox` has the old behavior.
* Bad, because a file system without `O_TMPFILE`, such as NFS, cannot have the output. The command says so before the analysis.
* Bad, because outside of Linux every analysis needs `--no-sandbox`. So does Linux on another processor than x86-64 or arm64.
* Bad, because a program that is built to measure its coverage opens files when it ends. Its list is longer, so the CI runs these tests a second time without it.
* An exploit can still write to what is open and add files to the directories of the output. [The threat model](../threat-model.md#what-is-left-to-a-sample-that-takes-control) has the whole list.

### Confirmation

`testing/confined` makes the real calls: it confines itself with the functions of the command, with each layer alone and with both, and tries to read, change, create, rename and remove files, to use the network, to start a program and a thread, and to end another process. `crates/tailjump-sandbox/src/calls.rs` executes the filter for every number of call and for the arguments that matter. `crates/tailjump-cli/tests/suite/sandbox.rs` takes Landlock or seccomp away from the command, and sees it refuse. None of them is skipped in a machine without confinement: they fail.
