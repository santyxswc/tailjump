---
status: accepted
date: 2026-12-28
---

# Make the container image from the released archives, with nothing else in it

## Context and Problem Statement

A person who analyzes hostile files often does it in a container. An image also gives one more layer around a tool that already confines itself ([ADR 0033](0033-confine-the-process-before-the-analysis.md)). How is it made, so that it is not a second thing to trust next to the archives, and when is it published?

## Decision Drivers

* The binary of an archive is built twice, compared and signed. The one of the image has to be that one.
* Anybody can calculate the digest again.
* A published release cannot be changed, and a mistake uses up its version.
* The job that can sign runs no code of the repository, and neither does the one that can publish.
* What is not in the image cannot be attacked, and needs no updates.

## Considered Options

For how it is made:

1. A script that writes the files of the image from the two archives
2. A `Dockerfile` with `FROM scratch` and BuildKit
3. A `Dockerfile` that compiles

For what is under the program:

1. Nothing
2. `distroless/static`

For when it is pushed:

1. Before the release is published
2. After it

## Decision Outcome

### The image is written by a script

`builder/image.sh` unpacks the two archives, makes a layer for each platform, and writes the few JSON files of the OCI format with their digests. It does not compile, download or ask what time it is: the time is that of the program in the archive, which is the one of the commit. So the image depends on the archives and on nothing else, and its digest is known before it is in any registry. That lets the job that signs work without access to the registry.

BuildKit can do the same, with `SOURCE_DATE_EPOCH` and an option to rewrite times. But its own version then decides bytes, and it would be one more tool to pin, for a layer of one program and its licenses. A `Dockerfile` that compiles gives another binary, which nobody compared.

### There is nothing under the program

The program is static and needs no file: no certificates, no time zones, no users. `distroless/static` has those three things, a digest to keep up to date and the vulnerabilities that a scanner finds in it. The image has `/tailjump`, `/LICENSE` and `/licenses`, which has the licenses of the crates that are inside of the program: they ask to go with it. There is no shell. The user is 65532, a number without a name, and not root.

### There is one tag for each version, and no `latest`

A tag can be moved. The documentation uses the digest where it matters, and the notes of each release have it. `latest` would only be a name that changes without the user asking for it.

### It is pushed before the release is published

The order is: build, make the image, try it on both processors, sign, push, publish the release, and verify both as a user would. A push that fails leaves no release, and can be repeated with the same digest. The other order would leave a release that says that there is an image, forever, when there is none.

If the version is in the registry with another digest, the push stops. That happens if a release failed after the push and its commit changed. Somebody has to delete that version of the package first.

### What is signed

The provenance, and the bill of materials of each platform, all of them for the digest of the list of platforms. That list has the digests of the rest. The signer is `build-release.yml`, as for the archives, so the command to verify is the same.

### Confinement inside of the container

It was measured with Docker 29.10 and Linux 7.3:

| Container | `tailjump doctor` |
| --- | --- |
| The default filter of Docker | Landlock and seccomp active |
| `--read-only --cap-drop ALL --network none --security-opt no-new-privileges` too | The same |
| `--security-opt seccomp=unconfined` | The same. The filter of tailjump is its own, and does not depend on that of Docker |
| A filter that refuses `landlock_create_ruleset`, as old versions of Docker do | Not available. The analysis ends with the code 9 |

Filters add up: a system call has to be allowed by both. Podman was not measured by hand. The workflow runs `doctor` with it in a pull request, and writes the answer in its summary.

### Consequences

* Good, because whoever trusts the archive has nothing new to trust in the image.
* Good, because a pull request that changes the pipeline makes the image, tries it on both processors and copies it with the tool that pushes it. Only the registry is missing.
* Bad, because the format is written by hand. Docker loads it and calculates the same digest, and the workflow checks it with skopeo too.
* Bad, because the user of the image is not the one of the files outside. To write a result the user has to give `--user`, as the documentation says.
* Bad, because another version of `gzip` could compress in another way and give another digest. gzip 1.13 and 1.15 give the same one.
* The registry makes a new package private. Its owner has to make it public once, in the browser. Until then the last job of the release fails, and says so.

### Confirmation

`builder/image.sh build` makes the image twice and compares. The job `try-image` makes it again on each processor and compares the digest, checks that there is no shell, and runs `doctor` and a small program with the options of the documentation. The job `verify-image` checks the signatures and runs what the registry serves.
