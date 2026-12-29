# Supply chain

tailjump is meant to be run on files that someone wrote to attack whoever opens them. The tool itself should not be one more thing to take on trust. This document says how to check a release, which controls stand behind it and where each one lives, and what they do not cover.

## Verify a release

Each release has seven files. For each architecture there is an archive, its bill of materials (`.cdx.json`) and its signature (`.sigstore.json`), and `SHA256SUMS` covers the archives and the bills of materials. The commands need the [GitHub CLI](https://cli.github.com), logged in to any account.

```sh
tag=v1.1.0
archive=tailjump-1.1.0-x86_64-unknown-linux-musl.tar.gz   # or aarch64
gh release download "$tag" --repo santyxswc/tailjump
sha256sum --check SHA256SUMS
```

The checksums show that the download is complete. They say nothing about who made the files, because whoever could replace an archive could replace `SHA256SUMS` too. The next commands are the ones that answer that. The signatures are not in `SHA256SUMS` because they need no checksum: a signature that was altered, or that belongs to another archive, does not verify.

**Who built it, and from what.** This passes only if the archive was built by the release workflow of this repository, from that tag, on a machine of GitHub:

```sh
gh attestation verify "$archive" --repo santyxswc/tailjump \
  --signer-workflow santyxswc/tailjump/.github/workflows/build-release.yml \
  --source-ref "refs/tags/$tag" --deny-self-hosted-runners
```

The same check works without a connection, with the signature that comes next to the archive. On a machine with network, save the keys that signatures are checked against with `gh attestation trusted-root > trusted_root.jsonl`. Then, on the isolated one:

```sh
gh attestation verify "$archive" --bundle "$archive.sigstore.json" \
  --custom-trusted-root trusted_root.jsonl --repo santyxswc/tailjump \
  --signer-workflow santyxswc/tailjump/.github/workflows/build-release.yml \
  --source-ref "refs/tags/$tag" --deny-self-hosted-runners
```

**What is inside.** The bill of materials is signed as well, by the same workflow. This checks the signature and that the file next to the archive is the one that was signed. It prints `true`:

```sh
gh attestation verify "$archive" --repo santyxswc/tailjump \
  --signer-workflow santyxswc/tailjump/.github/workflows/build-release.yml \
  --source-ref "refs/tags/$tag" --deny-self-hosted-runners \
  --predicate-type https://cyclonedx.org/bom --format json |
  jq --slurpfile sbom "${archive%.tar.gz}.cdx.json" \
    'any(.[]; .verificationResult.statement.predicate == $sbom[0])'
```

**That the release has not changed since it was published:**

```sh
gh release verify "$tag" --repo santyxswc/tailjump
gh release verify-asset "$tag" "$archive" --repo santyxswc/tailjump
```

The release workflow runs these checks on the published files after every release. If its last job is red, do not use that release.

### The container image

`ghcr.io/santyxswc/tailjump` has an image for each version since ADR 0034, for amd64 and arm64. It is made from the archives of the release, and nothing is compiled for it. [ADR 0034](adr/0034-an-image-made-from-the-released-archives.md) has the reasons.

A tag can be moved, and a digest cannot. The notes of the release have the digest. This passes only if the release workflow of this repository made that image, from that tag:

```sh
image=ghcr.io/santyxswc/tailjump@sha256:...   # from the notes of the release
gh attestation verify "oci://$image" --repo santyxswc/tailjump \
  --signer-workflow santyxswc/tailjump/.github/workflows/build-release.yml \
  --source-ref refs/tags/v1.1.0 --deny-self-hosted-runners
```

With `--predicate-type https://cyclonedx.org/bom` it checks the bills of materials, one for each platform. They are those of the archives.

Run it with less than Docker gives by default. It needs no network and no capability, and it writes only where you say:

```sh
mkdir -p results
docker run --rm --network none --read-only --cap-drop ALL \
  --security-opt no-new-privileges --user "$(id -u):$(id -g)" \
  --volume "$PWD/packed-program:/sample:ro" --volume "$PWD/results:/out" \
  "$image" unpack /sample -o /out/original --report /out/report.json
```

* **`--user`** makes the results yours. Without it the program is the user 65532, who probably cannot write in your directory or read a private sample.
* **The filter of Docker can stay.** tailjump confines itself inside of the container, with its own filter and with Landlock, and both filters apply. `docker run --rm "$image" doctor` says whether it works. It does with the default filter of Docker 29, and with `--security-opt seccomp=unconfined`, which is not needed.
* **If the container forbids Landlock,** as older versions of Docker and Podman do, there is no analysis and the exit code is 9. Update it. `--no-sandbox` leaves only the container around the sample.

To calculate the digest, put both archives of the release in `dist` and run the script that made it. It needs no Docker:

```sh
gh release download v1.1.0 --repo santyxswc/tailjump --pattern '*.tar.gz' --dir dist
builder/image.sh build 1.1.0 dist image
```

### Build it yourself

Signatures say who built a binary. Building it again says whether it matches the source, without trusting the builder. With Docker, for x86-64:

```sh
git clone --branch v1.1.0 https://github.com/santyxswc/tailjump && cd tailjump
./dev.sh images stable && ./dev.sh fetch
./dev.sh builder/release.sh build x86_64-unknown-linux-musl dist
sha256sum dist/*.tar.gz
```

The result should be the line of that archive in `SHA256SUMS`. If only the archive differs, compare the `tailjump` binary inside: another version of `gzip` can compress the same content differently. The development image does not include the arm64 target. That archive is built with the same script on an arm64 machine, after `rustup target add aarch64-unknown-linux-musl` and with `cargo-auditable` installed.

One thing outside the sources takes part in the result: the path of `cargo-auditable`. Cargo mixes the path of a program that wraps the compiler into the symbol names of the crates of the workspace, so the same sources give a slightly different binary when the tool is installed somewhere else. The script refuses to build unless it is at `/usr/local/bin/cargo-auditable`, which is where the development image and the release workflow have it. This was found by comparing the first build of the workflow with a local one.

The archive, and the image, also have a `licenses/` directory, with the license files of every third-party crate that takes part in the build. The script stops if a crate has none. The package of `iced-x86` declares the MIT license and carries no file with its text, so that text is kept in [`builder/licenses/`](../builder/licenses/README.md), taken from the repository of the crate at the commit its package was built from, and only used for that exact version. The notices of the Rust standard library and of musl, which are linked in too, are not there yet.

The binary carries the list of the crates it was compiled from, so tools such as `cargo audit bin` can check it for known vulnerabilities long after the release.

## What stands behind it

| Control | What it does | Where it lives |
| --- | --- | --- |
| Pinned actions | Every third-party action is named by its full commit SHA. The repository refuses to run one that is not | `.github/workflows/` |
| Pinned tools and images | The compiler has a fixed version, base images a digest, and each downloaded tool a SHA-256 that is checked before it is installed. The packages of Debian are those of the snapshot that the base image was made from, and nothing is installed from the live repositories of Alpine | `rust-toolchain.toml`, `builder/`, [ADR 0044](adr/0044-packages-of-the-images-by-digest-and-by-snapshot.md) |
| Waiting period | A new version of a dependency or an action is not proposed or resolved until a week after it was published | `.cargo/config.toml`, `.github/dependabot.yml` |
| Admission of dependencies | Allowed licenses, one registry, no C code in what ships, no open advisories, and an audit or a recorded exemption for each crate | `deny.toml`, `supply-chain/` |
| Builds without network | On a developer's machine, build scripts and macros of dependencies run in a container with no network and no access to the user's files | `dev.sh`, [ADR 0009](adr/0009-development-tools-in-containers-without-network.md) |
| Signed commits | `main` only accepts signed commits, through a pull request with its checks green | Branch protection |
| Workflow permissions | Tokens start with read access or none. Only the job that publishes can write to the repository, and only the one that pushes the image to the registry. Neither runs code from it. Workflows are linted by actionlint and zizmor | `.github/workflows/` |
| Reproducible build | Each target is compiled twice, from different directories and with different registry paths, and one different byte stops the release. The linker is the one of the pinned toolchain and the tools are at fixed paths, so the machine does not take part | `builder/release.sh` |
| Compatible versions | Every pull request is compared with the sources of the last release. A public item of a published crate that was taken away or changed fails, because a version that says it is compatible would break who uses it | `.github/workflows/ci.yml` |
| Publication on crates.io | A workflow started by hand and approved in a protected environment. The list of crates and their order come from the manifests. The crates are packaged and built in a job without credentials, the job that publishes compiles nothing and checks that its packages are the ones that were built, and a last job compares the checksums that the registry serves with them. The first publication of a name needs a token; after it the registry is told to accept only the identity of that workflow, and the token is revoked | `.github/workflows/publish-crates.yml`, `builder/publish.sh` |
| Bill of materials | CycloneDX, read from the crate list inside the binary: what was compiled and not what the manifests allow. Crates that only run during the build, such as macros, are not in it | `builder/release.sh` |
| Signed provenance | A record of the commit, the workflow and the run that produced each archive, signed with a short-lived certificate issued to the workflow. There is no signing key to steal | `.github/workflows/build-release.yml` |
| Isolated signing | The job that compiles cannot sign. Another one, which runs no code of the project, checks the files and signs them | `.github/workflows/build-release.yml` |
| Image without a build | The container image is written from the archives, twice and on two machines, and has to have the same digest. It has the program and the licenses, and no base image | `builder/image.sh`, `.github/workflows/build-release.yml` |
| Immutable releases | Once published, the files cannot be replaced and the tag cannot be moved | Repository settings, `.github/workflows/release.yml` |

### The dependencies in numbers

`Cargo.lock` names 59 third-party crates. Of them, 34 take part in building what ships or in the project's own tasks, and 25 are there only for the differential tests: Unicorn, and what compiles it and binds it. `cargo vet` compares them with the audits published by six organizations: Bytecode Alliance, Embark Studios, Google, ISRG, Mozilla and Zcash.

| State | The 34 | Only for the differential tests |
| --- | --- | --- |
| Fully audited | 12 (`bitflags`, `errno`, `heck`, `itoa`, `lazy_static`, `quote`, `serde`, `serde_core`, `serde_derive`, `unicode-ident`, `windows-link` and `zmij`) | 7 |
| Audited from an exempted version onward | 2 (`serde_json` and `spin`) | 0 |
| Exempted | 20 | 18 |

That makes 40 exemptions in `supply-chain/config.toml`. What is only for the differential tests has to meet a lower bar, `safe-to-run` and not `safe-to-deploy`, because it runs in a container without network and never on the machine of a user. **An exemption is not an audit:** it records that the crate was accepted without one.

21 of the 34 end up in the binary:

| State | The 21 |
| --- | --- |
| Fully audited | 6: `bitflags`, `itoa`, `lazy_static`, `serde`, `serde_core` and `zmij` |
| Audited from an exempted version onward | 2: `serde_json` and `spin` |
| Exempted | 13: `anstyle`, `clap`, `clap_builder`, `clap_lex`, `enumflags2`, `iced-x86`, `landlock`, `libc`, `linux-raw-sys`, `memchr`, `rustix`, `seccompiler` and `thiserror` |

Eight of the 21 came with the confinement of the process, and of those only `bitflags` is audited. The other six that are fully audited are not in the binary: `heck`, `quote`, `serde_derive` and `unicode-ident` only run during the build, and `errno` and `windows-link` are not compiled for Linux.

**Eight crates are not at their newest version, on purpose.** They are `bitflags`, `itoa`, `lazy_static`, `serde`, `serde_core`, `serde_derive`, `unicode-ident` and `zmij`. `Cargo.lock` has the closest version of each one that the imported audits cover, and the version that was there before had an exemption. The audits are for that version and not for the ones after it, so an update of one of them needs either an audit that covers it or an exemption again. A fix of a vulnerability does not wait for an audit. `cargo install` without `--locked` ignores `Cargo.lock`, and takes the newest versions.

`./dev.sh fetch --suggest` prints what is left: for each exempted crate, the closest version that is covered and the size of the difference.

## Against known frameworks

These are the author's own readings and not certifications.

### SLSA

The releases are built to meet **Build Level 2** of [SLSA](https://slsa.dev/spec/v1.2/build-track-basics): a hosted platform builds them, and it generates and signs the provenance.

Building and signing are separate jobs because compiling runs code of the dependencies, in build scripts and macros, and in a shared job that code could ask for the signing identity and sign anything. The job that compiles has no permission to sign, and the one that signs executes nothing it receives.

**Level 3 is not claimed.** It asks for strong isolation between builds and for provenance that the project's own build cannot falsify. The separation above goes in that direction, but the workflow that builds and signs lives in this same repository, so whoever can change the project can change it too. A claim would need a build workflow kept outside the project's control, and somebody other than the author to assess it.

### NIST SSDF

Practices of [SP 800-218](https://csrc.nist.gov/pubs/sp/800/218/final) version 1.1 that these controls address, in whole or in part:

| Practice | Here |
| --- | --- |
| PO.3 Implement supporting toolchains | Pinned compiler, tools and actions |
| PO.5 Secure environments for development | Containers without network, short-lived runners |
| PS.1 Protect code from unauthorized access and tampering | Signed commits, protected branch |
| PS.2 Verify the integrity of releases | Checksums, signed provenance, immutable releases, the commands above |
| PS.3 Archive and protect each release | Bill of materials and provenance kept with each release |
| PW.4 Reuse well-secured software | Admission rules, audits, waiting period |
| PW.6 Configure the build to improve security | `unsafe` forbidden, overflow checks in release builds, position-independent static binary |
| PW.7 and PW.8 Review and test the code | CodeQL, clippy, tests with a coverage threshold, fuzzing, comparisons with the running kernel and with the processor, changes made on purpose that a test has to notice, and proofs of the arithmetic of addresses ([how](performance.md#do-the-tests-notice-a-mistake)) |
| RV.1 Identify vulnerabilities on an ongoing basis | Weekly check of advisories, [private reports](../SECURITY.md) |

### OpenSSF Scorecard

The [published result](https://scorecard.dev/viewer/?uri=github.com/santyxswc/tailjump) is recalculated every week. How the checks relate to this project:

| Checks | State |
| --- | --- |
| Binary-Artifacts, Dangerous-Workflow, Dependency-Update-Tool, License, Pinned-Dependencies, SAST, Security-Policy, Token-Permissions, Vulnerabilities, CI-Tests | Covered by the controls above or by the CI |
| SBOM, Signed-Releases | Covered by the files of each release. Scorecard looks for signature files and does not verify them |
| Fuzzing | What reads something that the sample controls is fuzzed in CI with cargo-fuzz (`fuzz/`): [the twelve targets](performance.md#fuzzing) |
| Branch-Protection | `main` is protected. Scorecard cannot read every setting with the token of a workflow, so its score can be lower than the settings deserve |
| Code-Review, Contributors | Low, and accurate: one person maintains the project, and nobody else approves the changes |
| Maintained | Low until the repository is 90 days old |
| CII-Best-Practices | The project has the passing badge of OpenSSF Best Practices, [project 18891](https://www.bestpractices.dev/projects/18891). The answers are kept in `.bestpractices.json` |
| Packaging | The container image is published by the release workflow |

### Unicorn

One of the two references of the [differential tests](fidelity.md) is C code under GPL-2.0, and both things are refused everywhere else. It is kept apart by checks and not by care:

- `deny.toml` admits its license for its two crates by name, admits a C compiler only as a dependency of them, and admits them only as a dependency of `oracle-unicorn`.
- `cargo xtask layers` fails if a crate that ships depends on a test crate, also if it is only for its own tests.
- It is behind a feature that is off by default.

## What is not covered

- **Most of what ships is not fully audited.** That is 15 of the 21 crates in the binary, and the largest ones are among them. See the numbers above.
- **The fuzz targets are outside part of the admission rules.** They are a workspace of their own, `fuzz/`. Its lock file is checked for advisories, licenses and sources, but `cargo vet` does not read it, and the ban on C code does not apply there, because libFuzzer is C++. Nothing in it reaches a release.
- **Outgoing connections of the CI are recorded and not blocked.** harden-runner is in audit mode: it would show a strange connection afterwards.
- **A crate from crates.io has no attestation.** The ten crates are there since 0.7.0, and the registry accepts new versions only from the publishing workflow, not from a token. What `cargo install` builds is checked against the lock file and the checksums of the registry, and nothing ties the result to the release workflow as `gh attestation verify` does for the archives and the image.
- **The packages of the images are as old as their base image.** A security update of Debian or Alpine arrives with a new digest, which Dependabot proposes every week, and not before. No file of these images is in a release.
- **The pins need their servers.** Docker Hub, snapshot.debian.org, GitHub and nasm.us have to keep what they have. If something is gone the build fails, and does not use another version.
- **GitHub is trusted.** It hosts the source, runs the build and signs the result. The reproducible build is the only check that does not depend on it.
- **Two builds on one machine share its flaws.** They find differences caused by paths and by chance, and not a compiler that is itself compromised.
- **One person can change anything.** No second person has to approve a change to the code or to this pipeline.

How the project handles the files it analyzes is in the [threat model](threat-model.md).
