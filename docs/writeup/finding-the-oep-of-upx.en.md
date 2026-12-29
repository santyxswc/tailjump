# Why "write, then execute" does not find the entry point of UPX, and what does

**English** | [Español](finding-the-oep-of-upx.es.md)

*Santiago Caicedo, December 2026*

A packed program carries another one inside. When it starts, a small piece of code, the stub, puts the hidden program in memory and jumps to it. If you can stop at that jump, the original program is there, complete, and you can write it to a file. The address where it starts is called the original entry point, OEP.

The usual recipe to find it fits in one line: **watch what the program writes, and stop when it executes something that it wrote.** I set out to write an unpacker for Linux with that rule, in an emulator of my own. Before writing it I followed the stubs of four releases of UPX, one instruction at a time. The rule stops at the wrong place in all of them.

This text is about why, what I use instead, and what still does not work. UPX is not a hard packer. It is not trying to hide, and `upx -d` undoes it when nobody touched the file. That is what makes it interesting: if a generic rule fails with a packer that tells the truth, it says something about the rule.

The numbers come from [tailjump](../../README.md), and [the last section](#where-the-numbers-come-from) says which command gives each one.

## Three jumps, and not one

This is a C program with musl, packed with UPX 5.3.1. Its headers were edited afterwards, so `upx -d` says `NotPackedException: not packed by UPX`. These are the moments in which execution arrives at code that did not exist when the program started:

| | Address | Instructions before it | What it is |
| --- | --- | ---: | --- |
| 1 | `0x7ffff7ff6010` | 51,182 | The second stage of the stub |
| 2 | `0x4051cc` | 2,915,050 | A trampoline |
| 3 | `0x4010e8` | 2,915,055 | The original program |

The first stage decompresses a second stage and jumps to it. "Write, then execute" stops there. What you would dump is the rest of the unpacker, with the program still compressed.

The second stage puts the program at its addresses. It cannot finish the job, though: it should not leave itself behind, and it cannot remove the memory that it is running from. So it writes a few instructions somewhere else, jumps to them, and these unmap the second stage and jump to the program. That is the trampoline. It is 4 to 12 bytes long, and in this run it executes five instructions.

So a better version of the recipe comes to mind: do not stop at the first jump, stop at the *last* one. It fails too, for two reasons.

The first is that you only know which one was the last when the program is over. By then the program has run. It has changed its variables, and the memory is not that of the start any more.

The second is worse: the original program is also code that was written. From the point of view of the rule, each function of the program that runs for the first time is one more arrival at something that was written and had not been executed. In the example there are eleven more after the three of the table. With UPX 3.96 the same program has 145 arrivals, and the good one is the fourth. A static program in Go has 384, and there it is the fourth too. In all the static samples together, the engine kept 780 arrivals before the OEP, and 7,126 after it. The last one is a function of the C library that nobody cares about.

## Pages are too large

Many tools do not look at bytes, but at pages of 4096. It is cheap: the hardware can do it. You remove the permission to execute from every page that is written, and wait for the fault.

Look at the trampoline in the table. The segment of the code of that program goes from `0x401000` to `0x4051cc`. The trampoline is at `0x4051cc`: exactly in the gap that is left after the code. UPX looks for a hole in the last page of the program and uses it.

If the program is small, that is the page of the OEP. In a program in assembly that writes one line, the trampoline is at `0x401021` and the OEP at `0x401000`. Whoever looks at pages sees that page executed for the first time at the trampoline. Five instructions later execution moves to another place in a page that is already known, and nothing happens. The OEP is never seen.

That is why tailjump keeps a byte of notes for each byte of memory that was written. It says which layer wrote it, and whether it was executed since then. The trampoline and the program were written at different moments by different code, and that is visible byte by byte, even in the same page.

## No page can be written and executed

Another rule that is often repeated: look for memory that can be written *and* executed. A normal program has none, and a packer needs it.

UPX 5 does not. It creates a file in memory with `memfd_create`, maps it twice, writes the program through one mapping and executes it through the other. No page can be written and executed at the same time. When the program starts, the mapping that wrote it no longer exists.

If you note down addresses, it gets confusing. The program was written at one address and is executed at another, *which nobody ever wrote*. The recipe does not fail because it stops early. It does not stop at all.

The way out was to stop thinking about addresses. In the emulator, memory is made of objects, and an address is only a way to reach one of them. The notes belong to the page of the object, whatever address shows it. After that, UPX 5 needed no special case. Neither did the older releases, which write and execute at the same address.

There is a third favourite, which comes from Windows: when the stack pointer has the value that it had at the start, the packer is over. In UPX for Linux that is false too: the two values are different, and by how much depends on the length of the path of the file.

## What does find it

If no single rule works, the question changes. It is not "which jump is the good one?" but "what do I know about each one?". So tailjump does this:

1. It runs the program and takes note of what each piece of code writes. The file is layer 0, what layer 0 writes is layer 1, and so on.
2. Each arrival at new code that comes from another layer, or with an indirect or a far jump, is a **candidate**. It is generous on purpose: an OEP that is missed is lost, and a false candidate is one more line in the report.
3. At the good ones it keeps a snapshot of everything *before* the first instruction runs.
4. It goes on, to see what happens later.
5. At the end it decides with all the evidence, and goes back to the snapshot of the winner.

Step 4 is what makes hindsight possible, and step 3 is what makes it free. You need to know the future to choose, and the past to dump.

The evidence comes in groups:

| Group | What it answers | Example |
| --- | --- | --- |
| declared | What does the memory say about where the program starts? | An ELF header whose entry point is here; `AT_ENTRY` in the auxiliary vector |
| start | Does this look like a process that starts? | The stack has the arguments, the environment and the auxiliary vector |
| code | Does the code look like a beginning? | The first instruction clears the frame pointer |
| flow | What was executed later? | It was the last change of layer, and nothing older ran again |
| memory | How is the memory? | The code that wrote this one is gone |

Each piece of evidence has a weight, but the sum does not decide alone. To confirm a candidate it needs evidence of two groups, and **one of them has to be about starting**: declared, start or code. If two candidates have the same score, or contradict each other, the answer is "inconclusive", with the reason, and no file is made.

That condition about starting was not in my first version, and I had to learn it. That the packer is over, that nothing older is executed again, that the writer is gone: all of that is true at the OEP. It is also true of any function of the program that runs late. The order of execution and the state of the memory tell you that the packer *ended*. They cannot tell you that a program *begins*.

The evidence with which I was luckiest was the stack. When the trampoline starts, the stack still has data of the stub. At the OEP it is that of a new process. Of the 780 steps of the packer, none had it. Of the 468 entry points, all of them did. I did not know this before measuring it.

## The result, and what it is worth

With this, on 576 samples:

| Packed programs | Samples | tailjump | `upx -d` |
| --- | ---: | ---: | ---: |
| Static, as UPX made them | 174 | 174 | 174 |
| Static, edited afterwards | 196 | 196 | 41 |
| Static, with glibc, in Rust and in Go | 48 | 48 | 48 |
| UPX with a stub that I changed | 70 | 70 | 21 |
| Dynamic, as UPX made them | 46 | 46 | 46 |
| Dynamic, edited afterwards | 42 | 42 | 9 |
| All | 576 | 576 | 339 |

"Right" means that the entry point is that of the original, that every loaded segment is equal byte by byte, and that the new file runs and does the same.

A table without a single failure should make you suspicious, and it made me so. Three things to keep in mind when you read it:

* **They are small programs that I wrote or chose**, and many of them are variations of a few. 576 is not 576 independent experiments.
* **When the headers are intact, `upx -d` is better.** It gives back the original file with its sections and symbols, which are never in memory. What I recover is what was loaded.
* **UPX tells the truth.** It leaves the original ELF header in memory, and corrects `AT_ENTRY` so that the program works. With those two you could almost do without the rest.

The third one bothered me. How much of the result was my method, and how much was the honesty of UPX? One way to find out is to take the evidence away. Without the header and `AT_ENTRY`, 450 of the 468 static samples are still right, 18 are inconclusive and none is wrong. The 18 are all the programs of Go. If I also take the stack away, 322 are right and 146 are inconclusive, and still none is wrong.

The other way is to be lied to.

## A packer that lies

I wrote [toypack](../toypack.md), a packer with nothing in common with UPX: up to three encrypted layers, a decoy, and a loader that can lie. A step of the packer can write its own address in the ELF header, or in `AT_ENTRY`. It can leave the stack as it is at the start of a process, or begin with the instruction with which programs begin. All of that is memory and registers of the sample, so all of it can be forged.

Without lies, the engine was right in all 132 combinations, without changing anything. With lies, in 640 files, it was right in 274 and inconclusive in 77. In the other **289 it was wrong, and sure of it.**

A wrong answer with "confirmed" next to it is the worst that a tool like this can do. With "inconclusive" you go and look. With "confirmed" you do not.

The easy way out was to lower the weight of what can be forged. I did not want to: the number that is right for my packer is wrong for the next one, and lies can be added up. What I looked for was a difference between what the sample *says* and what the sample *has to do*:

* It can say that the program starts here. It cannot make the program have been written before it was written. If execution ends in code that was written *after* it passed through a candidate, that candidate was a step of the packer, whatever its header says. This one weighs more than all the others together.
* If two places look like a start, and one leaves for the other, they contradict each other. The answer is then "inconclusive".
* The order and the memory confirm nothing alone, as I said above.

With these rules, in version 1.0.0, of the 640 files, 484 are right, 96 are inconclusive and **60 are still wrong and confirmed**. All of the 60 are the same case. The packer leaves the program complete in memory and takes away every sign of a start: the header, `AT_ENTRY`, and even an entry of the auxiliary vector, so the stack is not valid any more. *Then* it runs one more step that does have the signs. What I see is generated code that looks like a start, which jumps to other code that was already there. Programs do that all the time.

I did not know how to tell them apart without a rule made for my own packer, which would prove nothing. So they were in the table, and CI failed if there were more than 60.

**Added after 1.0.0.** There was a difference, and it is in the stack. A program calls a function, and from then on it has an address to come back to. A step of a packer leaves the stack as it found it, because the program needs it. With that, the 60 are inconclusive, and the 484 are still right. Then I made a packer that moves the stack before it starts the program, which takes a few instructions, and 60 of 160 new files are wrong and confirmed. The lie is more expensive now, and it is not over. [What was measured](../adr/0042-a-step-leaves-the-stack-as-it-found-it.md).

## Go, or how to fix one thing and break another

My favourite mistake is this one.

A trampoline leaves the stack as it was and jumps to the program. A program in Go **does the same**: its first instruction is a jump to the rest of the runtime. In both cases there are two places, a few instructions apart, with the stack of a process that starts. In one the good one is the second. In the other it is the first.

With UPX 3.96 and 4.2.4, the program ends up in two layers, and the jump of Go goes from one to the other. My rule about two starts that contradict each other took the true one for a step of the packer, and four programs of Go became inconclusive. So I changed it: if the second place is not newer than the first, the first one is the good one.

The whole matrix came out right: 576 of 576. I could have stopped there.

What did not come out right was a test that does not run by default. It is marked `ignored` because it needs the samples to be built first, and one of those samples is a program of a few dozen bytes that I had written long before, with a trampoline next to the program, in the same page and in the same layer. With the new rule, tailjump confirmed the trampoline as the entry point. **The rule that fixed Go had broken the case for which the project has its name.** None of the 576 samples of UPX noticed.

I tried these rules, in order:

| Which end of the jump is the start | UPX, of 576 | The trampoline | Wrong without header and `AT_ENTRY`, of 468 |
| --- | ---: | --- | ---: |
| The second, unless both are in one layer | 572 | right | 14 |
| The first, if the second is not newer | 576 | **wrong** | 0 |
| The first, if the second is older | 576 | right | 14 |
| The one that something else speaks for | 576 | right | 0 |

The third row is the dangerous one. It passes all the tests, those of UPX and that of the trampoline. Only the last column gives it away: it is right because the header helps it, and without the header it is wrong 14 times.

The one that stayed admits something that took me a while to accept. **What was executed does not say which one is the start.** The layers can be the same, and so can the writers and the number of instructions. The jump leaves the stack as it is, so the stack does not say it either. Only what the jump does not carry along is left: the header, `AT_ENTRY`, or that the code looks like a beginning. If something speaks for one end only, that one is the start. If it speaks for both or for neither, the answer is "I do not know".

## Programs that never start

Until here the programs were static. With a dynamic one, the stub does not jump to the program. It maps the dynamic linker that the program asks for, and jumps there. The linker does the rest, and the OEP is reached much later.

In the emulator there was no linker, so the stub gave up, and the 72 dynamic samples of that moment were not unpacked. The obvious solution was to run the linker. But the linker uses instructions that the emulator does not have, and it changes the program: it applies its relocations. What I would dump would not be the original.

The better idea was to notice that there is no need to get to the OEP. When control arrives at the first instruction of the linker, the program is complete in memory and nobody has touched it. That is the moment. And it is not a matter of evidence: the code there is a file that the sample did not write, and that can be checked byte by byte. The answer has a name of its own, "handed off", and it does not compete with the candidates.

Since the linker never runs, it does not even have to be there. If nobody gives it, tailjump serves a stand-in of 8 KiB made in memory, which is enough for the stub to map it and jump. A sample that looks inside will notice, of course.

## What did not work

* **The weight of "sealed".** That the code cannot be written where it is executed looked like a good sign: UPX protects the program before it starts it. I gave it one point. With another signal it was enough for a verdict, and in 48 dynamic samples the engine confirmed the *second stage of the stub* as if it were the program. When I counted, "sealed" was at each and every candidate, 780 steps of the packer and 468 entry points. It told nothing. Now it is in the report with a weight of zero.
* **The first version of the rules against lies.** A packer had written the second instruction of a program again, and the rule took it for another start. 50 samples of UPX became inconclusive. I corrected the rule and no weight.
* **The limit of patience.** The engine gives up after a number of instructions without news. It was 50 million. The LZMA of UPX 5 needs from 70 to 143 million to decompress these programs, of 0.7 to 2 MB, in one go. So 23 samples of Go, Rust and glibc were inconclusive. Now it is 200 million. **I chose that number after seeing the samples that failed**, so that they all pass now says little about larger ones. From about 2 MB on it can happen again, and there is an option to raise it.
* **Making the linker one more candidate.** In a first version, when the stack was not right, the linker won, and was confirmed as if it were the program.

And this is still open:

* **Libraries.** None of the 13 is unpacked. The dynamic linker calls the stub of a library from `DT_INIT`, with a return address and registers of its own, and I do not do what the linker does before that. None gets a wrong answer that is confirmed, but none gets a right one either. (This is version 1.0.0. The next one does that part of the linker, and [unpacks them](../unpacking.md#how-a-library-is-unpacked).)
* **The 60 forged cases that are left**, with the stack moved.
* **The programs that use x87.** The emulator does not have that unit. It does not matter for unpacking, because the stub does not use it, but what comes after the OEP stops there. If the packer used it, there would be no answer.
* **Programs that are unpacked in pieces while they run.** There is no moment at which all of it is in memory, so there is no snapshot to go back to. This method cannot do them.
* **Everything else.** Two packers, and one of them is mine. I have not tried real malware, nor the changes that its authors make to UPX. The ones that I made, in the stub, are what I would do. That is not the same.

## What others do better

`upx -d` is not the only alternative. I gave the same samples to other tools, with one judge for all of them, and [the comparison](../evaluation.md) is less flattering than the table above:

* **upx-unpacker**, which reads the format of UPX without running anything, is right in 529 of the 576 programs. Of the 196 static ones that were edited it gets 184, where `upx -d` gets 41. It gives back the original file byte by byte, which I never do, and it unpacks the 13 libraries, where 1.0.0 gets none.
* **Emulating is not what makes the difference either.** A script of mine on top of Qiling, with three things of Linux that it lacked, ends with the right memory in 572 of the 576. But I tell it where the program starts, which is the question of this text.

So for a file of UPX, try `upx -d` first and then upx-unpacker. What I add starts where the format ends: another packer, where the tools that read UPX have nothing to read, or a stub that was changed, where upx-unpacker gets 35 of 70. And the samples are mine. I corrected tailjump with them, and the other tools never saw them.

## What I take from it

"Write, then execute" is not false. It is the first half: it gives the list of candidates. What it does not do is choose, and the mistake is to believe that it does because it works with the first example.

If I had to keep three things:

1. **Order and memory say that the packer ended, not that a program begins.** To confirm, something about starting is needed.
2. **What a sample does is worth more than what it says**, and "I do not know" is worth more than a wrong answer.
3. **A table that is all right can hide a wrong rule.** What found my mistakes was not the matrix of 576. It was a program of a few dozen bytes, taking evidence away on purpose, and a packer made to deceive me.

## Where the numbers come from

All of it runs in containers. First:

```sh
./dev.sh images stable samples && ./dev.sh fetch
./dev.sh samples sh samples/build.sh
./dev.sh samples sh samples/upx.sh
./dev.sh cargo build --release --locked -p tailjump-cli
```

| Numbers | Command |
| --- | --- |
| The example with three jumps, and that its segments are equal | `./dev.sh sh demo/demo.sh unpack`. The output is in [`demo/unpack.txt`](../../demo/unpack.txt) |
| The addresses in the assembly program; the 145 and the 384 arrivals | `./dev.sh sh -c 'target/release/tailjump unpack samples/out/NAME -o /tmp/out'`, with `hello-asm.upx-5.3.1.all-edits`, `table-static.upx-3.96` and `hello-go-static.upx-4.2.4` |
| 576 and 339, the 780, 468 and 7,126, the evidence taken away in the estimate, the libraries, and the 132 and 800 files of toypack with today's results | `./dev.sh sh -c 'TAILJUMP_KERNEL_DIFF=1 cargo run --release --locked -p xtask -- matrix'`. The tables are in [`unpacking.md`](../unpacking.md#the-results-on-upx) |
| 529, 184, 35 and 572, and the libraries, in other tools | `sh samples/compare/run.sh`, with the image `compare` too. The tables are in [`evaluation.md`](../evaluation.md#the-results) |
| The sample `trampoline` | `./dev.sh cargo test --locked -p tailjump-unpack-elf --test suite samples -- --ignored` |
| A program of Go that is inconclusive with the old limit | `./dev.sh sh -c 'target/release/tailjump unpack --lookahead 50000000 samples/out/hello-go-static.upx-5.3.1-lzma -o /tmp/out'` |

Some are from versions of the engine that no longer exist, and no command of today gives them. They were written down when they were measured:

| Numbers | Where |
| --- | --- |
| The steps of the stub, the size of the trampoline and the stack, on a real processor | [`design.md`](../design.md#what-was-measured-first) |
| 289, 274 and 77; the 50 samples; the four rules for Go | [ADR 0027](../adr/0027-what-was-seen-outweighs-what-the-sample-says.md) and [`unpacking.md`](../unpacking.md#the-results-on-a-packer-that-is-not-upx) |
| 450 and 322 without evidence, with the engine run again | [`unpacking.md`](../unpacking.md#how-to-read-the-evidence) |
| The 48 of "sealed", the 23 and the 70 to 143 million | [`unpacking.md`](../unpacking.md#the-evidence), and [its section about Go](../unpacking.md#programs-in-go-in-rust-and-with-glibc) |
| The 72 dynamic samples, and the linker that was confirmed | [ADR 0031](../adr/0031-hand-off-to-a-dynamic-linker-is-an-end.md) |
