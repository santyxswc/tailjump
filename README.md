# tailjump

An x86-64 user-mode emulator and generic ELF unpacker written in Rust. It lets a packed Linux binary unpack itself inside the emulator, finds the original entry point and rebuilds the executable, without ever running the sample on the host. Work in progress: nothing is released yet.
