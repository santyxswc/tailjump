---
status: accepted
date: 2026-12-29
---

# Take the packages of the images from a digest or from a snapshot, and none from a live archive

## Context and Problem Statement

The base images had a digest and the downloaded tools a sha256, but what `apt-get` and `apk` installed on top was the version of the day. The tables of `docs/` are made from the samples, and the CI makes them again and fails if they differ. So a new musl, gcc, binutils or NASM in Alpine could move a table, and fail every pull request, without a change in this repository. An old version of the project could not be built again as it was either.

How do the images get the same packages on any day?

## Decision Drivers

* The bytes of a sample depend only on what is in the repository.
* It has to work in a year, and not only until the next update of a package.
* A new version is a change that somebody reviews.
* The samples and the tables stay as they are.

## What decides the bytes of a sample

| Where | Packages | What they decide |
| --- | --- | --- |
| Samples, Alpine | `gcc`, `binutils`, `musl`, `musl-dev`, `libgcc`, `fortify-headers`, `nasm`, and the libraries that `gcc` and `ld` load | Every sample in C with musl and in assembly |
| Samples, Alpine | `g++`, `libstdc++-dev`, `make`, `patch`, `file`, which `build-base` brings | Nothing. They are not used, and are not in the image any more |
| Samples, Debian | `gcc`, `libc6-dev` and `binutils` of the base image | The samples with glibc and those in Rust. They always had the digest of the base |
| Samples, Debian | `g++`, `cmake`, `make`, `patch`, `perl-base`, `python3`, `libc6:i386`, `zlib1g:i386` | The UPX with other stubs, and so what it packs |
| Samples, Debian | `ca-certificates`, `curl`, `xz-utils` | Nothing. What they download has a sha256 |
| Development | `cmake`, `make`, `pkg-config`, `libclang1`, `libclang-common-19-dev`, and `g++` for the nightly | No sample. They compile Unicorn and libFuzzer, so they could change a run of the differential tests |
| Development | `ca-certificates`, `curl`, `git`, `xz-utils` | Nothing |
| Comparison | `gcc`, `libc6-dev`, `make` | blink, and the Python packages without a wheel |
| Comparison | `libmagic1t64` | What upx-recovery-tool thinks that a file is, and so its column |
| Comparison | `curl`, `xz-utils` | Nothing |

## Considered Options

For Debian:

1. The snapshot of the day of the base image
2. A snapshot with a date of its own
3. `package=version` in the live archive

For Alpine:

1. An official image that already has the compiler, by its digest, and the rest from its sources
2. `package=version` in the live repository
3. A list of the installed versions in the repository, and a build that fails if they are others
4. An image of our own with the packages, in a registry

## Decision Outcome

### Debian: the snapshot of the day of the base image

snapshot.debian.org keeps every version. The official images of Rust and Python are made from it, and say in a comment of `debian.sources` which snapshot it was. `builder/debian-snapshot.sh` puts that address in the place of the live one, and fails if there is none. So there is no date to write: the digest of the base image decides both.

A snapshot expires, because its `Release` file is old, so that check is off. The signature of Debian is still checked, and the address is `https`.

A date of its own could be older than the base image after an update of the digest, and `apt` cannot install a `libc6:i386` that is not the version of the `libc6` that is there. `package=version` breaks the build when Debian takes the version away, and does not cover the dependencies.

### Alpine: nothing is installed with `apk`

Alpine only has the last revision of each package of a branch, and no archive of the others. So a pin or a list cannot bring a version back: it only says that it is gone, and until somebody accepts the new one nothing can be built, and neither can the old commits.

The official image `rust:1.100.1-alpine3.25` has `gcc`, `binutils` and `musl-dev` inside, in the revisions that the samples were made with. Its digest keeps them. Its Rust is removed, and the rest is copied to an empty image.

Two things are not in it, and come from their sources through `builder/tools.lock`:

* **NASM**, compiled in the Debian stage, static.
* **fortify-headers**, a few headers that the `gcc` of Alpine looks for before those of musl. If they are missing there is no error, and the code is different.

An image of our own would be one more thing to publish and to trust.

### UPX with other stubs is compiled in a fixed directory

It was a directory with a random name, and UPX has the paths of its sources inside. Each build gave other bytes of the packer, although it packed the same.

### Consequences

* Good, because two builds without cache give the same packages, and the same programs in `/opt`.
* Good, because the 786 files of `samples/out` are the same bytes as before.
* Good, because the image of the samples went from 467 to 354 MB.
* Good, because an old commit can be built again with its own packages, from this one on.
* Bad, because the security updates of Debian and Alpine only arrive with a new digest. Dependabot proposes it every week. The containers have no network, except to download dependencies.
* Bad, because the build depends on snapshot.debian.org, which is slower than the mirrors and is sometimes down. `apt` tries five times. The build fails then, and never uses another version.
* Bad, because the first build downloads 355 MB to get the compiler of the samples, and most of it is a Rust that is thrown away.
* Bad, because Docker Hub has to keep the digests, and nasm.us and GitHub their archives. That was already so for the base images and the tools. If one is gone, the build fails.

### Confirmation

The build fails if a base image does not say its snapshot, if a sha256 is another one, or if a digest is gone. `samples/src/upx/build.sh` still compares the stubs with those of the release. The CI makes the tables again from the samples.

## More Information

* [ADR 0009](0009-development-tools-in-containers-without-network.md), [ADR 0032](0032-samples-from-other-compilers-and-another-stub.md) and [ADR 0037](0037-compare-with-other-tools-in-an-image-apart.md), on the three images.
* [How to change a version on purpose](../../CONTRIBUTING.md#versions-of-the-images).
