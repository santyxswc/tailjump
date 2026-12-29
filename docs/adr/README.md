# Architecture decision records

Decisions that shape tailjump, written in the [MADR](https://adr.github.io/madr/) format. Each record states the problem, the options that were considered, the choice and what it costs.

| ADR | Decision |
| --- | --- |
| [0001](0001-scope-of-1-0.md) | Limit 1.0 to 64-bit Linux ELF files and raw shellcode on x86-64 |
| [0002](0002-own-instruction-representation.md) | Execute an instruction representation owned by the engine |
| [0003](0003-exits-instead-of-callbacks.md) | Return from the CPU with a reason instead of calling handlers |
| [0004](0004-no-std-and-no-unsafe-for-what-touches-the-sample.md) | Build every crate that interprets the sample without the standard library and without unsafe code |
| [0005](0005-reference-cpus-are-test-only.md) | Check fidelity against two reference CPUs that never leave the tests |
| [0006](0006-own-elf-parser-that-accepts-what-the-kernel-loads.md) | Parse ELF with an own parser that accepts what the Linux kernel loads |
| [0007](0007-documentation-tags-inside-rustdoc.md) | Document code with explicit tags inside rustdoc comments |
| [0008](0008-one-platform-now-seams-for-the-others.md) | Support Linux only in 1.0 and keep the seams open for other platforms. Superseded in part by [0041](0041-no-platform-trait-before-a-second-platform.md) |
| [0009](0009-development-tools-in-containers-without-network.md) | Run every development tool in a container without network access |
| [0010](0010-memory-as-objects-and-mappings.md) | Model memory as objects and the mappings that point at them |
| [0011](0011-iced-x86-behind-an-adapter.md) | Decode with iced-x86, behind an adapter that also writes the text |
| [0012](0012-addresses-without-randomization.md) | Load programs at the addresses of a process without randomization |
| [0013](0013-one-instruction-per-call-complete-or-not-at-all.md) | Execute one instruction per call, completely or not at all |
| [0014](0014-cache-by-page-version-and-hooks-that-stop.md) | Key decoded instructions by the version of their page, and deliver each event once |
| [0015](0015-exit-codes-and-escaped-output.md) | Give each way of stopping its own exit code, and write the output of the sample as escaped text |
| [0016](0016-virtual-files-and-own-path.md) | Give the program only files that were named, and a path of its own that is made up |
| [0017](0017-errors-of-linux-and-limits-of-the-emulator.md) | Return ENOMEM only when Linux would, and end the run at the limits of the emulator |
| [0018](0018-generated-code-by-byte-of-the-physical-page.md) | Track generated code for each byte of the physical page |
| [0019](0019-candidates-and-a-verdict-by-evidence.md) | Keep every candidate for the entry point and decide with evidence |
| [0020](0020-only-an-accepted-entry-point-gives-a-file.md) | Rebuild a file only for an entry point that is confirmed or chosen, and create it private |
| [0021](0021-cpuid-as-a-contract.md) | Announce an old processor, and hold the program to it |
| [0022](0022-determinism-and-the-virtual-clock.md) | Count time in instructions, and take random bytes from a seed |
| [0023](0023-bounded-traces-by-level-and-coverage-as-drcov-2.md) | Write traces by level with a limit of bytes, and the coverage as drcov version 2 |
| [0024](0024-raw-code-as-a-process-without-an-elf-file.md) | Run bare code as a process that Linux started, without what comes from an ELF file |
| [0025](0025-describe-system-calls-and-end-at-execve.md) | Describe each system call from memory when it is made, and end the run at `execve` |
| [0026](0026-floating-point-with-integers.md) | Compute floating-point numbers with integers, and only those that programs were seen to use |
| [0027](0027-what-was-seen-outweighs-what-the-sample-says.md) | Let what was seen outweigh what the sample says about its entry point |
| [0028](0028-files-of-proc-that-the-emulator-makes.md) | Make a file of `/proc` only when what it says is true in the emulator |
| [0031](0031-hand-off-to-a-dynamic-linker-is-an-end.md) | End the analysis when a dynamic linker is about to start, and serve a stand-in for it |
| [0032](0032-samples-from-other-compilers-and-another-stub.md) | Build the samples of other compilers and of a changed UPX in stages of the image |
| [0033](0033-confine-the-process-before-the-analysis.md) | Confine the process with Landlock and seccomp before it looks at the file, or do not look at it |
| [0034](0034-an-image-made-from-the-released-archives.md) | Make the container image from the released archives, with nothing else in it |
| [0036](0036-recent-pages-and-a-speed-guard-of-counts.md) | Remember where the recent pages are, and guard the speed with counts and not with time |
| [0037](0037-compare-with-other-tools-in-an-image-apart.md) | Compare with other tools on the same samples, in an image apart, with one judge |
| [0038](0038-count-the-fuzzing-that-was-done.md) | Count the processor time of the fuzzing that was done, and do not promise it |
| [0039](0039-the-least-number-of-cases-is-for-each-encoding.md) | Ask for a least number of cases for each encoding, and not for each instruction |
| [0040](0040-a-demonstration-that-is-text.md) | Show the tool with a script and its output as text |
| [0042](0042-a-step-leaves-the-stack-as-it-found-it.md) | Do not confirm a step that leaves the stack as it found it |
| [0041](0041-no-platform-trait-before-a-second-platform.md) | Keep the boundary between crates as the seam, and write no `Platform` trait before there is a second platform |
| [0043](0043-call-the-initialization-of-a-library-as-its-linker-does.md) | Call the initialization of a library as its dynamic linker does, and judge it with rules of its own |
| [0044](0044-packages-of-the-images-by-digest-and-by-snapshot.md) | Take the packages of the images from a digest or from a snapshot, and none from a live archive |

A record is not edited once accepted, except to fix errors. A decision that changes gets a new record that supersedes the old one, and the status of the old one says so.
