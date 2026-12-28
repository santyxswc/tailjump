# Security policy

## Reporting a vulnerability

Please report vulnerabilities privately through GitHub with the [report form](https://github.com/santyxswc/tailjump/security/advisories/new) (the repository's **Security** tab, **Report a vulnerability**). Do not open a public issue or pull request for a security problem.

Include the tailjump version or commit, the command line, and the smallest input that reproduces the problem. If the input is a live malware sample, send its SHA-256 instead of the file.

This is a personal project maintained on a best-effort basis. You will get an acknowledgement within 7 days. Fix timelines depend on severity and complexity, and I will keep you informed in the private advisory.

## Supported versions

Only the latest release, and the current `main` branch, receive security fixes.

## Scope

tailjump reads files written by an adversary and emulates the code inside them. Every byte of the input, and everything the emulated program does, is under the control of whoever wrote the sample. The [threat model](docs/threat-model.md) lists what is defended and how each defence is tested.

In scope:

- An input that makes tailjump read, write or execute anything on the host, or open a network connection, on behalf of the sample.
- A way for the process to do something on the host after it confined itself, or to look at a file without saying that it is not confined.
- An input that makes tailjump use more memory, time or disk than the limits it was given.
- A panic, a crash or a hang caused by an input.
- Escape-sequence or control-character injection into the terminal or into reports, through anything the sample controls.
- An output file written outside the path the analyst gave, over an existing file, or in a state that can be run by accident.

Out of scope:

- A sample that detects it is being emulated, an entry point that comes out wrong, or an instruction or system call that is not supported. These are limitations or ordinary bugs; please open a normal issue.
- What a rebuilt sample does when someone runs it. The output of unpacking malware is malware.
- Vulnerabilities in the Linux kernel or in the tools used to build the samples.
