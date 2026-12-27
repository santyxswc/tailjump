---
status: accepted
date: 2026-12-27
---

# Give the program only files that were named, and a path of its own that is made up

## Context and Problem Statement

A packed program opens files. The stub of UPX 3.96 opens `/proc/self/exe` and exits with code 127 if it cannot, every version reads that link, and version 5 writes its second stage in a `memfd`. A hostile program opens anything else that it hopes to find.

The program also sees its own path: in `argv[0]`, in `AT_EXECFN` and in `/proc/self/exe`. The stub copies it into an environment variable, so its length moves the stack. Until now the program saw the path as the analyst typed it.

Which files exist for the program, and which path does it see?

## Decision Drivers

* No path that the program gives may reach the file system of the host.
* The report of a run must not depend on where the analyst keeps the file, or two people get different addresses from one sample.
* A program can print its path or send it somewhere. It should not say who analyzes it.
* The analyst has to know what the program looked for.
* The crates that serve the program are `no_std` ([ADR 0004](0004-no-std-and-no-unsafe-for-what-touches-the-sample.md)).

## Considered Options

About the files:

1. A chain of providers in memory: the program, then the files that the analyst gave as bytes. What nobody has does not exist
2. A directory of the host that the program sees as its root
3. The files of the host, read-only, with a list of those that are forbidden

About the path:

1. A fixed path, `/home/user/program`, with options to change it and `argv[0]`
2. The path as the analyst typed it
3. The absolute path of the file on the host

## Decision Outcome

Chosen options: "A chain of providers in memory" and "A fixed path".

`tailjump-linux` compares a path with what each provider has, and the last answer is `ENOENT`. The first 256 paths that did not exist are in the report. A `memfd` is an object of the memory of the emulator, so what `write` puts in it is in the same pages that a shared mapping executes.

Files can be read and not written. `open` with `O_CREAT` of a path that does not exist gives `ENOENT`, as if its directory did not exist.

The default environment is also fixed: seven variables of an ordinary session of a user called `user`.

### Consequences

* Good, because there is no code that could open a file of the host. It does not depend on a check of the path.
* Good, because a run gives the same report on every machine and for every name of the file.
* Good, because the list of paths shows what a sample looks for.
* Bad, because a program can find out that it is almost alone: `/`, `/etc` and `/proc/self/maps` do not exist.
* Bad, because `..` is resolved without looking at the parts before it, so `/nothing/../proc/self/exe` exists here and not in Linux.
* Bad, because a sample that looks at its own name needs `--argv0` or `--program-path`.
* Bad, because the contents of every file are in memory from the start. The analyst chooses them, and they do not count for the limit of the program.

### Confirmation

`crates/tailjump-linux/tests/suite/file_calls.rs` tests the paths, with `..` and hostile bytes among them. `crates/tailjump-cli/tests/suite/run.rs` runs a program that asks for a real file of the machine by its path, to read it and to truncate it, and checks that the file is intact. `cargo xtask syscall-diff` compares what the stubs of UPX get with what the kernel gives them.

## Pros and Cons of the Options

### A directory of the host

* Good, because a complete system can be given to the program, as QEMU does with `-L`.
* Bad, because every path has to be confined, with its symbolic links and its races. Errors there are a class of vulnerability.
* Bad, because the crates would need the standard library.

### The files of the host with a list

* Good, because dynamic programs find their libraries.
* Bad, because the list can never be complete, and one mistake gives the program a private key.

### The path as the analyst typed it

* Good, because it is what a shell would do.
* Bad, because the addresses of the stack change with the directory from which the command is run.
* Bad, because the path often has the name of a person or of a case.
