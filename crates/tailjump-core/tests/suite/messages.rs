/*
 * @file messages.rs
 * @brief Every error explains itself, and no two say the same.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Every error explains itself, and no two say the same.

use std::collections::BTreeSet;
use std::error::Error;

use tailjump_core::exec::{Exception, Protection, StepError};
use tailjump_core::machine::Exhausted;
use tailjump_core::mem::{
    Access, BoundsError, Limit, MapError, ObjectError, ProtectError, RangeError, WriteError,
};

use crate::support::{beyond, denied, non_canonical, space, unmapped};

/// @brief Checks that the messages are different and not empty.
///
/// @param errors The errors.
fn distinct(errors: &[&dyn Error]) {
    let messages: BTreeSet<String> = errors.iter().map(ToString::to_string).collect();
    assert_eq!(messages.len(), errors.len(), "{messages:?}");
    assert!(!messages.contains(""));
}

#[test]
fn messages_are_distinct() {
    let object = space().create_object(&[]).expect("there is room");
    distinct(&[
        &BoundsError,
        &RangeError::Unaligned,
        &RangeError::Empty,
        &RangeError::Overflow,
        &Limit::Pages,
        &Limit::MappingSize,
        &Limit::Mappings,
        &Limit::ObjectSize,
        &Limit::Objects,
        &MapError::OutOfBounds,
        &MapError::UnalignedOffset,
        &MapError::OffsetOverflow,
        &MapError::UnknownObject(object),
        &MapError::Occupied { address: 1 },
        &ObjectError::NotHeld(object),
        &unmapped(1),
        &beyond(1),
        &non_canonical(1),
        &denied(1, Access::Read),
        &denied(1, Access::Write),
        &denied(1, Access::Execute),
        &Exception::DivideError,
        &Exception::Breakpoint,
        &Exception::FloatingPoint,
        &Exception::InvalidOpcode,
        &Exception::StackFault { address: 1 },
        &Exception::GeneralProtection(Protection::NonCanonical { address: 1 }),
        &Exception::GeneralProtection(Protection::Misaligned { address: 1 }),
        &Exception::GeneralProtection(Protection::Privileged),
        &Exception::PageFault(unmapped(1)),
        &StepError::Unsupported {
            length: 2,
            mnemonic: "emms".to_owned(),
        },
        &Exhausted::Instructions,
    ]);
}

#[test]
fn a_wrapped_cause_keeps_its_message() {
    let limit = Limit::Pages;
    for wrapped in [
        MapError::from(limit).to_string(),
        ObjectError::from(limit).to_string(),
        ProtectError::from(limit).to_string(),
        WriteError::from(limit).to_string(),
        StepError::Limit(limit).to_string(),
        Exhausted::Memory(limit).to_string(),
    ] {
        assert_eq!(wrapped, limit.to_string());
    }
    let fault = unmapped(0x1234);
    assert_eq!(WriteError::from(fault).to_string(), fault.to_string());
    assert_eq!(
        ProtectError::Unmapped { address: 0x1234 }.to_string(),
        "nothing is mapped at 0x1234"
    );
    let exception = Exception::PageFault(fault);
    assert_eq!(
        StepError::from(exception).to_string(),
        "page fault: nothing is mapped at 0x1234"
    );
    let object = space().create_object(&[]).expect("there is room");
    assert_eq!(
        ObjectError::Unknown(object).to_string(),
        "there is no object 0"
    );
}

#[test]
fn an_address_space_is_described_without_its_content() {
    let mut space = space();
    space.create_object(&[1; 100]).expect("there is room");
    let text = format!("{space:?}");
    assert!(text.contains("objects: 1, pages_in_use: 1"), "{text}");
}
