/*
 * @file fetch.rs
 * @brief Reading the instruction at RIP, with a decoder made for the test.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Reading the instruction at RIP, with a decoder made for the test.

use std::cell::RefCell;

use tailjump_core::exec::{Exception, Step, StepError, fetch, step};
use tailjump_core::inst::{DecodeError, Decoder, Inst, Mnemonic, Width};
use tailjump_core::mem::{Access, Permissions};

use crate::machine::{Machine, page_fault, protection};
use crate::support::{HOLE, PAGE, denied, unmapped};

/// @brief A decoder that always gives the same answer.
struct Scripted {
    /// @brief The number of bytes that it wants before it answers.
    needs: usize,
    /// @brief The answer.
    answer: Result<Inst, DecodeError>,
    /// @brief The bytes and the address of the last question.
    asked: RefCell<(Vec<u8>, u64)>,
}

impl Scripted {
    /// @brief A decoder for one answer.
    ///
    /// @param needs The number of bytes that it wants.
    ///
    /// @param answer The answer.
    ///
    /// @return The decoder.
    fn new(needs: usize, answer: Result<Inst, DecodeError>) -> Self {
        let asked = RefCell::default();
        Self {
            needs,
            answer,
            asked,
        }
    }

    /// @brief A decoder that finds a `nop`.
    ///
    /// @param length Its length.
    ///
    /// @return The decoder.
    fn nop(length: u8) -> Self {
        let nop = Inst::new(Mnemonic::Nop, Width::W64, length, &[]);
        Self::new(length.into(), Ok(nop.expect("a valid length")))
    }
}

impl Decoder for Scripted {
    /// @brief Gives the answer, if there are enough bytes.
    ///
    /// @param bytes The code.
    ///
    /// @param ip Address of the first byte.
    ///
    /// @return The instruction.
    ///
    /// @retval `Err(_)` The answer, or that there are not enough bytes.
    fn decode(&self, bytes: &[u8], ip: u64) -> Result<Inst, DecodeError> {
        *self.asked.borrow_mut() = (bytes.to_vec(), ip);
        if bytes.len() < self.needs {
            return Err(DecodeError::NeedMoreBytes);
        }
        self.answer.clone()
    }
}

/// @brief A page of code, with nothing after it.
const TEXT: u64 = 0x70_0000;

/// @brief A machine with [`TEXT`] and RIP somewhere in it.
///
/// @param rip The address.
///
/// @return The machine.
fn at(rip: u64) -> Machine {
    let code = Permissions::EXECUTE;
    let mut machine = Machine::new().with_page(TEXT, code);
    machine.cpu.set_rip(rip);
    machine
}

/// @brief Executes one step that has to fail, and asserts that nothing changed.
///
/// @param machine The machine.
///
/// @param decoder The decoder.
///
/// @return The error.
fn refuse(mut machine: Machine, decoder: &Scripted) -> StepError {
    let before = machine.cpu.clone();
    let error = step(&mut machine.cpu, &mut machine.space, decoder);
    assert_eq!(machine.cpu, before);
    error.expect_err("it has to fail")
}

#[test]
fn an_instruction_is_read_and_executed() {
    let mut machine = at(TEXT + 5);
    let decoder = Scripted::nop(4);
    let done = step(&mut machine.cpu, &mut machine.space, &decoder);
    assert_eq!((done, machine.cpu.rip()), (Ok(Step::Finished), TEXT + 9));
    assert_eq!(*decoder.asked.borrow(), (vec![0; 15], TEXT + 5));
}

#[test]
fn only_the_bytes_of_the_instruction_have_to_be_there() {
    let end = TEXT + PAGE;
    for length in 1..=15 {
        let machine = at(end - u64::from(length));
        let decoder = Scripted::nop(length);
        let inst = fetch(&machine.cpu, &machine.space, &decoder).expect("it fits");
        assert_eq!(inst.length(), length);
        let machine = at(end - u64::from(length) + 1);
        assert_eq!(refuse(machine, &decoder), page_fault(unmapped(end)));
    }
    let machine = at(end - 2).with_page(end, Permissions::READ);
    let fault = denied(end, Access::Execute);
    assert_eq!(refuse(machine, &Scripted::nop(3)), page_fault(fault));
    // One that is not complete with all the bytes that there can be is not an
    // instruction, and the next page has nothing to do with it.
    let endless = Scripted::new(16, Err(DecodeError::Invalid));
    let error = StepError::Exception(Exception::InvalidOpcode);
    assert_eq!(refuse(at(end - 15), &endless), error);
    // What is not an instruction is known without the next page.
    let invalid = Scripted::new(1, Err(DecodeError::Invalid));
    let error = StepError::Exception(Exception::InvalidOpcode);
    assert_eq!(refuse(at(end - 1), &invalid), error);
}

#[test]
fn an_address_of_code_can_be_wrong() {
    let nop = Scripted::nop(1);
    assert_eq!(refuse(at(HOLE), &nop), protection(HOLE));
    assert_eq!(refuse(at(1), &nop), page_fault(unmapped(1)));
    let last = u64::MAX;
    assert_eq!(refuse(at(last), &nop), page_fault(unmapped(last)));
}

#[test]
fn what_the_decoder_says_is_kept_apart() {
    let unsupported = Scripted::new(
        2,
        Err(DecodeError::Unsupported {
            length: 2,
            mnemonic: "emms".to_owned(),
        }),
    );
    let expected = StepError::Unsupported {
        length: 2,
        mnemonic: "emms".to_owned(),
    };
    assert_eq!(refuse(at(TEXT), &unsupported), expected);
    // A decoder must not ask for more than 15 bytes. If it does, that is not an
    // instruction.
    let insatiable = Scripted::new(16, Err(DecodeError::Invalid));
    let error = StepError::Exception(Exception::InvalidOpcode);
    assert_eq!(refuse(at(TEXT), &insatiable), error);
}
