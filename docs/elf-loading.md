# How the ELF parser follows the Linux loader

`tailjump-elf` accepts what the Linux kernel loads. This page maps every check of the kernel to what the crate returns, and then says how `tailjump-linux` puts the file in memory.

> The behavior of the kernel was read from its source at the tags `v6.18` and `v7.3`. The tests of the crate assert what that reading predicts. A differential test checks that reading against a running kernel, as described below.

No condition that accepts or refuses a file differs between the two tags. Functions without a file name are in `fs/binfmt_elf.c`. "x86-64" means a 64-bit process with 4 KiB pages; the 32-bit loader of `CONFIG_COMPAT`, `binfmt_misc` and scripts are other formats and out of scope.

## Checked against a running kernel

`cargo xtask kernel-diff` generates small ELF files, asks the crate for its verdict on each, executes each one under `ptrace` and fails if the kernel contradicts the verdict. There are 62 hand-written files, each aimed at one check and carrying the outcome predicted from the source, and seeded mutants of six valid files (4000 by default). The size of the address space and the minimum address are those of the machine that runs the test: the task size has 56 bits if `/proc/cpuinfo` shows `la57`, which the kernel does only while it uses five-level paging, and 47 bits otherwise; the minimum address is `vm.mmap_min_addr`. The crate, the hand-written files and the mutator use both. With a minimum address of 0, the two hand-written files that depend on it are skipped, and the report says so. The hand-written files run to the end. A mutant is killed as soon as its exec completes, so none of its instructions is executed.

The files are hostile by construction. Run the test only in the container, which has no network, no capabilities, a read-only root and an unprivileged user; the command refuses to run as root or without the variable:

```sh
./dev.sh sh -c 'TAILJUMP_KERNEL_DIFF=1 cargo xtask kernel-diff'
```

`--mutants N` and `--seed S` change the mutants, and `--keep DIR` copies the contradicting files to a directory. The interpreter paths inside those files point into the temporary directory of the run.

A contradiction is any of these:

* the crate refuses a file and `execve` does not return that errno;
* `execve` returns an errno for a file without `PT_INTERP` that the crate accepted;
* the crate predicts a `LoadFailure` and the process is not killed with `SIGSEGV` during the exec;
* the process of an accepted file ends before the exec completes in any other way than the two above;
* a hand-written file does not do what was predicted for it.

With a `PT_INTERP`, an errno or a kill for an accepted file depends on the interpreter file and is not compared.

A file without interpreter that the crate accepts and the kernel kills during the exec is a contradiction too, unless one of three explanations applies. The harness derives them from the headers and the machine, in this order:

| Explanation | Applies when |
| --- | --- |
| `memory` | `vm.overcommit_memory` is not 1 and the largest accounted request of the file is more than the policy can grant: `MemTotal + SwapTotal` in mode 0, `CommitLimit` in mode 2. Accounted are the zero-filled part of a `PT_LOAD`, the file mapping of a writable one, and the whole image if the first `PT_LOAD` of an `ET_DYN` file is writable |
| `stack` | A mapping at a fixed address reaches the range in which the stack may be, the 16 GiB and 16 MiB below the map window |
| `placement` | The file is `ET_DYN` and the kernel chooses its base: a huge entry point or segment address passes the task size from some bases and not from all, and the crate reports only what fails from every one |

The crate does not model the memory policy: it is a property of the machine that runs a file, not of the file. Each such file is printed with its explanation and header fields. Because the kernel chooses addresses at random, a `placement` file can load in one run and be killed in the next, so the counts can differ slightly between runs with the same seed.

A run also fails if it exercised fewer than three refusal errnos or no load failure, or if the kernel does not allow tracing.

Run of 2026-12-24 on Linux 7.3.9 (`7.3.9-arch1-1`), x86-64 with four-level page tables, `vm.mmap_min_addr` 65536, `vm.overcommit_memory` 1, 39967 MiB of memory and 4095 MiB of swap, seed 20261224, 62 hand-written files and 4000 mutants:

| Files | Class |
| ---: | --- |
| 875 | refusal, same errno |
| 911 | killed while loading, both |
| 2259 | loads, both |
| 16 | depends on the interpreter file (not compared) |
| 0 | accepted, killed: memory |
| 0 | accepted, killed: stack |
| 1 | accepted, killed: placement |
| 0 | contradictions |

With this overcommit mode the `memory` explanation cannot occur on that machine.

The same seed on two hosted CI runners, both Linux 7.0.0 (`7.0.0-1020-azure`) with `vm.overcommit_memory` 0, about 16 GiB of memory and 3 GiB of swap, measured on 2026-12-25:

| Class | Four-level page tables | Five-level page tables |
| --- | ---: | ---: |
| Task size | 2^47 - 4096 | 2^56 - 4096 |
| refusal, same errno | 875 | 875 |
| killed while loading, both | 911 | 892 |
| loads, both | 2253 | 2265 |
| depends on the interpreter file (not compared) | 17 | 22 |
| accepted, killed: memory | 5 | 7 |
| accepted, killed: stack | 0 | 0 |
| accepted, killed: placement | 1 | 1 |
| contradictions | 0 | 0 |

The counts differ between the two because the mutator takes some of its values from the limits of the machine, so the files are not the same. Every `memory` file asks for at least 512 GiB of zero-filled memory. Before the map window was modeled, the five-level runner reported 21 files as accepted and killed; 13 of them are now predicted by the crate.

## Refused: `execve` returns an error

`parse` makes these checks in this order. The calling process survives.

| Check | Kernel function | Errno | `Refusal` |
| --- | --- | --- | --- |
| The first four bytes are `\x7fELF` | `load_elf_binary` | `ENOEXEC` | `BadMagic` |
| `e_type` is `ET_EXEC` or `ET_DYN` | `load_elf_binary` | `ENOEXEC` | `UnsupportedType` |
| `e_machine` is `EM_X86_64` | `elf_check_arch` | `ENOEXEC` | `UnsupportedMachine` |
| `e_phentsize` is 56 | `load_elf_phdrs` | `ENOEXEC` | `SegmentEntrySize` |
| `e_phnum` is in 1..=1170 (the table has at most 65536 bytes) | `load_elf_phdrs` | `ENOEXEC` | `SegmentCount` |
| The program header table is completely in the file | `load_elf_phdrs`, `elf_read` | `ENOEXEC` | `SegmentTableOutsideFile` |
| First `PT_INTERP`: `p_filesz` is in 2..=4096 | `load_elf_binary` | `ENOEXEC` | `InterpreterSize` |
| First `PT_INTERP`: `p_offset` and `p_offset + p_filesz` are below 2^63 | `rw_verify_area` (`fs/read_write.c`) | `EINVAL` | `InterpreterOffset` |
| First `PT_INTERP`: the path is completely in the file | `elf_read` | `EIO` | `InterpreterOutsideFile` |
| First `PT_INTERP`: the last byte is NUL | `load_elf_binary` | `ENOEXEC` | `InterpreterNotTerminated` |

A file shorter than the ELF header is not refused for being short. `prepare_binprm` (`fs/exec.c`) clears its buffer before reading, so the missing bytes are zero.

## Killed: `execve` does not return

After `begin_new_exec` the old program is gone. A failure from there on ends in `SIGSEGV` (`bprm_execve`, `fs/exec.c`), and the error number in the table is internal to the kernel. `Elf::load_check` goes through the `PT_LOAD`s in table order, as the kernel does, and reports the first failure.

| Check | Kernel function | Internal errno | `LoadFailure` |
| --- | --- | --- | --- |
| `ET_DYN`: the segments span at least one byte | `total_mapping_size` | `EINVAL` | `EmptyImage` |
| `ET_DYN`, first segment with file contents: the span is not larger than the task size, or, if the kernel chooses the address, than the map window (at times the task size, see below) less `vm.mmap_min_addr` | `do_mmap`, `__get_unmapped_area`, `vm_unmapped_area` (`mm/mmap.c`) | `ENOMEM`, `EINVAL` if it wraps to 0 | `ImageTooLarge` |
| `p_filesz > 0`: `p_offset` and `p_vaddr` agree modulo the page size | `elf_map`, `vm_mmap` (`mm/util.c`) | `EINVAL` | `Misaligned` |
| `p_filesz > 0`: the mapping ends below 2^63 in the file | `vm_mmap`, `file_mmap_ok` (`mm/mmap.c`) | `EINVAL`, `EOVERFLOW` | `OffsetTooLarge` |
| The first mapped page is not below `vm.mmap_min_addr` | `cap_mmap_addr` (`security/commoncap.c`) | `EPERM` | `BelowMinimumAddress` |
| `p_vaddr` is below the task size | `load_elf_binary`, `__get_unmapped_area` | `EINVAL`, `ENOMEM` | `AddressAboveTaskSize` |
| `p_memsz` and `p_vaddr + p_memsz` are not above the task size | `load_elf_binary`, `__get_unmapped_area` | `EINVAL`, `ENOMEM` | `EndAboveTaskSize` |
| Writable segment with `p_memsz > p_filesz`: the page where the contents end has some byte of the file | `elf_load`, `padzero` | `EFAULT` | `ZeroFillOutsideFile` |
| `p_filesz` is not larger than `p_memsz` | `load_elf_binary` | `EINVAL` | `FileSizeAboveMemorySize` |
| Without `PT_INTERP`: `e_entry` plus the load bias is below the task size | `load_elf_binary` | `EINVAL` | `EntryAboveTaskSize` |

With five-level page tables x86-64 has two limits, and `LoadLimits` has a field for each:

* `task_size` (`TASK_SIZE`, 2^56 - 4096) bounds the addresses that the file asks for: the `BAD_ADDR` checks, the checks of `p_vaddr` and `p_memsz` and every mapping at a fixed address.
* `map_window` (`DEFAULT_MAP_WINDOW`, 2^47 - 4096) bounds the addresses that the kernel chooses. `ELF_ET_DYN_BASE` and the top of the stack are derived from it. `arch_get_unmapped_area_topdown` (`arch/x86/kernel/sys_x86_64.c`) searches above it only if the hint of the mapping is above it.

With four-level page tables both are 2^47 - 4096. For an `ET_DYN` file without interpreter and without an alignment above a page, the hint of the first mapping is the page of `ELF_PAGESTART(-p_vaddr) + p_vaddr`. That is page 0 if `p_vaddr` is a multiple of the page size, and the last page of the 64-bit space otherwise, which opens the whole task size. With a larger alignment the kernel first maps the image without a hint. With an interpreter the image goes to a fixed address from `ELF_ET_DYN_BASE`, and the crate only requires that it fits the task size.

Details that are easy to get wrong:

* A segment with `p_filesz == 0` does not use `p_offset`. A segment with `p_memsz == 0` too maps nothing, and its address may be below the minimum.
* The load bias of an `ET_DYN` file is normally the kernel's choice, so the minimum address does not apply. The headers decide it in two cases, and the base address is then 0: an alignment above the map window, because the kernel rounds the base down to it; and a file without interpreter whose first `PT_LOAD` has no file contents, because no file mapping looks for a free range.
* The sum of `e_entry` and the bias wraps. An `ET_DYN` file with an entry point such as `0xfffffffffffff000` passes the check, with an address just below the image. `EntryAboveTaskSize` is reported only if every base address leads to the failure.

`Ok` means that the headers and the size of the file predict no failure. These causes are not visible in the file, and the crate does not report them:

* everything about the interpreter file: missing, not ELF (`ELIBBAD`), or not loadable;
* permissions, `noexec` mounts, resource limits, memory accounting (`vm.overcommit_memory`) and security modules;
* collisions that depend on the layout, such as an `ET_EXEC` segment on top of the stack (`EEXIST`) or an `ET_DYN` file whose distances do not fit around the chosen base address.

## How the image is mapped

`tailjump-linux` does in the memory of the emulator what `load_elf_binary` does after the checks above, up to the initial stack. It goes through the `PT_LOAD`s in table order. Each one is up to two mappings: the pages with file contents, and the pages of zeros after them.

| Rule | Kernel function |
| --- | --- |
| The contents are a private mapping of the file from the page of `p_vaddr` to the page where `p_filesz` ends. The rest of the first and of the last page is what the file has there | `elf_map` |
| If `p_memsz` is larger than `p_filesz` and the segment is writable, everything after the contents in their last page is cleared, also what is past `p_memsz` | `elf_load`, `padzero` |
| If the segment is not writable, clearing that page faults and the kernel ignores it, so the bytes of the file stay visible | `elf_load`, `padzero` |
| The following pages, up to the end of `p_memsz`, are anonymous. They are readable and writable whatever `p_flags` says, and executable if the segment is | `elf_load`, `vm_brk_flags` (`mm/mmap.c`) |
| Pages completely past the end of the file are mapped, and access raises `SIGBUS` | `filemap_fault` (`mm/filemap.c`) |
| The contents of the first segment do not replace anything (`MAP_FIXED_NOREPLACE`) if the image has a fixed place. Those of the others replace what is there, even the stack, and so do all the zeros | `load_elf_binary` |
| `ET_DYN`: the range of the whole image has to be free, and what lies between the segments is unmapped again | `elf_map`, `total_mapping_size` |
| `ET_DYN` with an interpreter: the base is `ELF_ET_DYN_BASE`, rounded down to the largest `p_align` that is a power of two | `load_elf_binary`, `maximum_alignment` |
| `ET_DYN` without one: the highest free range below `mmap_base`, rounded down in the same way if the alignment is above a page | `load_elf_binary`, `arch_get_unmapped_area_topdown` (`arch/x86/kernel/sys_x86_64.c`) |
| `ET_DYN` without one, and no contents in the first segment: the base is 0 | `load_elf_binary` |
| The bias is `ELF_PAGESTART(base - p_vaddr)` of the first segment | `load_elf_binary` |
| `AT_PHDR` is where the last segment that contains `e_phoff` puts it, or the bias if none does | `load_elf_binary` |
| The program break is the page after the highest end. For an `ET_DYN` without interpreter it is the page after `ELF_ET_DYN_BASE` | `load_elf_binary` |
| The last `PT_GNU_STACK` says whether the stack is executable. Without one it is not | `load_elf_binary` |

The addresses are those of a process without address randomization ([ADR 0012](adr/0012-addresses-without-randomization.md)). `Layout` has the numbers, for four-level and for five-level page tables.

Four things are different on purpose:

* A mapping that is writable or executable is readable too. The page tables of x86-64 cannot express less. The kernel keeps the flags of the file in `/proc/<pid>/maps`, for example `-w-p`. On processors with protection keys, Linux does make a mapping that is only executable unreadable for the program, and the emulator lets it be read.
* A file larger than 2 MiB can get another address if its file system aligns mappings to huge pages, as `ext4` and a `tmpfs` mounted with `huge=` do. The layout follows the general search.
* The memory policy of the machine and its security modules are not modeled.
* A limit of the emulator that is exceeded is an error of its own, `LoadError::Limit`, and says nothing about Linux.

### Compared with the memory of a real process

`cargo xtask load-diff` executes each file under `ptrace` and stops it when its exec completes, before the first instruction. It reads `/proc/<pid>/maps`, `mem`, `auxv` and `stat`, loads the same file with the crate, and fails if anything differs:

* the list of mappings: addresses, permissions and offset in the file;
* every byte of them, whether the program can read it or not;
* the entry point, `AT_PHDR`, the program break, the start and the end of code and data, and the permission to execute the stack;
* whether the process is killed while it is loaded.

```sh
./dev.sh sh -c 'TAILJUMP_KERNEL_DIFF=1 cargo xtask load-diff'
./dev.sh samples sh samples/build.sh
./dev.sh sh -c 'TAILJUMP_KERNEL_DIFF=1 cargo xtask load-diff --programs samples/out'
```

The files are those of `kernel-diff`, others that stress the mapping (zeros in every position, shared pages, overlaps, alignments up to 64 TiB, segments out of order or empty) and mutants of both. `--programs` adds real programs. Of each real program and each file that stresses the mapping there are two more copies, with the fields of the file header that describe the section table set to zeros and to `0xff`. The image of a copy has to be that of the original, except for those 14 bytes, which are part of the file and are mapped with it. A real program with an interpreter gets the path of a small one written over its own, because the container does not have the original.

Run of 2026-12-25 on the machine described above, with address randomization disabled, seed 20261224, 4000 mutants and the 519 programs of `samples/`, of which 455 are packed with UPX and 238 of those were edited afterwards. 5862 files:

| Count | What |
| ---: | --- |
| 4165 | files loaded on both sides, no difference |
| 941 | killed while loading, both |
| 737 | refused by the parser and the kernel |
| 18 | depends on the interpreter file (not compared) |
| 1 | killed by the kernel alone, because it met the stack of that process, which the crate does not make yet |
| 1196 | copies without section table whose image is that of the original |
| 9595 | mappings compared |
| 939585536 | bytes compared |
| 1760562499915776 | bytes of zeroed mappings above 16 MiB, in which the kernel has no page |
| 4275 | pages past the end of the file, inaccessible on both sides |
| 407373 | pages past the end of the file, not tried |
| 23 | areas of the kernel joined with the one before |
| 78 | areas to which `READ` was added |
| 0 | differences |

What does not come from the file is left out by name. An area with any other name is a difference.

| Areas | Left out | Reason |
| ---: | --- | --- |
| 4165 | `[stack]` | The kernel makes it before the file is mapped. Only its permission to execute is compared |
| 4165 | `[vdso]` | Code of the kernel |
| 8330 | `[vvar]`, `[vvar_vclock]` | Data of the kernel |
| 4165 | `[vsyscall]` | A fixed page of the kernel |
| 772 | the interpreter | Another file, which the crate does not load yet |

Zeroed mappings above 16 MiB are not read. `/proc/<pid>/smaps` says that the kernel has no page for them, and the page count of the emulator says the same. In a mapping that goes past the end of the file by more than 4096 pages, only those and the last one are tried.

To see that the comparison detects errors, 15 faults were put in the loader one at a time, such as clearing the last page of a read-only segment or taking the first `PT_GNU_STACK`. The hand-written files detected all of them.

**Address randomization.** The numbers of `Layout` are those of a process without randomization, so the comparison is exact only if it can disable it, with `personality(ADDR_NO_RANDOMIZE)`. Docker's system call filter refuses that call. Without the filter the run is exact, and that is the run above:

```sh
TAILJUMP_SECCOMP=unconfined ./dev.sh sh -c 'TAILJUMP_KERNEL_DIFF=1 cargo xtask load-diff --exact --programs samples/out'
```

`--exact` makes the command fail if randomization stayed on. CI runs it like this, on a machine that is thrown away after the job. The container keeps the rest of its limits: no network, no capability, an unprivileged user and a read-only root.

With the filter, which is the default, the kernel places every `ET_DYN` file at random. The comparison then takes one number from the process, `mmap_base` or `ELF_ET_DYN_BASE`, checks that randomization can produce it, and compares everything else exactly. The program break is checked to be on a page boundary and at most 1 GiB and a page above its place. Addresses of `ET_EXEC` files are exact in both modes. The output says which of the two happened.

**A segment over the top of the stack.** The kernel makes the stack before it maps the file, and writes the arguments of the program there after it. A segment with an address of its own can replace those pages in between, and then the arguments are inside the pages of the file. The crate does not make the stack yet, so such a process is counted apart and not compared: it is recognized by the address of the arguments, which the kernel records, being in a mapping of the file. It came up on a CI runner with five-level page tables, where one generated file of the 4305 does it and every other file agrees, in the exact mode. With four levels the same file reaches past the end of the address space and both sides kill it.

**What this does not show.** In the run above the temporary directory aligns large files to huge pages, so for the 183 static position-independent files of 2 MiB or more the base was still taken from the process: it was between 0 and 2 MiB less a page away from the number of `Layout`. The layout does not model that alignment. No kernel has been tried other than those of this machine and of the CI runners.

## Ignored: the program runs

The kernel does not look at these fields, or does not check them. The parser accepts the file and `Elf::anomalies` records what it saw.

| What the kernel ignores | `Anomaly` |
| --- | --- |
| A file shorter than the 64 bytes of the header | `ShortHeader` |
| `EI_CLASS` | `IdentClass` |
| `EI_DATA`. Every field is read as little-endian | `IdentData` |
| `EI_VERSION` | `IdentVersion` |
| `e_version` | `Version` |
| `e_ehsize` | `HeaderSize` |
| A program header table on top of the ELF header | `SegmentTableOverlapsHeader` |
| `e_shnum` of zero | `NoSectionTable` |
| `e_shentsize` | `SectionEntrySize` |
| `e_shoff`, even past the end of the file | `SectionTableOutsideFile` |
| `e_shstrndx` | `SectionNameIndex` |
| `p_align` that is not a power of two (`maximum_alignment` skips it) | `AlignmentNotPowerOfTwo` |
| File contents past the end of the file. Access raises `SIGBUS` later | `SegmentOutsideFile` |
| Segments that are writable and executable | `WritableAndExecutable` |
| Every `PT_INTERP` after the first | `ExtraInterpreter` |
| What follows the first NUL of the interpreter path | `InterpreterTruncated` |
| `PT_LOAD`s that are not in ascending order | `LoadOrder` |
| `PT_LOAD`s that overlap. The later one replaces the earlier one | `LoadOverlap` |
| The absence of any `PT_LOAD`. The process starts and faults | `NoLoad` |
| An entry point outside the segments | `EntryOutsideLoads` |
| An entry point in memory that is not executable | `EntryNotExecutable` |
| A program header table that no `PT_LOAD` contains, which makes `AT_PHDR` wrong | `SegmentTableNotLoaded` |

`EI_OSABI`, `EI_ABIVERSION`, the padding of `e_ident`, `e_flags`, `p_paddr`, unknown values of `p_type` and unknown bits of `p_flags` are ignored too. They have no anomaly, and their raw values are in `Header` and `Segment`.
