# tailjump-linux

What the Linux kernel does for a process, inside the tailjump emulator.

It is under construction. The module `binfmt` maps an ELF file into the memory of the emulated program:

* **The image of the kernel, byte for byte.** Addresses, permissions, what the last page of a segment contains, the zeros after it, segments that overlap or are out of order. A test loads the same files with the running kernel and compares every byte.
* **The same addresses every time.** They are those of a process without address randomization.
* **Only what the kernel reads.** A destroyed section table makes no difference.
* **Every failure is a value.** It says whether Linux would kill the process or a limit of the emulator was exceeded, and leaves the memory as it was.
* **Sizes are not trusted.** A file that declares a terabyte of zeros costs one entry in a table.

```rust
use tailjump_core::mem::AddressSpace;
use tailjump_linux::binfmt::{Layout, load};

fn demonstrate(file: &[u8], space: &mut AddressSpace) -> Result<(), Box<dyn std::error::Error>> {
    let elf = tailjump_elf::parse(file)?;
    let image = load(file, &elf, space, &Layout::default())?;
    println!("starts at {:#x}, heap at {:#x}", image.entry, image.program_break);
    for mapping in space.mappings() {
        println!("{} {}", mapping.range, mapping.permissions);
    }
    Ok(())
}
```

`binfmt` also makes the initial stack: the arguments, the environment and the auxiliary vector, in the order and at the addresses of Linux. `exec` does all of it, and gives a processor, a memory and a process that are ready to run.

`syscalls` answers the system calls of the program. Each one is a file and an entry in a table. They are those that the stubs of UPX and static programs in C need: memory, files, output, time, and what a C library asks for when it starts, with the errors of Linux in the same order. Any other call returns `ENOSYS` and is recorded, or ends the run if the process is strict. `dispatch_with` tells an observer every byte that a call writes and every change to the mappings. `signal` says which signal an exception of the processor becomes.

`describe` says what a system call asks for: the names of its arguments, and the paths, flags, data and network addresses in them. It works before the call is answered, also for those that the emulator does not have. `execve` ends the run with the path and the arguments of the other program. `exec_raw` starts bare code, such as shellcode, instead of an ELF file.

`files` has the only files that exist for the program: itself, and those that the embedder gives as bytes. The crate has no way to reach the files of the host.

`clock` counts time in instructions and `random` makes bytes from a seed, so every run is the same. `network` keeps where the program wanted to connect. Nothing is sent.

The interpreter is not here yet. The crate is `no_std` with `alloc`, and its lints deny panics, unchecked indexing and unchecked arithmetic. How the kernel loads a file, and how that was measured, is in [the document about ELF loading](https://github.com/santyxswc/tailjump/blob/main/docs/elf-loading.md).
