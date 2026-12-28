/*
 * @file shifts.rs
 * @brief Shifts and single bits.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Shifts and single bits.

use tailjump_core::cpu::Flags;
use tailjump_core::inst::Width::{self, W8, W16, W32, W64};
use tailjump_core::inst::{Gpr, Mem, Mnemonic, Operand};

use crate::machine::{DATA, Machine, at, inst, reg};
use crate::random::Random;

/// @brief Shifts one bit at a time, from the definition.
///
/// @param name The operation.
///
/// @param width The size.
///
/// @param a The value.
///
/// @param fill What comes in, for the double shifts.
///
/// @param count The count, already reduced and not zero.
///
/// @return The result, the last bit that went out, and whether the last step
/// changed the sign.
fn naive(name: Mnemonic, width: Width, a: u64, fill: u64, count: u32) -> (u64, bool, bool) {
    let bits = usize::try_from(width.bits()).expect("small");
    let split = |value: u64| (0..bits).map(move |bit| value >> bit & 1 == 1);
    // The lowest bit first.
    let mut value: Vec<bool> = split(a).collect();
    let mut fill: Vec<bool> = split(fill).collect();
    let sign = value[bits - 1];
    let (mut carry, mut changed) = (false, false);
    for _ in 0..count {
        let before = value[bits - 1];
        if matches!(name, Mnemonic::Shl | Mnemonic::Shld) {
            fill.rotate_right(1);
            value.insert(0, name == Mnemonic::Shld && fill[0]);
            carry = value.pop().expect("it has bits");
        } else {
            value.push(match name {
                Mnemonic::Sar => sign,
                Mnemonic::Shrd => fill[0],
                _ => false,
            });
            fill.rotate_left(1);
            carry = value.remove(0);
        }
        changed = before != value[bits - 1];
    }
    let result = value
        .iter()
        .rev()
        .fold(0, |all, bit| all << 1 | u64::from(*bit));
    (result, carry, changed)
}

/// @brief Executes a shift in a register and checks it against [`naive`].
///
/// @param name The operation.
///
/// @param width The size.
///
/// @param a The value.
///
/// @param fill What comes in, for the double shifts.
///
/// @param count The count, not reduced.
///
/// @param before The flags before it.
fn check(name: Mnemonic, width: Width, a: u64, fill: u64, count: u8, before: Flags) {
    let double = matches!(name, Mnemonic::Shld | Mnemonic::Shrd);
    let values = [
        (Gpr::Rax, a),
        (Gpr::Rbx, fill),
        (Gpr::Rcx, 0xffff_ff00 | u64::from(count)),
    ];
    let mut machine = Machine::new().with(&values).with_flags(before);
    let (to, from, by) = (
        reg(Gpr::Rax, width),
        reg(Gpr::Rbx, width),
        reg(Gpr::Rcx, W8),
    );
    let operands: &[Operand] = if double { &[to, from, by] } else { &[to, by] };
    let mut constant = machine.clone();
    machine.run(&inst(name, width, operands));
    let mut operands = operands.to_vec();
    operands.pop();
    operands.push(Operand::Imm(count.into()));
    constant.run(&inst(name, width, &operands));
    assert_eq!(machine.cpu, constant.cpu);

    let context = format!("{name} {width:?} {a:#x}, {fill:#x}, {count}");
    let (rax, flags) = (machine.gpr(Gpr::Rax), machine.cpu.flags());
    let kept = if width >= W32 { 0 } else { a & !width.mask() };
    assert_eq!(rax & !width.mask(), kept, "{context}");
    let reduced = u32::from(count) % if width == W64 { 64 } else { 32 };
    if reduced == 0 {
        assert_eq!(rax & width.mask(), a & width.mask(), "{context}");
        assert_eq!(flags, before, "{context}");
        return;
    }
    if double && reduced > width.bits() {
        return;
    }
    let (result, carry, changed) = naive(name, width, a, fill, reduced);
    assert_eq!(rax & width.mask(), result, "{context}");
    assert_eq!(flags.contains(Flags::CF), carry, "{context}");
    assert_eq!(flags.contains(Flags::ZF), result == 0, "{context}");
    let sign = result >> (width.bits() - 1) & 1 == 1;
    assert_eq!(flags.contains(Flags::SF), sign, "{context}");
    let even = (result & 0xff).count_ones().is_multiple_of(2);
    assert_eq!(flags.contains(Flags::PF), even, "{context}");
    assert_eq!(flags.contains(Flags::DF), before.contains(Flags::DF));
    if reduced == 1 {
        assert_eq!(flags.contains(Flags::OF), changed, "{context}");
    }
}

#[test]
fn shifts_agree_with_moving_one_bit_at_a_time() {
    let mut random = Random::new(0x7368_6966_7400_0001);
    for width in Width::ALL {
        let bits = u8::try_from(width.bits()).expect("small");
        let counts = [
            0,
            1,
            2,
            bits - 1,
            bits,
            bits + 1,
            31,
            32,
            33,
            63,
            64,
            65,
            255,
        ];
        for name in [
            Mnemonic::Shl,
            Mnemonic::Shr,
            Mnemonic::Sar,
            Mnemonic::Shld,
            Mnemonic::Shrd,
        ] {
            if width == W8 && matches!(name, Mnemonic::Shld | Mnemonic::Shrd) {
                continue;
            }
            let top = width.mask() ^ (width.mask() >> 1);
            for count in counts {
                for a in [0, 1, top, top >> 1, width.mask(), random.next()] {
                    for before in [Flags::NONE, Flags::ALL] {
                        check(name, width, a, random.next(), count, before);
                    }
                }
            }
            for _ in 0..300 {
                let [count, ..] = random.next().to_le_bytes();
                check(name, width, random.next(), random.next(), count, Flags::CF);
            }
        }
    }
}

#[test]
fn shifts_by_hand() {
    let (cf, of, sf) = (Flags::CF, Flags::OF, Flags::SF);
    for (name, width, a, count, result, set, clear) in [
        (Mnemonic::Shl, W8, 0x80, 1, 0, cf | of, sf),
        (Mnemonic::Shl, W8, 0xc0, 1, 0x80, cf | sf, of),
        (Mnemonic::Shl, W32, 0x4000_0000, 1, 0x8000_0000, of | sf, cf),
        (Mnemonic::Shr, W16, 0x8001, 1, 0x4000, cf | of, sf),
        (Mnemonic::Shr, W64, 1 << 63, 63, 1, Flags::NONE, cf | sf),
        (Mnemonic::Sar, W8, 0x81, 1, 0xc0, cf | sf, of),
        // More than the width: only the sign is left.
        (Mnemonic::Sar, W8, 0x80, 31, 0xff, cf | sf, of),
        (Mnemonic::Sar, W8, 0x7f, 31, 0, Flags::ZF, cf | sf | of),
        (Mnemonic::Shl, W32, 1, 33, 2, Flags::NONE, cf | of | sf),
    ] {
        let mut machine = Machine::new()
            .with(&[(Gpr::Rbx, DATA)])
            .with_memory(DATA, a);
        let operands = [Operand::Mem(at(Gpr::Rbx, width)), Operand::Imm(count)];
        machine.run(&inst(name, width, &operands));
        let flags = machine.cpu.flags();
        assert_eq!(
            machine.peek(DATA),
            result,
            "{name} {width:?} {a:#x} {count}"
        );
        assert!(flags.contains(set), "{name} {a:#x}: {flags}");
        assert_eq!(flags.without(clear), flags, "{name} {a:#x}: {flags}");
    }
}

#[test]
fn rotations_lose_nothing() {
    let mut random = Random::new(0x726f_7400_0000_0001);
    let (cf, of) = (Flags::CF, Flags::OF);
    for width in Width::ALL {
        let bits = width.bits();
        for count in 0..=255_u8 {
            let value = random.next();
            let mask = if width == W64 { 63 } else { 31 };
            let reduced = u32::from(count) & mask;
            let inside = value & width.mask();
            let (mut left, mut right) = (inside, inside);
            for _ in 0..reduced {
                left = (left << 1 | left >> (bits - 1)) & width.mask();
                right = right >> 1 | (right & 1) << (bits - 1);
            }
            let top = |value: u64, below: u32| value >> (bits - 1 - below) & 1 == 1;
            for (name, result, carry, overflow) in [
                (
                    Mnemonic::Rol,
                    left,
                    left & 1 == 1,
                    top(left, 0) != (left & 1 == 1),
                ),
                (
                    Mnemonic::Ror,
                    right,
                    top(right, 0),
                    top(right, 0) != top(right, 1),
                ),
            ] {
                for before in [Flags::NONE, Flags::ALL] {
                    let values = [(Gpr::Rax, value), (Gpr::Rcx, 0xff00 | u64::from(count))];
                    let mut machine = Machine::new().with(&values).with_flags(before);
                    let operands = [reg(Gpr::Rax, width), reg(Gpr::Rcx, W8)];
                    machine.run(&inst(name, width, &operands));
                    let context = format!("{name} {width:?} {value:#x} {count}");
                    let (rax, flags) = (machine.gpr(Gpr::Rax), machine.cpu.flags());
                    assert_eq!(rax & width.mask(), result, "{context}");
                    if reduced == 0 {
                        assert_eq!(flags, before, "{context}");
                        continue;
                    }
                    let kept = before.without(cf | of);
                    assert_eq!(flags.without(cf | of), kept, "{context}");
                    assert_eq!(flags.contains(cf), carry, "{context}");
                    if reduced == 1 {
                        assert_eq!(flags.contains(of), overflow, "{context}");
                    }
                }
            }
        }
    }
}

#[test]
fn bsf_and_bsr_find_a_bit() {
    let kept = Flags::ALL.without(Flags::ZF);
    for width in [W16, W32, W64] {
        let top = width.bits() - 1;
        for bit in 0..width.bits() {
            // Ones above it, also out of the operand, do not matter to `bsf`, and
            // ones below it do not to `bsr`.
            for (name, value) in [
                (Mnemonic::Bsf, u64::MAX << bit),
                (Mnemonic::Bsr, !width.mask() | width.mask() >> (top - bit)),
            ] {
                let mut machine = Machine::new()
                    .with(&[(Gpr::Rcx, value)])
                    .with_flags(Flags::ALL);
                let operands = [reg(Gpr::Rax, width), reg(Gpr::Rcx, width)];
                machine.run(&inst(name, width, &operands));
                assert_eq!(machine.gpr(Gpr::Rax), bit.into(), "{name}");
                assert_eq!(machine.cpu.flags(), kept, "{name}");
            }
        }
        for name in [Mnemonic::Bsf, Mnemonic::Bsr] {
            let above = !width.mask();
            let mut machine = Machine::new().with(&[(Gpr::Rcx, above), (Gpr::Rax, u64::MAX)]);
            let operands = [reg(Gpr::Rax, width), reg(Gpr::Rcx, width)];
            machine.run(&inst(name, width, &operands));
            assert_eq!(machine.gpr(Gpr::Rax), u64::MAX, "it is not changed");
            assert_eq!(machine.cpu.flags(), Flags::ZF);
        }
    }
}

#[test]
fn btr_and_bts_change_the_bit_that_they_read() {
    const MIDDLE: u64 = DATA + 0x800;
    for width in [W16, W32, W64] {
        for (name, start, end) in [(Mnemonic::Btr, u64::MAX, false), (Mnemonic::Bts, 0, true)] {
            let bits = i64::from(width.bits());
            for number in [0, 1, bits - 1, bits, 255] {
                let mut machine = Machine::new().with(&[(Gpr::Rax, start)]);
                let operands = [reg(Gpr::Rax, width), Operand::Imm(number)];
                machine.run(&inst(name, width, &operands));
                let expected = (start ^ 1 << (number % bits)) & width.mask();
                assert_eq!(machine.gpr(Gpr::Rax) & width.mask(), expected);
                assert_eq!(machine.cpu.flags(), Flags::CF.when(!end), "{name}");
            }
            // With the number in a register it can be anywhere.
            for number in [-4097_i64, -1, 0, 63, 64, 1000] {
                let byte = MIDDLE.wrapping_add_signed(number.div_euclid(8));
                let mask = 1_u8 << number.rem_euclid(8);
                let old = if end { 0 } else { 0xff };
                let mut machine = Machine::new().with(&[
                    (Gpr::Rbx, MIDDLE),
                    (Gpr::Rcx, number.cast_unsigned() & width.mask()),
                ]);
                machine
                    .space
                    .write(byte - 8, &[old; 17])
                    .expect("it is writable");
                let operands = [Operand::Mem(at(Gpr::Rbx, width)), reg(Gpr::Rcx, width)];
                machine.run(&inst(name, width, &operands));
                let mut bytes = [0; 17];
                machine
                    .space
                    .peek(byte - 8, &mut bytes)
                    .expect("it is mapped");
                let mut expected = [old; 17];
                expected[8] ^= mask;
                assert_eq!(bytes, expected, "{name} {width:?} {number}");
                assert_eq!(machine.cpu.flags(), Flags::CF.when(!end), "{name}");
            }
        }
    }
}

#[test]
fn bt_reads_a_bit_of_the_operand() {
    for width in [W16, W32, W64] {
        let bits = i64::from(width.bits());
        for number in [0, 1, bits - 1, bits, bits + 3, 255] {
            let inside = number % bits;
            for value in [1_u64 << inside, !(1 << inside)] {
                let expected = Flags::CF.when(value >> inside & 1 == 1);
                let values = [
                    (Gpr::Rax, value),
                    (Gpr::Rbx, DATA + 8),
                    (Gpr::Rcx, number.cast_unsigned()),
                ];
                let machine = Machine::new()
                    .with(&values)
                    .with_memory(DATA + 8, value)
                    .with_flags(Flags::ALL);
                let place = Operand::Mem(at(Gpr::Rbx, width));
                for operands in [
                    [reg(Gpr::Rax, width), reg(Gpr::Rcx, width)],
                    [reg(Gpr::Rax, width), Operand::Imm(number)],
                    // The immediate never leaves the operand.
                    [place, Operand::Imm(number)],
                ] {
                    let mut machine = machine.clone();
                    machine.run(&inst(Mnemonic::Bt, width, &operands));
                    let flags = Flags::ALL.without(Flags::CF) | expected;
                    assert_eq!(machine.cpu.flags(), flags, "{operands:?}");
                }
            }
        }
    }
}

#[test]
fn bt_with_a_register_reaches_outside_the_operand() {
    const MIDDLE: u64 = DATA + 0x800;
    for width in [W16, W32, W64] {
        for number in [
            -4097_i64, -129, -64, -1, 0, 15, 16, 31, 63, 64, 1000, 0x3fff,
        ] {
            let byte = MIDDLE.wrapping_add_signed(number.div_euclid(8));
            let bit = number.rem_euclid(8);
            let mut machine = Machine::new().with(&[
                (Gpr::Rbx, MIDDLE),
                // What is above the operand is not part of the number.
                (Gpr::Rcx, number.cast_unsigned() & width.mask()),
            ]);
            machine
                .space
                .write(byte, &[1 << bit])
                .expect("it is writable");
            let operands = [Operand::Mem(at(Gpr::Rbx, width)), reg(Gpr::Rcx, width)];
            machine.run(&inst(Mnemonic::Bt, width, &operands));
            assert_eq!(machine.cpu.flags(), Flags::CF, "{width:?} {number}");
        }
    }
    // With the prefix 67 the element is found modulo 32 bits.
    let mem = Mem {
        address_width: W32,
        displacement: 8,
        ..at(Gpr::Rbx, W32)
    };
    let mut machine = Machine::new()
        .with(&[
            (Gpr::Rbx, DATA + (7 << 32) - 4),
            (Gpr::Rcx, u64::from(u32::MAX)),
        ])
        .with_memory(DATA, 1 << 31);
    let operands = [Operand::Mem(mem), reg(Gpr::Rcx, W32)];
    machine.run(&inst(Mnemonic::Bt, W32, &operands));
    assert_eq!(machine.cpu.flags(), Flags::CF);
}
