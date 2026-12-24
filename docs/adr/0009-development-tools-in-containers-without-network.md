---
status: accepted
date: 2026-12-24
---

# Run every development tool in a container without network access

## Context and Problem Statement

Building a Rust project runs code that its author did not write. A dependency can ship a build script or a procedural macro, and both run with the permissions of whoever types `cargo build`. A project that analyzes hostile files should not ask its contributors to trust the whole dependency tree with their machine. It also needs the same compiler and the same tools on every machine and in CI, or a result cannot be compared with another.

Where do the compiler and the tools run, and what can they reach?

## Decision Drivers

* A build must not be able to reach the network, the user's files outside the repository, or the user's credentials.
* The versions of the compiler and of each tool are fixed, and the same on every machine and in CI.
* A downloaded tool is verified before it is used.
* Nothing is installed on the host apart from a container engine.
* The disk the environment takes is known and can be given back.

## Considered Options

1. Pinned images, and containers without network for everything except one download step
2. Tools installed on the host with `rustup` and `cargo install`
3. A Nix flake

## Decision Outcome

Chosen option: "Pinned images, and containers without network for everything except one download step".

* **Two images.** One has the compiler and the tools, with a second stage that adds the pinned nightly compiler that fuzzing needs. The other builds the samples and holds several UPX releases. Base images are pinned by digest.
* **One list of tools.** `builder/tools.lock` gives the version, the SHA-256 and the address of each tool. `builder/install-tool.sh` downloads, verifies and installs. The images and the CI workflows call the same script, so they cannot drift apart.
* **One entry point.** `./dev.sh` runs a command in a container with no network, as the calling user, with every capability dropped, a read-only root file system, and limits on processors, memory and processes.
* **One step with network.** `./dev.sh fetch` downloads the dependencies named in the lock file. Cargo does not run build scripts while it fetches. Everything after that runs offline.
* **The repository is mounted writable and its git metadata read-only.** Formatters and lock files have to write to the repository, and what a build writes there shows up in `git status`. A hook written into `.git` would not show up, and it would run on the host at the next commit.
* **The disk is budgeted.** Images and volumes carry a label. `./dev.sh disk` adds them up and fails above the budget, and `./dev.sh clean` removes only what carries the label.

### Consequences

* Good, because a build script of a dependency runs without network, without the user's home directory and without privileges.
* Good, because the compiler and the tools are the same everywhere, and updating one is a reviewed change to one file.
* Good, because the host needs nothing but a container engine.
* Bad, because the images take a few gigabytes of disk and a container adds a little time to every command.
* Bad, because the container shares the kernel of the host. This is a reduction of what a build can reach and not a security boundary against a kernel exploit.
* Bad, because an editor that runs the compiler on the host is outside this protection. The reference result is the one from the container.
* Bad, because the step that downloads dependencies still trusts the registry and the network. The lock file, the waiting period for new versions and the admission checks for dependencies cover that part.

### Confirmation

A smoke test, run in CI whenever the environment changes, builds the images and checks through `dev.sh` that a connection attempt fails, that the root file system and the git metadata cannot be written, that the user inside is the calling user, and that the toolchains, the fuzzer and the sample compilers work offline.

## Pros and Cons of the Options

### Pinned images and containers without network

* Good, because isolation and reproducibility come from the same mechanism.
* Bad, because of the disk and the dependence on a container engine.

### Tools on the host

* Good, because it is what most Rust projects do, and it is fast.
* Bad, because every build script runs with the user's permissions and with network access.
* Bad, because the versions of the tools differ between machines unless each contributor keeps them in step by hand.

### A Nix flake

* Good, because it pins the whole environment precisely.
* Bad, because it does not isolate the build from the network or from the user's files by itself, and it asks every contributor to install and learn Nix.

## More Information

* [Threat model](../threat-model.md), on a compromised dependency.
* Cargo book, build scripts: <https://doc.rust-lang.org/cargo/reference/build-scripts.html>
