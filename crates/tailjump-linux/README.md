# tailjump-linux

What the Linux kernel does for a process, inside the tailjump emulator.

It is under construction. What exists is the module `binfmt`, which maps an ELF file into the memory of the emulated program:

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

The interpreter, the initial stack and the system calls are not here yet. The crate is `no_std` with `alloc`, and its lints deny panics, unchecked indexing and unchecked arithmetic. How the kernel loads a file, and how that was measured, is in [the document about ELF loading](https://github.com/santyxswc/tailjump/blob/main/docs/elf-loading.md).
