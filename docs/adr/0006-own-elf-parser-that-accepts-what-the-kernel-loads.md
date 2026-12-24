---
status: accepted
date: 2026-12-24
---

# Parse ELF with an own parser that accepts what the Linux kernel loads

## Context and Problem Statement

An ELF file has two descriptions of itself. The program header table tells the kernel what to map. The section header table tells linkers and debuggers how the file is organized. The kernel does not need the second one to execute a program, so a sample can destroy it, or fill it with nonsense, and still run. A tool that trusts the sections then fails on a file that works.

In the measurements of 2026-12-24, on the author's own sample programs packed with UPX 3.96, 4.2.4, 5.0.0 and 5.3.1, every packed file had `e_shnum` set to zero. A missing section table is the normal case here.

Which code reads the headers of a sample, and what does it accept?

## Decision Drivers

* A file that Linux executes must be loaded, however strange it looks.
* A file that Linux refuses must be refused, with a reason.
* The parser is the first code to touch hostile bytes. It must not panic, hang or allocate memory in proportion to a number the file declares.
* A strange field is useful information for an analyst and must not be lost.
* The parser must meet the rules of [ADR 0004](0004-no-std-and-no-unsafe-for-what-touches-the-sample.md).

## Considered Options

1. An own ELF64 parser, limited to the header and the program header table
2. The `object` crate
3. The `goblin` crate

## Decision Outcome

Chosen option: "An own ELF64 parser, limited to the header and the program header table".

The parser reads the ELF header and the program header table and nothing else. It applies the checks of the loader in the kernel, `fs/binfmt_elf.c`: the magic number, the file type, the machine, the size of a program header entry, and a program header table that is not empty, is not larger than 64 KiB and lies within the file. Loading applies the kernel's rules for segments.

The kernel does not fail in one way only, and the difference matters to an analyst. What the parser and the loader find falls in one of three classes:

* **A refusal**, when `execve` would return an error: a wrong magic number, type or machine, or a program header table that is empty, too large or cut short. It is a typed value that says which check failed.
* **A failed load**, when the kernel accepts the file, replaces the process and then kills it while mapping the segments: a segment that is larger in the file than in memory, whose file offset and address disagree within the page, or that reaches beyond the address space. It is a typed value of its own, because a program that cannot start is not the same thing as a file that is not a program.
* **An anomaly**, when a field is malformed and the kernel ignores it. The file is loaded and the anomaly goes into the report. A section table that points outside the file is one example. A class or byte order in the identification bytes that contradicts the machine is another.

All arithmetic on values from the file is checked. The ELF writer that rebuilds the unpacked file lives in the same crate, which depends on no other crate of the project.

### Consequences

* Good, because destroying the section table, a known way to defeat analysis tools, has no effect on loading.
* Good, because the part of the format that is parsed is small enough to review completely.
* Good, because the parser can be used on its own.
* Bad, because the project has to maintain a parser, and its errors will not be found by the users of a popular library.
* Bad, because "what the kernel loads" changes between kernel versions. The parser follows one reading of it, and differences have to be found by testing.
* Bad, because section names and symbols are not available, even when the file has them.

### Confirmation

The parser will be a fuzzing target from its first version, and lints will deny panics, unchecked indexing and unchecked arithmetic in its crate. A test will take a working program, destroy its section table and check that it loads in the same way. Mutated files will be used to check that every rejection is a typed error.

## Pros and Cons of the Options

### Own parser

* Good, because its definition of a valid file is the one that matters here.
* Bad, because of the maintenance.

### The `object` crate

* Good, because it is mature, covers many formats and is used in compiler toolchains.
* Bad, because its documentation says it is intended for trusted inputs and is not suitable for malware analysis. Using it here would go against the advice of its authors.
* Bad, because it offers no distinction between a file the kernel refuses and a file with a strange field.

### The `goblin` crate

* Good, because it reads ELF, PE and Mach-O with one interface.
* Bad, because it parses much more of the file than loading needs, and each extra structure can fail on a file that runs.
* Bad, because its idea of a valid file is not that of the kernel. It is not in the load path. Its use for other formats would be a separate decision.

## More Information

* `load_elf_binary` and `load_elf_phdrs` in `fs/binfmt_elf.c`, in the Linux kernel tree. The checks were read from the tags `v6.18` and `v7.3`; no condition that accepts or refuses a file differs between the two.
* README of the `object` crate: <https://github.com/gimli-rs/object>
* goblin: <https://github.com/m4b/goblin>
