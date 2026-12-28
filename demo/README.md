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
| `yara` | A rule for a text of the program finds nothing in the packed file, and matches the unpacked one | `yara` or `yr` too | Not here yet: the development image has neither of them |

The CI runs the first one on every change, and fails if the output is not the one in the file. After a change that has to change it:

```sh
./dev.sh sh demo/demo.sh unpack > demo/unpack.txt
```

The program is one of the [samples](../samples), packed and edited by `samples/build.sh`. The whole files are not equal, and only the segments are: the section table and the symbols of the original are never in memory, so the new file does not have them.

There is no video. [ADR 0040](../docs/adr/0040-a-demonstration-that-is-text.md) says why, and how to make one from the script.
