# The packer of this repository

`testing/toypack` packs static ELF programs. It exists to measure `tailjump unpack` with something that is not UPX and that lies when it is told to, and whose right answer is known. It is never published, and no packed file is in the repository: `cargo xtask matrix` makes them in memory, and [`unpacking.md`](unpacking.md#the-results-on-a-packer-that-is-not-upx) has the results.

**It protects nothing.** The keys are in the file, next to what they decrypt. A packed program does what the program did and nothing else: the stubs make two system calls, `mmap` and `mprotect`, and a third one, `exit`, if one of those fails.

## Using it

```sh
./dev.sh samples sh samples/build.sh      # assembles the stubs into samples/out/toypack
./dev.sh cargo run -p toypack -- --layers 3 --decoy samples/out/hello-static target/packed
```

| Option | What it does |
| --- | --- |
| `--layers N` | How many encrypted layers there are, one inside another, from 1 to 3 |
| `--separate` | Each layer starts in a page of its own. Without it, it starts right after the code that decrypts it, in the same page |
| `--decoy` | The first layer generates a function and calls it, before decrypting anything |
| `--split` | The loader writes half of the program, and code that the loader generates writes the other half |
| `--farewell` | More generated code runs between the loader and the program, when the program is complete |
| `--lie WHAT` | A step of the packer pretends to be the start of the program: `header`, `auxv`, `stack` or `code`. It can be repeated. The step is the loader, which then needs a layer before it that prepares the lie, or the farewell |
| `--wipe-header`, `--keep-auxv`, `--no-page-size` | The real program starts without its ELF header in memory, without a corrected `AT_ENTRY`, or without `AT_PAGESZ` |
| `--move-stack` | The real program starts with a copy of its arguments, environment and auxiliary vector, 4096 bytes lower |

It packs programs with a fixed address and position-independent ones. It refuses dynamic programs, those whose program headers are not in memory, and those that use the addresses from `0x10000000` on, where the packed file is.

## The format

A packed file is an ELF file with one segment that can be read, written and executed. It has no sections and nothing that identifies the packer.

```text
0x00   ELF header
0x40   the only program header
0x78   layer 1      in the clear: the stub, and its parameters at its end
       layer 2      encrypted by the parameters of layer 1
       layer 3      encrypted twice
       loader       encrypted once more: the stub and its parameters
         records    one for each segment: address, sizes, position, permissions
         contents   the bytes of each segment
```

Each layer decrypts all that is after it, where it is, and jumps there. That is why the memory of the program never exists before the loader runs, and why every layer is generated code for whoever follows the writes.

**The cipher** is a linear congruential generator of 64 bits, `state = state × 6364136223846793005 + 1442695040888963407`. The highest byte of each state is combined with a byte of the text by `xor`. It hides the bytes from who reads the file, which is all that it is for.

**The parameters of a layer**, 40 bytes: `flags` and the distance from the ELF header, of 32 bits; the key, the size of the next layer and the address of the ELF header, of 64; and the distance to the next layer, of 32, with 32 bits of padding.

**The loader** asks for the memory of the program at its address, or anywhere if it is position-independent. It copies each segment, sets the permissions, corrects `AT_PHDR`, `AT_PHNUM` and `AT_ENTRY` in the auxiliary vector, clears every register and jumps. Its 72 bytes of parameters are in `testing/toypack/src/format.rs`, and a test compares the constants there with those of the assembler.

## The lies

UPX tells the truth: it leaves the ELF header of the program in memory and corrects `AT_ENTRY`, and `tailjump` uses both. A packer can say the same about any other address.

| Lie | What the stub does |
| --- | --- |
| `header` | Writes the address of the step in `e_entry` of the packed file, in memory |
| `auxv` | Writes it in `AT_ENTRY` |
| `stack` | Leaves RSP where the kernel put it at that step, and moves it at the others |
| `code` | Puts `xor ebp, ebp` as the first instruction of the step |

Before the program starts everything is put right again, except for what `--wipe-header`, `--keep-auxv` and `--no-page-size` take away, and for the place of the stack with `--move-stack`. That last one is there because of [a rule of `tailjump`](unpacking.md#a-step-that-leaves-the-stack-as-it-found-it) that looks at RSP, to measure what it takes to get around it. All of the packed programs work: the matrix runs each one on the processor of the machine before it unpacks it.
