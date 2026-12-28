---
status: accepted
date: 2026-12-28
---

# Compare with other tools on the same samples, in an image apart, with one judge

## Context and Problem Statement

`cargo xtask matrix` says how many samples tailjump unpacks, and next to it how many `upx -d` does. That is one tool, and the easiest one to win against, because half of the samples were edited so that it refuses them. There are others: tools that repair the headers and call UPX, one that reads the format of UPX without UPX, and frameworks that emulate a program and let their user take the memory. How can they be compared so that the numbers mean something, and stay true?

## Decision Drivers

* Every tool gets the same files, and the same judge looks at what comes out.
* A tool that was not made to unpack is not presented as one that fails to.
* Anybody can repeat it with one command, and get the same tools.
* The images of the development do not grow for something that is used once a week.

## Considered Options

1. An image apart with the tools pinned, a script that calls them, and the judge of `matrix`
2. Quote what each tool says about itself
3. Install the tools in the image of the samples
4. Ask only whether each tool gives a file

## Decision Outcome

Chosen option: "An image apart with the tools pinned, a script that calls them, and the judge of `matrix`".

* **The image** is `builder/compare.Dockerfile`, of 426 MB. `./dev.sh images` does not build it unless it is named. Each tool is in `builder/tools.lock` with its version and its hash, and the packages of Python have theirs in `builder/compare/requirements.txt`.
* **The script**, `samples/compare/tools.py`, only calls the tools and keeps what came out. It does not decide who is right.
* **The judge** is `cargo xtask compare`. For each file it asks what `matrix` asks: the entry point, the segments, and whether it does the same as the original on this processor.
* **Qiling has two rows.** It is a framework and has no function that unpacks, so there is a script written here with what its documentation has: a hook at the entry point and reading the memory. The first row is Qiling as it is. The second one adds what it lacks of Linux for the stubs of UPX. In both of them the script is told where the original starts, which is what an unpacker has to find.
* **What is recorded** is `samples/compare/recorded.tsv`. If tailjump gets worse, the command fails. If another number changes, it warns with both values: the tools are pinned, so it was the samples that changed.

### Consequences

* Good, because the comparison has the cases that another tool does better, and they are in the document.
* Good, because a change of the samples that favours one tool is seen in the numbers of all of them.
* Bad, because the samples are ours and all but one group are about UPX. The document says it.
* Bad, because the script for Qiling is ours. Somebody who knows it better could get more of it.
* Bad, because the image has old packages of Python that the tools ask for. It has no network when it runs, and nothing of it is published.

### Confirmation

The workflow `compare.yml`, once a week and when the samples, the tools or the judge change.

## Pros and Cons of the Options

### Quote what each tool says about itself

* Good, because it costs nothing.
* Bad, because each one was measured with other files, or was not.

### Install the tools in the image of the samples

* Good, because it is one image less.
* Bad, because every job of the CI that needs a sample would download Python and three emulators.

### Ask only whether each tool gives a file

* Good, because it needs no judge.
* Bad, because a wrong file counts as a right one, which is the worst result for who uses it.
