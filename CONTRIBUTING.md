# Contributing

The project is at an early stage. This file grows with it: how to build and test is added together with the code it describes.

## Samples

Every sample in this repository is a program written for it, kept as source and built in CI. No compiled binary is committed, and no real malware is ever added, attached to an issue or linked from one. To report a problem found with a live sample, give its SHA-256.

Analyze real malware **only in an isolated virtual machine without network access**. tailjump does not run the sample, but it is not a sandbox, and the output of unpacking malware is malware.

## Commits and pull requests

- Use [Conventional Commits](https://www.conventionalcommits.org/) (`feat:`, `fix:`, `docs:`, `ci:`, ...), with the part of the project as scope when there is one, as in `feat(elf): ...`.
- Sign your commits.
- Open pull requests against `main`. CI must be green before merging.
- Keep a pull request focused on one change and include tests for it.
- A design decision that changes gets a new [decision record](docs/adr/README.md) that supersedes the old one.

Report security problems privately as described in `SECURITY.md`.
