---
status: accepted
date: 2026-12-28
---

# Show the tool with a script and its output as text

## Context and Problem Statement

A reader wants to see in half a minute what the tool does: a file that `upx -d` refuses, and the program that was inside. Such a demonstration is usually a video or an animated picture. Nobody can check one, and it goes on showing what the tool did on the day when it was made.

In which form is the demonstration kept?

## Decision Drivers

* What it shows has to be true for the version that has it.
* A change has to be readable in a review.
* There are no binaries in the repository that somebody could take for a result.
* The development images are large already.

## Considered Options

1. A shell script that prints each command and its output, and that output in a text file
2. A script for [vhs](https://github.com/charmbracelet/vhs), and the GIF that it makes
3. A recording of asciinema

## Decision Outcome

Chosen option: "A shell script and its output".

`demo/demo.sh` runs in the development image, without network. The output has no times and no paths of the machine, so two runs give the same bytes. The CI runs it and compares it with `demo/unpack.txt`. The script fails too if `upx -d` does unpack the file, or if a segment is different.

### Consequences

* Good, because a demonstration that is not true any more fails the CI.
* Good, because it needs no new tool.
* Good, because whoever wants a video can make one: run `demo/demo.sh unpack` inside the recorder of their choice.
* Bad, because text moves nobody. A README with a picture is looked at longer.
* Bad, because a change of a word in the report changes the file, and it has to be written again.

### Confirmation

The step "Repeat the demonstration" of the job `samples-run` in `.github/workflows/ci.yml`. The second session, with a YARA rule, needs the image of [ADR 0037](0037-compare-with-other-tools-in-an-image-apart.md), so `.github/workflows/compare.yml` repeats it.

## Pros and Cons of the Options

### vhs

* Good, because the script is text and the result is a picture.
* Bad, because it needs a browser, `ttyd` and `ffmpeg`, which are not in the images and would only be there for this.
* Bad, because the GIF is a binary file, and the CI could only check that it can be made, and not what it says.

### asciinema

* Good, because a recording is text.
* Bad, because it has the times of one run, so no two of them are equal.
* Bad, because GitHub does not show it. It needs a page of another site, or a conversion to a picture.
