---
status: accepted
date: 2026-12-25
---

# Load programs at the addresses of a process without randomization

## Context and Problem Statement

Linux chooses at random where a position-independent program, its heap and its stack go. The emulator has to choose an address too. The choice is visible: it is in the report, in the trace and in the unpacked file, and the sample can read it.

Where does the emulator put what has no address of its own?

## Decision Drivers

* Two analyses of one file must give the same result.
* A sample must not be able to tell the emulator from Linux by its addresses.
* An analyst compares addresses with those of a debugger.
* The result must be comparable with a real kernel.

## Considered Options

1. The addresses that Linux gives when randomization is disabled
2. Random addresses from a seed
3. Round addresses chosen by the project

## Decision Outcome

Chosen option: "The addresses that Linux gives when randomization is disabled".

`tailjump-linux` has a `Layout` with the numbers from which the kernel derives every address: the levels of the page tables, the map window, the minimum address, `mmap_base` and `ELF_ET_DYN_BASE`. The default is a machine with four-level page tables and a stack limit of 8 MiB. The loader applies the search and the rounding of the kernel to those numbers, and has no address of its own.

The numbers are fields and not constants in the code. A caller can repeat the addresses of a real process, and a random layout can be added later as another way to fill the structure.

### Consequences

* Good, because results are reproducible.
* Good, because the addresses are those that `gdb` shows, since it disables randomization by default.
* Good, because the loader can be compared with a kernel that does randomize: the comparison fills the structure with the numbers of the process.
* Bad, because a sample can notice that randomization is disabled. That also happens under a debugger, so it is a known evasion check.
* Bad, because the file system of a real machine can align a large file to huge pages, and the layout does not repeat that.

### Confirmation

Tests in `crates/tailjump-linux/tests/suite/placement.rs` assert the addresses for both page table sizes. `cargo xtask load-diff` compares the loader with the running kernel. [The document about ELF loading](../elf-loading.md) says which part of the layout that run measures.

## Pros and Cons of the Options

### The addresses of Linux without randomization

* Good, because every address has a rule that can be read in the kernel.
* Bad, because the addresses are well known.

### Random addresses from a seed

* Good, because it looks like an ordinary process.
* Bad, because a result can only be repeated with its seed, and two reports of one file cannot be compared line by line.

### Round addresses

* Good, because they are easy to read.
* Bad, because no Linux process has them, so a sample can recognize the emulator with one comparison.

## More Information

* `load_elf_binary` in `fs/binfmt_elf.c`, `mmap_base` in `arch/x86/mm/mmap.c` and `arch_get_unmapped_area_topdown` in `arch/x86/kernel/sys_x86_64.c`, in the Linux kernel tree. They were read from the tag `v6.18`.
* `personality(2)`, about `ADDR_NO_RANDOMIZE`: <https://man7.org/linux/man-pages/man2/personality.2.html>
