# Contributing

The project is at an early stage. This file grows with it: how to build and test is added together with the code it describes.

## Development environment

Nothing is installed on your machine except Docker. The compiler and every tool run in containers built from pinned images, without network access. The reasons are in [ADR 0009](docs/adr/0009-development-tools-in-containers-without-network.md).

```sh
./dev.sh images                 # build the images once (about 3 GB)
./dev.sh fetch                  # download dependencies: the only step with network
./dev.sh cargo test             # any command runs offline, as your user
./dev.sh nightly cargo fuzz ... # the pinned nightly toolchain
./dev.sh samples make ...       # the sample compilers and the UPX releases
./dev.sh disk                   # what the environment takes on disk
./dev.sh clean                  # give the build volume back; --all removes everything
```

Tool versions and their checksums live in `builder/tools.lock`. CI installs from the same file.

Each checkout, including a git worktree, builds into its own volume, so two of them never share compiled output.

## Dependencies

A third-party crate is admitted, not just added. CI refuses a change unless:

- its license is on the allow-list in `deny.toml`, it comes from crates.io, and no advisory is open against it (`cargo deny check`);
- it has an audit, imported from one of the organizations listed in `supply-chain/config.toml` or written here, or an exemption recorded with the change (`cargo vet`);
- the version is at least a week old, which `.cargo/config.toml` makes cargo enforce when it resolves versions.

The crates that interpret the sample take no third-party dependency without a decision record.

```sh
./dev.sh fetch                          # also downloads the advisory database
./dev.sh cargo deny --frozen check      # the admission rules, offline
./dev.sh cargo vet --locked             # every dependency is vetted
./dev.sh fetch --audits                 # refresh the imported audit sets
./dev.sh fetch --exempt                 # record what no audit covers as exemptions
```

## Samples

Every sample in this repository is a program written for it, kept as source and built in CI. No compiled binary is committed, and no real malware is ever added, attached to an issue or linked from one. To report a problem found with a live sample, give its SHA-256.

Analyze real malware **only in an isolated virtual machine without network access**. tailjump does not run the sample, but it is not a sandbox, and the output of unpacking malware is malware.

To build them and check what `tailjump info` reports about each one:

```sh
./dev.sh samples sh samples/build.sh                  # compile and pack into samples/out
./dev.sh cargo build --release --locked -p tailjump-cli
./dev.sh sh samples/e2e.sh
```

`samples/out/MANIFEST` lists what was built, and which UPX releases refused which sample.

## Commits and pull requests

- Use [Conventional Commits](https://www.conventionalcommits.org/) (`feat:`, `fix:`, `docs:`, `ci:`, ...), with the part of the project as scope when there is one, as in `feat(elf): ...`.
- Sign your commits.
- Open pull requests against `main`. CI must be green before merging.
- Keep a pull request focused on one change and include tests for it.
- A design decision that changes gets a new [decision record](docs/adr/README.md) that supersedes the old one.

Report security problems privately as described in `SECURITY.md`.
