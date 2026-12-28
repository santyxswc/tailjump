# Demonstrations

Two short sessions, made by one script. Each prints a command and what it says, so what is written down can be repeated and compared.

```sh
./dev.sh images stable samples && ./dev.sh fetch
./dev.sh samples sh samples/build.sh
./dev.sh cargo build --release --locked -p tailjump-cli
./dev.sh sh demo/demo.sh unpack
```

| Session | What it shows | What it needs | Its output |
| --- | --- | --- | --- |
| `unpack` | `upx -d` refuses a program whose headers were edited. `tailjump unpack` gives back its segments, with the bytes that they had | What is above | [`unpack.txt`](unpack.txt) |
| `yara` | A rule for a text of the program finds nothing in the packed file, and matches the unpacked one | `yr` or `yara` too. The image `compare` has `yr`, and takes 426 MB | [`yara.txt`](yara.txt) |

The CI runs both, and fails if the output is not the one in the file. The first one runs on every change. The second one runs in the workflow of [the comparison with other tools](../docs/evaluation.md), once a week and when the samples, the tools or this directory change. Without `yr` and without `yara`, it says so and stops.

The image `compare` does not see `target/`, so the program is copied to a place that it sees. After a change that has to change the output:

```sh
./dev.sh sh demo/demo.sh unpack > demo/unpack.txt
./dev.sh images compare
./dev.sh sh -c 'mkdir -p samples/out/demo && cp target/release/tailjump samples/out/demo/'
./dev.sh compare env TAILJUMP=/work/samples/out/demo/tailjump sh demo/demo.sh yara > demo/yara.txt
```

The program is one of the [samples](../samples), packed and edited by `samples/build.sh`. The whole files are not equal, and only the segments are: the section table and the symbols of the original are never in memory, so the new file does not have them.

There is no video. [ADR 0040](../docs/adr/0040-a-demonstration-that-is-text.md) says why, and how to make one from the script.
