# tailjump-decode-iced

Decodes x86-64 with [iced-x86](https://github.com/icedland/iced) and translates the result into the instruction representation of `tailjump-core`.

tailjump executes its own closed list of instructions and knows nothing about the library that reads the bytes. This crate is the only place where both meet. It keeps four results apart:

| Result | Meaning |
| --- | --- |
| `Ok(Inst)` | The engine executes this instruction |
| `Unsupported` | A valid instruction that the engine does not execute, or a form that the representation cannot express exactly |
| `Invalid` | No instruction starts with these bytes |
| `NeedMoreBytes` | The bytes end in the middle of an instruction |

`disassemble` also gives the text in Intel syntax, for every instruction that iced-x86 knows and not only for those that the engine executes:

```rust
use tailjump_decode_iced::IcedDecoder;

fn list(code: &[u8], mut address: u64) {
    let mut rest = code;
    while let Ok(line) = IcedDecoder.disassemble(rest, address) {
        let mark = if line.inst.is_some() { ' ' } else { '!' };
        println!("{address:#x} {mark} {}", line.text);
        rest = &rest[line.bytes.len()..];
        address += line.bytes.len() as u64;
    }
}

list(&[0x31, 0xc0, 0x0f, 0xa2, 0xc3], 0x401000);
```

The crate is `no_std` with `alloc`, and no type of iced-x86 is in its interface. The reasons for the library and for the adapter are in [ADR 0011](https://github.com/santyxswc/tailjump/blob/main/docs/adr/0011-iced-x86-behind-an-adapter.md).
