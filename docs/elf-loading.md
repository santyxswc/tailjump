# How the ELF parser follows the Linux loader

`tailjump-elf` accepts what the Linux kernel loads. This page maps every check of the kernel to what the crate returns.

> The behavior of the kernel was read from its source at the tags `v6.18` and `v7.3`. The tests of the crate assert what that reading predicts. A differential test, which runs generated files on a real kernel and compares what happens with the verdict of the crate, is added separately.

No condition that accepts or refuses a file differs between the two tags. Functions without a file name are in `fs/binfmt_elf.c`. "x86-64" means a 64-bit process with 4 KiB pages; the 32-bit loader of `CONFIG_COMPAT`, `binfmt_misc` and scripts are other formats and out of scope.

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
| `ET_DYN`, first segment with file contents: the span is not larger than the task size, or than the task size less `vm.mmap_min_addr` if the kernel chooses the address | `do_mmap`, `__get_unmapped_area`, `vm_unmapped_area` (`mm/mmap.c`) | `ENOMEM`, `EINVAL` if it wraps to 0 | `ImageTooLarge` |
| `p_filesz > 0`: `p_offset` and `p_vaddr` agree modulo the page size | `elf_map`, `vm_mmap` (`mm/util.c`) | `EINVAL` | `Misaligned` |
| `p_filesz > 0`: the mapping ends below 2^63 in the file | `vm_mmap`, `file_mmap_ok` (`mm/mmap.c`) | `EINVAL`, `EOVERFLOW` | `OffsetTooLarge` |
| The first mapped page is not below `vm.mmap_min_addr` | `cap_mmap_addr` (`security/commoncap.c`) | `EPERM` | `BelowMinimumAddress` |
| `p_vaddr` is below the task size | `load_elf_binary`, `__get_unmapped_area` | `EINVAL`, `ENOMEM` | `AddressAboveTaskSize` |
| `p_memsz` and `p_vaddr + p_memsz` are not above the task size | `load_elf_binary`, `__get_unmapped_area` | `EINVAL`, `ENOMEM` | `EndAboveTaskSize` |
| Writable segment with `p_memsz > p_filesz`: the page where the contents end has some byte of the file | `elf_load`, `padzero` | `EFAULT` | `ZeroFillOutsideFile` |
| `p_filesz` is not larger than `p_memsz` | `load_elf_binary` | `EINVAL` | `FileSizeAboveMemorySize` |
| Without `PT_INTERP`: `e_entry` plus the load bias is below the task size | `load_elf_binary` | `EINVAL` | `EntryAboveTaskSize` |

Details that are easy to get wrong:

* A segment with `p_filesz == 0` does not use `p_offset`. A segment with `p_memsz == 0` too maps nothing, and its address may be below the minimum.
* The load bias of an `ET_DYN` file is normally the kernel's choice, so the minimum address does not apply. The headers decide it in two cases, and the base address is then 0: an alignment above the task size, because the kernel rounds the base down to it; and a file without interpreter whose first `PT_LOAD` has no file contents, because no file mapping looks for a free range.
* The sum of `e_entry` and the bias wraps. An `ET_DYN` file with an entry point such as `0xfffffffffffff000` passes the check, with an address just below the image. `EntryAboveTaskSize` is reported only if every base address leads to the failure.

`Ok` means that the headers and the size of the file predict no failure. These causes are not visible in the file, and the crate does not report them:

* everything about the interpreter file: missing, not ELF (`ELIBBAD`), or not loadable;
* permissions, `noexec` mounts, resource limits, memory accounting and security modules;
* collisions that depend on the layout, such as an `ET_EXEC` segment on top of the stack (`EEXIST`) or an `ET_DYN` file whose distances do not fit around the chosen base address.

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
