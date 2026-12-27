/*
 * @file cpu.rs
 * @brief Registers and flags.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Registers and flags.

use tailjump_core::cpu::{Cpu, Flags};
use tailjump_core::inst::{Condition, Gpr, Reg, Segment, Width};

#[test]
fn a_new_processor_is_that_of_a_program() {
    let cpu = Cpu::new();
    assert_eq!(cpu, Cpu::default());
    assert!(Gpr::ALL.iter().all(|gpr| cpu.gpr(*gpr) == 0));
    assert_eq!((cpu.rip(), cpu.rflags()), (0, 0x202));
}

#[test]
fn registers_do_not_share_anything() {
    let mut cpu = Cpu::new();
    for gpr in Gpr::ALL {
        cpu.set_gpr(gpr, 1000 + u64::from(gpr.number()));
    }
    cpu.set_rip(1);
    cpu.set_segment_base(Segment::Fs, 2);
    cpu.set_segment_base(Segment::Gs, 3);
    for gpr in Gpr::ALL {
        assert_eq!(cpu.gpr(gpr), 1000 + u64::from(gpr.number()));
    }
    assert_eq!(cpu.rip(), 1);
    assert_eq!(cpu.segment_base(Segment::Fs), 2);
    assert_eq!(cpu.segment_base(Segment::Gs), 3);
}

#[test]
fn a_write_keeps_what_the_architecture_says() {
    const OLD: u64 = 0x8877_6655_4433_2211;
    const NEW: u64 = 0xffee_ddcc_bbaa_9988;
    for gpr in Gpr::ALL {
        for (width, after, read) in [
            (Width::W8, 0x8877_6655_4433_2288, 0x88),
            (Width::W16, 0x8877_6655_4433_9988, 0x9988),
            (Width::W32, 0xbbaa_9988, 0xbbaa_9988),
            (Width::W64, NEW, NEW),
        ] {
            let mut cpu = Cpu::new();
            cpu.set_gpr(gpr, OLD);
            cpu.write(Reg::new(gpr, width), NEW);
            assert_eq!(cpu.gpr(gpr), after, "{gpr:?} {width:?}");
            assert_eq!(cpu.read(Reg::new(gpr, width)), read);
        }
        if let Some(high) = Reg::high_byte(gpr) {
            let mut cpu = Cpu::new();
            cpu.set_gpr(gpr, OLD);
            assert_eq!(cpu.read(high), 0x22);
            cpu.write(high, NEW);
            assert_eq!(cpu.gpr(gpr), 0x8877_6655_4433_8811);
        }
    }
}

#[test]
fn rflags_has_the_fixed_bits_and_ignores_the_others() {
    let mut cpu = Cpu::new();
    cpu.set_rflags(u64::MAX);
    assert_eq!(cpu.flags(), Flags::ALL);
    assert_eq!(cpu.rflags(), 0xed7);
    cpu.set_rflags(0);
    assert_eq!((cpu.flags(), cpu.rflags()), (Flags::NONE, 0x202));
    for (flag, bit) in [
        (Flags::CF, 0),
        (Flags::PF, 2),
        (Flags::AF, 4),
        (Flags::ZF, 6),
        (Flags::SF, 7),
        (Flags::DF, 10),
        (Flags::OF, 11),
    ] {
        assert_eq!(flag.bits(), 1 << bit);
        cpu.set_flags(flag);
        assert_eq!(cpu.rflags(), 0x202 | 1 << bit);
    }
}

#[test]
fn flags_are_a_set() {
    let flags = Flags::CF | Flags::DF;
    assert!(flags.contains(Flags::NONE) && flags.contains(flags));
    assert!(!flags.contains(Flags::CF | Flags::ZF));
    assert_eq!(flags.without(Flags::STATUS), Flags::DF);
    assert_eq!((flags.when(true), flags.when(false)), (flags, Flags::NONE));
    assert_eq!(Flags::ALL.to_string(), "CF PF AF ZF SF DF OF");
    assert_eq!(Flags::default().to_string(), "-");
}

#[test]
fn every_condition_follows_its_definition() {
    for bits in 0..0x1000 {
        let flags = Flags::from_bits(bits);
        let bit = |number: u32| bits >> number & 1 == 1;
        let (cf, pf, zf, sf, of) = (bit(0), bit(2), bit(6), bit(7), bit(11));
        let expected = [cf, zf, cf || zf, sf, pf, sf != of, zf || sf != of];
        let expected = [&[of][..], &expected].concat();
        for (pair, holds) in Condition::ALL.chunks(2).zip(expected) {
            assert_eq!(flags.holds(pair[0]), holds, "{:?} {flags}", pair[0]);
            assert_eq!(flags.holds(pair[1]), !holds, "{:?} {flags}", pair[1]);
        }
    }
}
