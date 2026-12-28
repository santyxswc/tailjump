---
status: accepted
date: 2026-12-27
---

# Build the samples of other compilers and of a changed UPX in stages of the image

## Context and Problem Statement

All the packed samples were C or assembly, with musl, packed with releases of UPX. Go and Rust programs are common in malware for Linux, and so is a UPX that somebody changed. `upx -d` only knows the formats that UPX writes.

How are these samples made, so that anybody can repeat them, and without binaries in the repository?

## Decision Drivers

* Everything comes from sources, with a checksum for each one, and nothing is downloaded when the samples are built.
* A difference in the results must come from the change, and not from how UPX was compiled.
* The image of the samples is built in CI and on small disks.

## Considered Options

1. Stages of the same image, from which only the programs are copied
2. The compilers in the image of the samples
3. Change the bytes of the stub in a file that is already packed

## Decision Outcome

Chosen option: "Stages of the same image".

* **C with glibc, and Rust.** Compiled in the base of the development image, which is there anyway.
* **Go.** The official image, by its digest.
* **UPX 5.3.1.** Its source and the tools that its authors publish for its stubs, both in `builder/tools.lock`. The assembler and the compiler of the stubs are the same ones that they use. Before anything is changed, the four stubs for x86-64 are compiled and compared with those of the release. They are equal byte by byte.

The changes are patches in `samples/src/upx`:

| Change | What it does |
| --- | --- |
| `marks` | Other magic numbers in the packer and in the stub, and no text with the name and the version |
| `constants` | Another constant in the three NRV formats, in the compressor and in the decoder, so no other decoder reads them |
| `xor` | The program is encrypted before it is compressed, and the stub decrypts it |
| `order` | The pieces of the second stage in another order, with all the decoders |
| `all` | The four together |

### Consequences

* Good, because the stub is a new program and not one with edited bytes.
* Good, because the image grew from 411 to 467 MB, and has no new compiler.
* Bad, because building it downloads about 160 MB more, half of them for Go, and takes three minutes more.
* Bad, because UPX compiled from its source does not have the NRV library of the releases, which is not free. It has UCL, which compresses less. The format is the same, and the files are 7 % larger.
* Bad, because they are changes of ours. What people change in real malware was not studied.

### Confirmation

`samples/src/upx/build.sh` fails if the stubs without changes are not those of the release. `samples/build.sh` runs every sample, and `samples/upx.sh` writes down what the official `upx -d` does with it.

## Pros and Cons of the Options

### The compilers in the image

* Good, because `samples/build.sh` would do everything.
* Bad, because they take more than 1 GB, and Go does not need to be there to pack what it made.

### Change the bytes of a packed file

* Good, because it needs nothing. `samples/src/tamper.c` does it for the headers.
* Bad, because the compressed data is made by the packer. An encryption or another format needs both sides.
