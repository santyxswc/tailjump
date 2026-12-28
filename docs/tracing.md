# Traces and coverage

`tailjump run` and `tailjump unpack` can write down what a program does, in two forms:

* `--trace FILE`: a trace, one JSON object in each line, for scripts and for comparing two runs;
* `--cov FILE`: the code that was executed, in the format of drcov, for a disassembler that shows coverage.

```sh
./dev.sh target/release/tailjump unpack samples/out/upx-5.3.1 -o upx.elf \
  --trace upx.jsonl --cov upx.drcov
```

```text
trace        upx.jsonl
  1677 records of blocks, 142650 bytes
  sha256 0841fa45050f8778f2fa5d350e1c2dc711e11ffee0e36a97d1f2c2f24f3a63c2

coverage     upx.drcov
  3019 blocks in 4 modules
```

That is the end of the output. Neither one changes what the program does or what the report says about it. Both files come from a hostile program, so they are created as the rebuilt program is: new, only for their owner, and never in the place of something that exists. A program that does not start leaves none. A file gets its name when it is complete, so there is none while the program runs, or if tailjump is killed ([ADR 0033](adr/0033-confine-the-process-before-the-analysis.md)).

## How much a trace has

`--trace-detail` chooses, and each level has everything of the one before:

| Level | What it adds | For what |
| --- | --- | --- |
| `calls` | The memory at the start, each system call with what its arguments mean, each change of the memory map, the exception that ended the program, and the end | What it asks for |
| `blocks`, the default | Each block of code, **the first time that it runs**, with where it went then | What it executes, and in which order it gets there |
| `instructions` | Every instruction every time, with its bytes, the registers that changed and the memory that it wrote | What a piece of code computes |

A block is what runs in a row until a branch that is taken, a system call or the end. A conditional branch that is not taken does not end it.

The default grows with the size of the program and not with how long it runs. That is why a loop of a hundred million rounds is a few lines. These are the numbers for two real stubs, on an AMD Zen 3 with other work on it. The first one is UPX itself, which its authors distribute packed; it unpacks itself, prints its help and ends. The second is a program packed with LZMA:

| Level | `upx-5.3.1`: 54,110,780 instructions | `table-static.upx-5.3.1-lzma`: 11,438,616 instructions |
| --- | --- | --- |
| Nothing | 1.06 s | 0.22 s |
| `--cov` | 1.19 s | 0.24 s |
| `calls` | 53 records, 10 kB, 1.07 s | 49 records, 10 kB, 0.22 s |
| `blocks` | 1,677 records, 143 kB, 1.17 s | 574 records, 56 kB, 0.24 s |
| `instructions` | Cut at 64 MiB, after 717,276 records | Cut at 64 MiB, after 714,032 records |

An instruction takes about 94 bytes, so the whole trace of the first one would have about 5 GB. Writing it goes at about a million instructions per second, and the emulator alone at about 50. The iterations of an instruction with `rep` are one record.

`--max-trace` is the most bytes of the file, 64 MiB unless it is given and at least 64 KiB. The last record of a trace that gets there is `cut`, and the report says it too. The run goes on, so everything else in the report is complete. To see the instructions of a part that comes late, find out first how many come before it, and give a limit that is large enough.

## The records

The schema is `tailjump.trace/1`, and [`schema/trace-1.schema.json`](schema/trace-1.schema.json) describes each line. Numbers that are addresses, registers or arguments are hexadecimal text, because JSON readers lose digits above 2^53. A field that does not apply is not there.

| `type` | Fields |
| --- | --- |
| `start` | Always the first one. `schema`, `detail`, `format` (`elf64` or `raw`), `os`, `arch`, `sha256` and `size` of the file, `program`: the path that it sees, `entry`, `limits`. `seed` is the one of `--seed` |
| `map` | `start`, `end`, `permissions`, `source` (`program`, `file` or `anonymous`), `offset` in the file. Those before the first instruction are the memory that the program receives |
| `unmap` | `start`, `end` |
| `protect` | `start`, `end`, `permissions` |
| `block` | `address`, `size`, `exit` (`jump`, `conditional`, `call`, `return`, `system_call` or `end`), `to` |
| `instruction` | `address`, `bytes`, `times` if it is a `rep` of several iterations, `registers`: the new value of each one that changed, among the general ones, `rflags` and `xmm0` to `xmm15`, `write`: `address` and `length` |
| `system_call` | `address`, `number`, `name`, `arguments` with `name`, `value` and `text`, `result`, `error` |
| `exception` | `address`, `name`, `message` |
| `end` | `outcome`, `code`, `limit`, `instructions` |
| `cut` | `limit` |

```json
{"type":"block","address":"0x40001f","size":26,"exit":"system_call"}
{"type":"system_call","address":"0x400037","number":1,"name":"write","arguments":[{"name":"fd","value":"0x1","text":"1"},{"name":"buf","value":"0x400042","text":"hello from tailjump\\x0a"},{"name":"count","value":"0x14","text":"20"}],"result":"0x14"}
```

A block is written when it ends, so it comes after its instructions. `write` has an address and a size and not the bytes. If one instruction writes in two places, it is the first one. A vector register is one number of 128 bits, whose lowest byte is the first one in memory. `mxcsr` and the bases of FS and GS are not there.

What the program wrote has the escapes of [the report](running.md#the-report-in-json), and then those of JSON. The file only has printable ASCII and line breaks, so it can be looked at in a terminal.

A later version of tailjump can add fields and types of records without changing the number of the schema. A reader ignores the fields that it does not know.

## The hash

The report has the SHA-256 of the trace. The seed is in it. Two runs of one file with the same options have the same one, with the cache of instructions and without it, and `run` and `unpack` have the same one for the same program. It is a way to know in one line whether a change in the emulator, or in the sample, changed something. A run that the time ended is the exception, because where it stops is not always the same.

It is the hash of what the records say and not that of the file: the order of the fields and the white space are not in it, and neither are the limits, since a limit that is not reached does not change anything. For each record it takes a byte for its type (1 to 10, in the order of the table, with `map` as 2) and its fields in the order of the structures of `tailjump-trace`. A number is 8 bytes, the lowest one first, and a vector register 16. A text or a list has its length before it. What can be missing has a byte before it, 0 or 1. Before everything goes `tailjump.trace/1` and a line break. `Reader` in the crate computes it from a file.

## Coverage

`--cov` writes the format of drcov, the tool of DynamoRIO, which these plugins read: [Lighthouse](https://github.com/gaasedelen/lighthouse) in IDA and Binary Ninja, and [Cartographer](https://github.com/nccgroup/Cartographer) in Ghidra.

A file of drcov has a list of modules and, for each block, a module and a distance from its start. Each module is a file that was loaded. A packed program executes code that is in no file, so tailjump makes modules for it:

| Module | What it is |
| --- | --- |
| The first one, with the path that the program sees | The file that was given, from its first segment to the last one |
| `mapped-ADDRESS` | Memory that the program mapped where the kernel chose. What it maps after that on top of it, or right after it, is a part of it. If there was another one at that address before, a number follows |
| The name of the file of `-o`, only in `unpack` | The rebuilt program. Its blocks are also in the module where they were |

So for a packed file there are two things to look at:

1. **The stub:** open the packed file, and choose the first module.
2. **The program:** open the file that `unpack` wrote, and choose the module with its name. The blocks are where they have to be, because both have the same start. A test checks it: the blocks that the rebuilt file executes by itself are in that module, at the same places.

`run` does not know which program is the hidden one, so there it is one of the `mapped-` modules, or a part of the first one.

### Opening it

* **Lighthouse** adds entries to the menus of the disassembler to load a file. It looks for a module with the name of the file that is open, and asks if there is none.
* **Cartographer** has *Tools > Code Coverage > Load Code Coverage File(s)...*. It asks for the module.

**Opening it in those programs was not tried here**, since none of them is in the containers of the project. What was tried is their own code that reads the file: `drcov.py` of Lighthouse and `CoverageFile.java` of Cartographer, the second one without the rest of Ghidra. Both read the coverage of these samples and find the same modules, with the same number of blocks and the same distances.

Reading them also decided the version. The current DynamoRIO writes version 3, with distances from each segment, and the two plugins add different things to them. In version 2, the one of DynamoRIO 7, a distance is from the start of the module, and they agree. What else comes from there:

* A name has only printable ASCII and no commas, because both split the lines at them. Anything else is `_`.
* Cartographer reads the distance and the size with a sign. A module is not longer than 2 GiB, and a block of more than 32,767 bytes is several.
* Cartographer takes a distance that is not less than the image base of Ghidra for an address. In a program at `0x400000` with more than 4 MiB of memory, it puts the blocks after that point in the wrong place. The stub of `upx-5.3.1` is one of them. Changing the image base to a larger one before loading should avoid it; this was not tried either.

There are at most 1,048,576 blocks and 4,096 modules. What does not fit is counted in `dropped`.

## In the library

`run_with` and `unpack_with` of the crate `tailjump` take an `Observation`: where the trace goes, its detail and its limit, and whether to collect the coverage. The records, the reader and the coverage are in [`tailjump-trace`](../crates/tailjump-trace), which knows nothing of Linux or of files.

The reasons are in [ADR 0023](adr/0023-bounded-traces-by-level-and-coverage-as-drcov-2.md).

## How it is checked

* `crates/tailjump-trace/tests` has a trace with every kind of record, to the byte, with its hash. That hash was also computed by a program in another language, written from the description above. The coverage is read with a reader written from the format.
* `crates/tailjump/tests/suite/observing.rs` compares the traces of two runs and those of `run` and `unpack`, and the coverage of a packed program with that of the rebuilt one.
* `crates/tailjump-cli/tests/suite/schema.rs` checks every record and every report against [the schemas](schema), and fails if a field is not in them. It has its own checker, which knows the part of JSON Schema that they use.
* The fuzz target `trace` reads arbitrary traces, and compares the trace of arbitrary programs with what its reader says.
