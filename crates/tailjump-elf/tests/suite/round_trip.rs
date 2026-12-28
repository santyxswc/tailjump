/*
 * @file round_trip.rs
 * @brief Encoding and decoding are inverse operations.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Encoding and decoding are inverse operations.

use tailjump_elf::{Header, Segment, SegmentFlags, SegmentKind};

use crate::random::Random;

#[test]
fn random_headers_survive_a_round_trip() {
    let mut random = Random::new(0x7461_696c_6a75_6d70);
    for _ in 0..2000 {
        let raw = random.bytes();
        let header = Header::from_bytes(&raw);
        // Both directions: no field is lost and no byte is lost.
        assert_eq!(header.to_bytes(), raw);
        assert_eq!(Header::from_bytes(&header.to_bytes()), header);
    }
}

#[test]
fn random_segments_survive_a_round_trip() {
    let mut random = Random::new(0x656c_6636_3400_0001);
    for _ in 0..2000 {
        let raw = random.bytes();
        let segment = Segment::from_bytes(&raw);
        assert_eq!(segment.to_bytes(), raw);
        assert_eq!(Segment::from_bytes(&segment.to_bytes()), segment);
        assert_eq!(
            SegmentKind::from_raw(segment.p_type).to_raw(),
            segment.p_type
        );
    }
}

/// @brief A round trip does not notice two swapped fields, so the offsets of the
/// specification are checked one by one.
#[test]
fn permissions_are_the_bits_of_the_field() {
    let read_write = SegmentFlags::READ | SegmentFlags::WRITE;
    assert_eq!(read_write.bits(), 6);
    // What is in both sets is in the result.
    assert_eq!(read_write | SegmentFlags::READ, read_write);
    assert_eq!(read_write.to_string(), "rw-");
    assert_eq!(SegmentFlags::EXECUTE.to_string(), "--x");
    for bits in 0..16 {
        assert_eq!(SegmentFlags::from_bits(bits).bits(), bits);
    }
}

#[test]
fn header_fields_are_where_the_specification_puts_them() {
    let raw: [u8; 64] = std::array::from_fn(|i| u8::try_from(i).expect("below 64"));
    let header = Header::from_bytes(&raw);
    assert_eq!(header.e_ident[..], raw[..16]);
    assert_eq!(
        (
            header.ident_class(),
            header.ident_data(),
            header.ident_version()
        ),
        (4, 5, 6)
    );
    assert_eq!(header.e_type, 0x1110);
    assert_eq!(header.e_machine, 0x1312);
    assert_eq!(header.e_version, 0x1716_1514);
    assert_eq!(header.e_entry, 0x1f1e_1d1c_1b1a_1918);
    assert_eq!(header.e_phoff, 0x2726_2524_2322_2120);
    assert_eq!(header.e_shoff, 0x2f2e_2d2c_2b2a_2928);
    assert_eq!(header.e_flags, 0x3332_3130);
    assert_eq!(header.e_ehsize, 0x3534);
    assert_eq!(header.e_phentsize, 0x3736);
    assert_eq!(header.e_phnum, 0x3938);
    assert_eq!(header.e_shentsize, 0x3b3a);
    assert_eq!(header.e_shnum, 0x3d3c);
    assert_eq!(header.e_shstrndx, 0x3f3e);
}

#[test]
fn segment_fields_are_where_the_specification_puts_them() {
    let raw: [u8; 56] = std::array::from_fn(|i| u8::try_from(i).expect("below 56"));
    let segment = Segment::from_bytes(&raw);
    assert_eq!(segment.p_type, 0x0302_0100);
    assert_eq!(segment.p_flags, 0x0706_0504);
    assert_eq!(segment.p_offset, 0x0f0e_0d0c_0b0a_0908);
    assert_eq!(segment.p_vaddr, 0x1716_1514_1312_1110);
    assert_eq!(segment.p_paddr, 0x1f1e_1d1c_1b1a_1918);
    assert_eq!(segment.p_filesz, 0x2726_2524_2322_2120);
    assert_eq!(segment.p_memsz, 0x2f2e_2d2c_2b2a_2928);
    assert_eq!(segment.p_align, 0x3736_3534_3332_3130);
}

#[test]
fn named_kinds_have_the_values_of_the_specification() {
    let kinds = [
        (SegmentKind::Null, 0),
        (SegmentKind::Load, 1),
        (SegmentKind::Dynamic, 2),
        (SegmentKind::Interp, 3),
        (SegmentKind::Note, 4),
        (SegmentKind::Phdr, 6),
        (SegmentKind::Tls, 7),
        (SegmentKind::GnuEhFrame, 0x6474_e550),
        (SegmentKind::GnuStack, 0x6474_e551),
        (SegmentKind::GnuRelro, 0x6474_e552),
        (SegmentKind::GnuProperty, 0x6474_e553),
        (SegmentKind::Other(5), 5),
    ];
    for (kind, raw) in kinds {
        assert_eq!(kind.to_raw(), raw);
        assert_eq!(SegmentKind::from_raw(raw), kind);
    }
}
