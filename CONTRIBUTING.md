# Contributing

How to build, test and change tailjump. [`docs/architecture.md`](docs/architecture.md) says which part does what, and which one can know which.

## Reporting bugs

Open an issue in the [issue tracker](https://github.com/santyxswc/tailjump/issues). Questions and feature requests go there too. For a bug, include:

- the output of `tailjump --version`, or the commit you built;
- the exact command line and the output;
- the smallest input that reproduces the problem. If it is a live malware sample, give its SHA-256 and never the file.

A security problem is not reported in an issue. [`SECURITY.md`](SECURITY.md#scope) says what counts as one and how to report it privately.

This is a personal project maintained on a best-effort basis. Expect an answer within about a week.

## Development environment

Nothing is installed on your machine except Docker. The compiler and every tool run in containers built from pinned images, without network access. The reasons are in [ADR 0009](docs/adr/0009-development-tools-in-containers-without-network.md).

```sh
./dev.sh images                 # build the images once (about 4 GB)
./dev.sh fetch                  # download dependencies: the only step with network
./dev.sh cargo test             # any command runs offline, as your user
./dev.sh nightly cargo fuzz ... # the pinned nightly toolchain
./dev.sh samples gcc ...        # the sample compilers and the UPX releases
./dev.sh disk                   # what the environment takes on disk
./dev.sh clean                  # give the build volume back; --all removes everything
```

Tool versions and their checksums live in `builder/tools.lock`. CI installs from the same file.

### Versions of the images

No version of a package changes by itself ([ADR 0044](docs/adr/0044-packages-of-the-images-by-digest-and-by-snapshot.md)). To change one on purpose:

- **Debian.** Change the digest of the base image in `builder/*.Dockerfile`. `apt-get` installs the packages of the day that image was made. `dev.Dockerfile` and `samples.Dockerfile` have the same base, so change both. To add a package, add its name after `builder/debian-snapshot.sh` has run, without a version.
- **The compiler, the linker and the musl of the samples.** Change the digest of `rust:...-alpine...` in `builder/samples.Dockerfile`. Do not use `apk add`: Alpine does not keep old versions.
- **NASM, fortify-headers, UPX and the other tools.** Change the line in `builder/tools.lock`, with the new sha256.

If the image of the samples changes, compare the samples before and after:

```sh
./dev.sh samples sh samples/build.sh
(cd samples/out && find . -type f -exec sha256sum {} +) | sort -k 2 > before.txt
./dev.sh images samples         # with the new version
./dev.sh samples sh samples/build.sh
(cd samples/out && find . -type f -exec sha256sum {} +) | sort -k 2 | diff before.txt -
```

If one is different, write the tables again as [Samples](#samples) says, and put the new numbers in the same pull request.

Each checkout, including a git worktree, builds into its own volume, so two of them never share compiled output.

## Coding standard

Rust code is formatted with `rustfmt` and passes Clippy with the pedantic lints of the workspace, whose few exceptions are listed with their reasons in `Cargo.toml`. CI treats every warning as an error.

```sh
./dev.sh cargo fmt --all --check
./dev.sh cargo clippy --workspace --all-targets --locked -- -D warnings
```

### Documenting code

Every code file starts with a header that has `@file`, `@brief`, `@author`, `@date` (creation), `@since` and `@copyright`, in that order, in the comment syntax of its language. Code means Rust, C, assembly, shell, Python, Dockerfiles and the GitHub workflows. Markdown files do not carry the header, and neither do configuration and data files; they keep plain comments. In Rust, items are also documented with tags. The convention is described in [ADR 0007](docs/adr/0007-documentation-tags-inside-rustdoc.md), and CI enforces it:

```sh
./dev.sh cargo xtask doc-style
```

### Documents

Every link between the documents has to lead somewhere. The check needs no network, and does not look at links to other sites:

```sh
./dev.sh cargo xtask links
```

[`docs/labbook.md`](docs/labbook.md) is made from the tables of `docs/unpacking.md` and `docs/anti-emulation.md`. After they change, write it again with `./dev.sh cargo xtask labbook --write-doc`. The CI writes all of these again from its own run, and fails if one is different. A group that is not all right needs its cause in `xtask/src/labbook/causes.rs`.

[`demo/unpack.txt` and `demo/yara.txt`](demo/README.md) are what the demonstrations print. If a change of the report changes one, make it again.

## Tests

A change that adds or changes behaviour MUST come with automated tests for it. A bug fix MUST come with a regression test: one that fails without the fix. CI runs the tests on every pull request and fails when line coverage of the shipped crates is below 97%.

```sh
./dev.sh cargo test --workspace --locked
```

### Differential tests

What an instruction does is not checked only against what its author understood of the manual. `cargo xtask difftest` executes the same random states on the emulator, on the processor of your machine and on Unicorn, and fails on a difference that is neither undefined by the architecture nor explained. What is compared, and the known differences, are in [docs/fidelity.md](docs/fidelity.md).

```sh
./dev.sh cargo xtask difftest                           # a minute the first time, to compile Unicorn
./dev.sh cargo xtask difftest --cases 10000 --least 10000 --sequences 100000   # what CI runs, minutes more
./dev.sh cargo xtask difftest --only adc --seed 7 --save target/failures
./dev.sh cargo xtask difftest --only sequence --index 5  # one sequence again
./dev.sh cargo xtask difftest --reference native        # without compiling Unicorn
./dev.sh cargo test -p difftest --features unicorn      # the saved cases
```

Without `--reference`, one that is not available is left out with a notice.

When there is a difference:

1. Read the case that is printed. It is already the smallest one that fails in the same way, and the seed, the instruction and its number (`--only NAME --index N`) execute it again.
2. Find out who is right, in the manuals and in the source of Unicorn. The processor has the last word, except for what depends on its model.
3. If the emulator is wrong, correct it. If the result is undefined, the table is in `testing/difftest/src/undefined.rs`, and a test compares it with the one of the emulator. If one of the references departs from the architecture, add an entry to `testing/difftest/src/explain.rs`, as narrow as the reason, with a link, and with the vendor if only the processors of one do it.
4. Copy the case to `testing/difftest/regressions/`, or a sequence to `testing/difftest/sequences/`. For an explanation, the name of the file is its `id`. The CI has processors of AMD and of Intel, and the one of a run is in the report: a failure that you cannot repeat on yours is there in full.
5. Print the tables of the document again: `./dev.sh cargo xtask difftest --write-doc`. The results in it are those of a complete run with `--record`.

To compare another implementation, implement the trait `Processor` of the crate `difftest` for it, check it with `contract::check`, and add it to `SOURCES` in `testing/difftest/examples/campaign.rs` and to `tests/suite/main.rs`.

These crates are never published, and nothing that ships may depend on them, not even for its tests: `cargo xtask layers` fails if it does.

### Tests of the confinement

`testing/confined` confines itself as the command does, and then tries to read a file, to open a socket, to start a program and more. The tests fail in a machine without Landlock or seccomp; they are not skipped. `./dev.sh cargo run -p tailjump-cli -- doctor` says what yours has.

A system call that is not in the list of `crates/tailjump-sandbox/src/calls.rs` ends the process with `SIGSYS`, and a shell says 159. If a change needs another one, first see whether it can be made before the confinement. A new entry in the list needs a comment that says who makes it.

`cargo llvm-cov` builds programs that write a file when they end, so their confinement is weaker and the tests of what the kernel refuses are ignored. The CI runs them again without coverage.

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
./dev.sh fetch --suggest                # what is left to audit, and how much it is
./dev.sh fetch --exempt                 # record what no audit covers as exemptions
```

## Compatibility of the published crates

The crates are on crates.io, and each one depends on the others by a version that admits newer ones. Between two releases a public item may be added, and none may be taken away or changed: that needs a new major version. So a public struct that may grow is `#[non_exhaustive]` from its first release, and one that is not does not get a new field. The CI compares every pull request with the last release, and this does the same:

```sh
mkdir -p .tools/baseline && git archive "$(git describe --tags --abbrev=0)" | tar -x -C .tools/baseline
./dev.sh cargo semver-checks check-release --workspace --release-type minor --baseline-root .tools/baseline
```

## Speed, and changes on purpose

A change of what executes the instructions is measured before and after, in turns, with nothing else heavy running:

```sh
./dev.sh cargo xtask bench --cpu 5 --json target/before.json   # with the old code
./dev.sh cargo xtask bench --cpu 5 --compare target/before.json
```

If more instructions are decoded, or more accesses search for their page, `--check` fails, and the CI does too. [What the numbers mean](docs/performance.md#how-it-is-measured) is written down.

A new instruction needs a test that notices when it is wrong. `cargo mutants` says whether there is one. It is not in the images:

```sh
sh builder/install-tool.sh --dest .tools cargo-mutants
./dev.sh sh -c 'PATH=/work/.tools:$PATH sh xtask/mutants/run.sh core target/mutants --file crates/tailjump-core/src/exec/alu.rs'
./dev.sh cargo xtask mutants 1 target/mutants
```

If a change that survives makes no difference, it goes into `xtask/mutants/survivors.txt` with the reason.

## Fuzzing

The code that reads a sample is fuzzed with libFuzzer. The targets are in `fuzz/fuzz_targets/`, and each one asserts properties of the result, not only that there is no crash. Run all of them, or some, for a number of seconds each:

```sh
./dev.sh images stable nightly
./dev.sh fetch fuzz
./dev.sh nightly sh fuzz/run.sh 60
./dev.sh nightly sh fuzz/run.sh 600 parse truncate
```

The seed corpus is generated by `fuzz/src/bin/seeds.rs`, by `decode_seeds.rs` for the decoder and by `step_seeds.rs` for the execution of an instruction and of a program, and by `unpack_seeds.rs` for the unpacking engine, into `fuzz/corpus/`; `syscall` starts without seeds. So no binary file is committed. A failing input is written to `fuzz/artifacts/<target>/`. CI runs the targets on every change to them, to the parser, to the memory, to the loader, to the decoder, to the execution, to the unpacker or to the library, and longer once a week, from the corpus of the week before; it attaches the reproducers to a failed run.

To turn a reproducer into a regression test:

1. Replay it, and then make it smaller:

   ```sh
   ./dev.sh nightly cargo fuzz run --target x86_64-unknown-linux-gnu <target> fuzz/artifacts/<target>/<file>
   ./dev.sh nightly cargo fuzz tmin --target x86_64-unknown-linux-gnu <target> fuzz/artifacts/<target>/<file>
   ```

2. For the target `decode`, add the bytes to the tables in `crates/tailjump-decode-iced/tests/suite/cases.rs`; the first eight bytes of the input are the address. For the targets `step` and `run`, the first byte is the length of the code, the code follows and the rest is the state, as `State::new` reads it in `crates/tailjump-decode-iced/tests/suite/state.rs`. For `step`, the regression test goes in `crates/tailjump-core/tests/suite/` with the decoded instruction, or in `execution.rs` next to that file with the bytes; for `run`, add the program to `programs.rs`, also there, and a test to `machine.rs`. For the target `syscall`, call `check` of a `Session` of `crates/tailjump-linux/tests/suite/calls.rs` with the same numbers in `syscalls.rs`, next to it. For the target `unpack`, the first five bytes are the limits, as the target reads them, and the rest is the code: add it to `crates/tailjump-unpack/tests/suite/programs.rs` and a test to `scenarios.rs` or `limits.rs`, next to it. For the others, write a test in the `tests/suite/` of the crate at fault that builds the same file from its parts, with the helpers in `build.rs`, or from its bytes (`od -An -v -tx1 <file>`), and asserts the property that failed. Never add the file itself.
3. See the test fail, fix the code, and see the test pass and the target accept the reproducer.

## Samples

Every sample in this repository is a program written for it, kept as source and built in CI. The only others are the four programs of UPX, copied from the samples image while building. The samples in Go, in Rust and with glibc, and the UPX with another stub, are compiled while the image is built, so a change in their sources needs `./dev.sh images samples`. No compiled binary is committed, and no real malware is ever added, attached to an issue or linked from one.

Analyze real malware **only in an isolated virtual machine without network access**. tailjump does not run the sample, but it is not a sandbox, and the output of unpacking malware is malware.

To build them, check what `tailjump info` reports about each one, compare `tailjump disasm` with `objdump`, run them with `tailjump run`, and unpack them:

```sh
./dev.sh samples sh samples/build.sh                  # compile and pack into samples/out
./dev.sh cargo build --release --locked -p tailjump-cli
./dev.sh sh samples/e2e.sh
./dev.sh sh samples/disasm.sh                         # about a minute
./dev.sh sh samples/run.sh
TAILJUMP_SECCOMP=unconfined ./dev.sh sh -c \
  'TAILJUMP_KERNEL_DIFF=1 cargo run --release -p xtask -- syscall-diff'
./dev.sh samples sh samples/upx.sh                    # what upx -d does
./dev.sh sh -c 'TAILJUMP_KERNEL_DIFF=1 cargo run --release -p xtask -- matrix'
```

`samples/out/MANIFEST` lists what was built and in which state, such as plain, packed or tampered. The states are described in `samples/build.sh`, and the answer that each one must get about packing is checked by `samples/e2e.sh`. Building takes about 30 seconds and 30 MB.

`samples/disasm.sh` fails on a disagreement that no category of [docs/disassembly.md](docs/disassembly.md) explains. Find out which tool is right before adding one. `--operands DIR` leaves every operand that differs in `DIR`.

`samples/run.sh` runs every static sample here and in the emulator, and compares them. When a kind of sample that did not run starts to work, let the script expect it, and update the table of [docs/running.md](docs/running.md).

`syscall-diff` runs each static sample on the kernel and in the emulator, and compares the initial stack, the system calls, how it ends, and the memory when a packed one gets to the original program. After a change to a system call, add its cases to `samples/src/calls.asm` or `samples/src/process.asm` too: they make calls that are wrong on purpose, and `samples/run.sh` compares what they return here and in the emulator.

`matrix` unpacks every packed sample, compares the result with the original program and runs it. It fails if fewer samples are right than what `RECORDED` says in `xtask/src/matrix/kinds.rs` and `own.rs`. If a change makes the numbers better, or adds samples, write the tables of [docs/unpacking.md](docs/unpacking.md) again with `matrix --write-doc`. A number that gets worse is recorded only with its explanation there.

It also packs some samples with [`toypack`](docs/toypack.md), the packer of this repository, with and without lies about where the program starts. To add a way to pack, add an option to `testing/toypack` and its combinations to `xtask/src/matrix/own.rs`. The engine is never changed to make a variant pass: first find out why it fails, and write it down.

After adding an instruction or a system call, write the list of `docs/support` again. CI fails if it is out of date:

```sh
./dev.sh cargo xtask support
```

After a change to the triage or to the samples, print the tables of [docs/triage.md](docs/triage.md) again and replace them there:

```sh
./dev.sh cargo run --release --locked -p tailjump --example triage_table
```

After a change to the run loop, the memory or the decoder, compare its speed with the table of [ADR 0014](docs/adr/0014-cache-by-page-version-and-hooks-that-stop.md):

```sh
./dev.sh cargo run --release --locked -p tailjump --example run_speed
```

### Programs that look for the emulator

`samples/redpills` has one C program for each technique of [docs/anti-emulation.md](docs/anti-emulation.md). To add one:

1. Write `samples/redpills/NAME.c` with one technique. It ends with one of the functions of `redpill.h`: `real()`, `emulated(why)`, or `unknown(why)` if it could not find out. `samples/build.sh` finds it.
2. It has to say `real` on real processors, also in the machines of the CI, which are virtual. If it measures time, noise and pauses can only make it say `real`: compare with a limit on one side, and add the program to the table of [docs/anti-emulation.md](docs/anti-emulation.md#what-real-means-on-a-real-processor).
3. Add its row to `xtask/src/redpills/rows.rs`, with the result that was measured and what closing the gap would cost.
4. Write the table again:

```sh
./dev.sh sh -c 'TAILJUMP_KERNEL_DIFF=1 cargo run --release --locked -p xtask -- redpills --write-doc'
```

It fails if a result is not the recorded one, also when the emulator is better than it was. A technique that starts to find the emulator is never removed from the table.

## Commits and pull requests

- Use [Conventional Commits](https://www.conventionalcommits.org/) (`feat:`, `fix:`, `docs:`, `ci:`, ...), with the part of the project as scope when there is one, as in `feat(elf): ...`.
- Sign your commits.
- Open pull requests against `main`. CI must be green before merging.
- Keep a pull request focused on one change, with its [tests](#tests).
- A change that a user would notice gets an entry under `Unreleased` in [`CHANGELOG.md`](CHANGELOG.md). A release takes its notes from there: before the tag, the entries move under a heading for the version, or the release workflow fails.
- A design decision that changes gets a new [decision record](docs/adr/README.md) that supersedes the old one.
