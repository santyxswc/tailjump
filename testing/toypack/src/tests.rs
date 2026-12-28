/*
 * @file tests.rs
 * @brief Tests of the packer that need no assembler.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

//! @brief Tests of the packer that need no assembler. That the packed programs
//! work is checked by `cargo xtask matrix`, which runs them.

use super::*;

/// @brief Size of the parameters of a layer.
const LAYER: usize = 40;

/// @brief Stubs without code, with room for the parameters.
///
/// @return The stubs.
fn stubs() -> Stubs {
    let stub = |size: usize| [vec![0x90; 16], vec![0; size]].concat();
    Stubs {
        layer: stub(LAYER),
        loader: stub(72),
    }
}

/// @brief A program with one segment.
///
/// @param e_type Its type.
///
/// @param address Its address.
///
/// @return The file.
fn program(e_type: u16, address: u64) -> Vec<u8> {
    let header = Header {
        e_type,
        e_entry: address + 120,
        e_phnum: 1,
        ..Header::default()
    };
    let segment = Segment {
        p_type: 1,
        p_flags: 5,
        p_vaddr: address,
        p_filesz: 128,
        p_memsz: 256,
        p_align: PAGE,
        ..Segment::default()
    };
    [&header.to_bytes()[..], &segment.to_bytes(), b"contents"].concat()
}

/// @brief Undoes the layers of a packed file.
///
/// @param file The file.
///
/// @param layers How many it has.
///
/// @return The parameters of each one, as bytes, and what is after the last.
fn undo(file: &[u8], layers: usize) -> (Vec<Vec<u8>>, Vec<u8>) {
    let mut rest = file[HEADERS..].to_vec();
    let mut parameters = Vec::new();
    for _ in 0..layers {
        let (stub, next) = rest.split_at(16 + LAYER);
        let block = stub[16..].to_vec();
        let skip = u32::from_le_bytes(block[32..36].try_into().expect("four"));
        let mut next = next[usize::try_from(skip).expect("small")..].to_vec();
        format::cipher(
            &mut next,
            u64::from_le_bytes(block[8..16].try_into().expect("eight")),
        );
        assert_eq!(block[16..24], wide(next.len()).to_le_bytes());
        parameters.push(block);
        rest = next;
    }
    (parameters, rest)
}

#[test]
fn a_packed_file_has_the_program_inside_its_layers() {
    let file = program(Header::ET_EXEC, 0x40_0000);
    for layers in 1..=MOST_LAYERS {
        for separate in [false, true] {
            let options = Options {
                layers,
                separate,
                ..Options::default()
            };
            let packed = pack(&stubs(), &file, &options).expect("it is static");
            assert_eq!(pack(&stubs(), &file, &options).as_ref(), Ok(&packed));
            let elf = parse(&packed).expect("Linux runs it");
            assert_eq!(elf.header().e_entry, BASE + 120);
            // Nothing of the program can be read in the file.
            assert!(!packed.windows(8).any(|bytes| bytes == b"contents"));
            let (_, loader) = undo(&packed, layers);
            assert!(loader.ends_with(&file));
        }
    }
}

#[test]
fn the_layer_before_the_last_one_prepares_the_lies() {
    let options = Options {
        layers: 3,
        decoy: true,
        lies: Lies {
            header: true,
            auxv: true,
            stack: true,
            code: true,
        },
        ..Options::default()
    };
    let packed = pack(&stubs(), &program(Header::ET_DYN, 0), &options).expect("it is static");
    assert_eq!(
        parse(&packed).expect("valid").header().e_type,
        Header::ET_DYN
    );
    let (parameters, _) = undo(&packed, 3);
    let flags: Vec<u8> = parameters.iter().map(|block| block[0]).collect();
    // The last one hides the stack from the loader.
    assert_eq!(flags, [4 | 8, 1 | 2, 4]);
    let (_, last) = undo(&packed, 2);
    assert_eq!(last[..2], [0x31, 0xed]);
}

#[test]
fn what_cannot_be_packed_is_refused() {
    let file = program(Header::ET_EXEC, 0x40_0000);
    let with = |change: fn(&mut Options)| {
        let mut options = Options::default();
        change(&mut options);
        pack(&stubs(), &file, &options)
    };
    assert_eq!(with(|options| options.layers = 0), Err(PackError::Layers));
    assert_eq!(with(|options| options.layers = 4), Err(PackError::Layers));
    assert_eq!(
        with(|options| options.lies.code = true),
        Err(PackError::Layers)
    );
    let plain = |file: &[u8]| pack(&stubs(), file, &Options::default());
    assert!(matches!(plain(b"text"), Err(PackError::NotElf(_))));
    assert_eq!(
        plain(&program(Header::ET_EXEC, BASE)),
        Err(PackError::AddressTaken)
    );
    let mut elsewhere = file.clone();
    elsewhere[64 + 8] = 0x78;
    elsewhere[64 + 16] = 0x78;
    elsewhere[64 + 32] = 8;
    assert_eq!(plain(&elsewhere), Err(PackError::HeadersNotLoaded));
    let mut other = stubs();
    other.layer.fill(1);
    assert_eq!(
        pack(&other, &file, &Options::default()),
        Err(PackError::Stub)
    );
}
