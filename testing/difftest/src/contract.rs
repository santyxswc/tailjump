/*
 * @file contract.rs
 * @brief What every processor must answer to a few fixed cases.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief What every processor must answer to a few fixed cases.
//!
//! The answers were written from the manual and do not come from any
//! implementation. An implementation that passes is connected correctly: the
//! registers are in the right order, the memory is the right one, exceptions are
//! recognized and nothing is left from one step to the next.

use crate::compare::{Line, changed_by_fault, differences};
use crate::subject::decode;
use crate::{Access, Case, End, Exception, MachineState, Outcome, Processor, REGISTER_NAMES};

/// @brief A case and its answer.
struct Check {
    /// @brief What it shows.
    name: &'static str,
    /// @brief The case, in the text form of [`Case`].
    case: &'static str,
    /// @brief How it ends.
    end: End,
    /// @brief The registers that change, with their new values.
    registers: &'static [(&'static str, u128)],
    /// @brief The bytes of memory that change, with the address of the first one.
    memory: Option<(u64, &'static [u8])>,
}

/// @brief A page fault.
///
/// @param address The address.
///
/// @param access The kind of access.
///
/// @return How the step ends.
const fn page_fault(address: u64, access: Access) -> End {
    End::Exception(Exception::PageFault {
        address,
        access: Some(access),
    })
}

/// @brief The battery.
const CHECKS: &[Check] = &[
    Check {
        name: "add eax, ebx carries out of 32 bits and clears the upper half",
        case: "code 01 d8\nrip 0x10000000\nrax 0xaaaaaaaaffffffff\nrbx 0x1\nrflags 0xa82",
        end: End::Completed,
        // CF PF AF ZF are 1; SF and OF, which were 1, are 0.
        registers: &[("rax", 0), ("rip", 0x1000_0002), ("rflags", 0x257)],
        memory: None,
    },
    Check {
        name: "adc rax, qword ptr [rbx] adds the carry",
        case: "code 48 13 03\nrip 0x10000000\nrax 0x1\nrbx 0x20000000\nrflags 0x203\n\
               memory 0x20000000 fd ff ff ff ff ff ff 7f",
        end: End::Completed,
        registers: &[
            ("rax", 0x7fff_ffff_ffff_ffff),
            ("rip", 0x1000_0003),
            ("rflags", 0x206),
        ],
        memory: None,
    },
    Check {
        name: "jz is taken",
        case: "code 74 10\nrip 0x10000020\nrflags 0x242",
        end: End::Completed,
        registers: &[("rip", 0x1000_0032)],
        memory: None,
    },
    Check {
        name: "jz is not taken",
        case: "code 74 10\nrip 0x10000020",
        end: End::Completed,
        registers: &[("rip", 0x1000_0022)],
        memory: None,
    },
    Check {
        name: "rep movsb does one iteration and stays",
        case: "code f3 a4\nrip 0x10000000\nrcx 0x3\nrsi 0x20000000\nrdi 0x30000fff\n\
               memory 0x20000000 5a",
        end: End::Completed,
        registers: &[("rcx", 2), ("rsi", 0x2000_0001), ("rdi", 0x3000_1000)],
        memory: Some((0x3000_0fff, &[0x5a])),
    },
    Check {
        name: "rep movsb with RCX = 0 does nothing",
        case: "code f3 a4\nrip 0x10000000\nrsi 0x20000000\nrdi 0x30000000",
        end: End::Completed,
        registers: &[("rip", 0x1000_0002)],
        memory: None,
    },
    Check {
        name: "stosd goes down with DF and stores at a high address",
        case: "code ab\nrip 0x10000000\nrax 0x12345678\nrdi 0x123456789010\nrflags 0x602",
        end: End::Completed,
        registers: &[("rdi", 0x1234_5678_900c), ("rip", 0x1000_0001)],
        memory: Some((0x1234_5678_9010, &[0x78, 0x56, 0x34, 0x12])),
    },
    Check {
        name: "mov rax, fs:[8] uses the base of FS",
        case: "code 64 48 8b 04 25 08 00 00 00\nrip 0x10000000\nfs_base 0x20000010\n\
               memory 0x20000018 01 02 03 04 05 06 07 08",
        end: End::Completed,
        registers: &[("rax", 0x0807_0605_0403_0201), ("rip", 0x1000_0009)],
        memory: None,
    },
    Check {
        name: "mov r15, gs:[r8] uses the base of GS",
        case: "code 65 4d 8b 38\nrip 0x10000000\nr8 0x4\ngs_base 0x20000014\n\
               memory 0x20000018 01",
        end: End::Completed,
        registers: &[("r15", 1), ("rip", 0x1000_0004)],
        memory: None,
    },
    Check {
        name: "a write to a page that can only be read is a page fault",
        case: "code 48 01 03\nrip 0x10000000\nrax 0x1\nrbx 0x20002010",
        end: page_fault(0x2000_2010, Access::Write),
        registers: &[],
        memory: None,
    },
    Check {
        name: "a push that does not fit in the page changes nothing",
        case: "code 50\nrip 0x10000000\nrax 0x1\nrsp 0x30000004",
        end: page_fault(0x2fff_fffc, Access::Write),
        registers: &[],
        memory: None,
    },
    Check {
        name: "a read of memory that is not mapped is a page fault",
        case: "code 8b 03\nrip 0x10000000\nrbx 0x40000000",
        end: page_fault(0x4000_0000, Access::Read),
        registers: &[],
        memory: None,
    },
    Check {
        name: "an instruction that continues in a page that is not mapped",
        case: "code 01 d8\nrip 0x10000fff",
        end: page_fault(0x1000_1000, Access::Fetch),
        registers: &[],
        memory: None,
    },
    Check {
        name: "an address that is not canonical is a general protection exception",
        case: "code 8b 03\nrip 0x10000000\nrbx 0x8000000000000000",
        end: End::Exception(Exception::GeneralProtection),
        registers: &[],
        memory: None,
    },
    Check {
        name: "div by zero",
        case: "code 48 f7 f3\nrip 0x10000000\nrax 0x7\nrdx 0x1",
        end: End::Exception(Exception::DivideError),
        registers: &[],
        memory: None,
    },
    Check {
        name: "hlt is privileged",
        case: "code f4\nrip 0x10000000",
        end: End::Exception(Exception::GeneralProtection),
        registers: &[],
        memory: None,
    },
    Check {
        name: "ud2",
        case: "code 0f 0b\nrip 0x10000000",
        end: End::Exception(Exception::InvalidOpcode),
        registers: &[],
        memory: None,
    },
    Check {
        name: "int3 is reported after the instruction",
        case: "code cc\nrip 0x10000000",
        end: End::Exception(Exception::Breakpoint),
        registers: &[("rip", 0x1000_0001)],
        memory: None,
    },
    Check {
        name: "syscall saves RIP and the flags",
        case: "code 0f 05\nrip 0x10000000\nrax 0x3c\nrcx 0x1\nr11 0x1\nrflags 0xad7",
        end: End::SystemCall,
        registers: &[("rcx", 0x1000_0002), ("r11", 0xad7), ("rip", 0x1000_0002)],
        memory: None,
    },
    Check {
        name: "movdqa xmm1, xmm14 copies the right register",
        case: "code 66 41 0f 6f ce\nrip 0x10000000\nxmm1 0x1\n\
               xmm14 0xffeeddccbbaa99887766554433221100",
        end: End::Completed,
        registers: &[
            ("xmm1", 0xffee_ddcc_bbaa_9988_7766_5544_3322_1100),
            ("rip", 0x1000_0005),
        ],
        memory: None,
    },
    Check {
        name: "movups stores the lowest byte first, at any address",
        case: "code 0f 11 03\nrip 0x10000000\nrbx 0x30000001\n\
               xmm0 0x0f0e0d0c0b0a09080706050403020100",
        end: End::Completed,
        registers: &[("rip", 0x1000_0003)],
        memory: Some((
            0x3000_0001,
            &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
        )),
    },
    Check {
        name: "paddd adds each 32 bits, and leaves MXCSR alone",
        case: "code 66 0f fe 03\nrip 0x10000000\nrbx 0x20000010\nmxcsr 0x1fa1\n\
               xmm0 0x7fffffffffffffff00000001ffffffff\n\
               memory 0x20000010 01 00 00 00 01 00 00 00 01 00 00 00 01",
        end: End::Completed,
        registers: &[
            ("xmm0", 0x8000_0000_0000_0000_0000_0002_0000_0000),
            ("rip", 0x1000_0004),
        ],
        memory: None,
    },
    Check {
        name: "divsd divides the lower half, and an exact quotient leaves MXCSR alone",
        case: "code f2 0f 5e 03\nrip 0x10000000\nrbx 0x20000003\nmxcsr 0x7fa1\n\
               xmm0 0x11111111222222223ff8000000000000\n\
               memory 0x20000003 00 00 00 00 00 00 e0 bf",
        end: End::Completed,
        registers: &[
            ("xmm0", 0x1111_1111_2222_2222_c008_0000_0000_0000),
            ("rip", 0x1000_0004),
        ],
        memory: None,
    },
    Check {
        name: "ucomiss with a NaN sets ZF, PF and CF, and clears the others",
        case: "code 0f 2e c1\nrip 0x10000000\nrflags 0xed7\n\
               xmm0 0x7fc00000\nxmm1 0x3f800000",
        end: End::Completed,
        registers: &[("rflags", 0x647), ("rip", 0x1000_0003)],
        memory: None,
    },
    Check {
        name: "nop, after all the others",
        case: "code 90\nrip 0x10000ffe\nrax 0x1\nr15 0xf\nrflags 0x202",
        end: End::Completed,
        registers: &[("rip", 0x1000_0fff)],
        memory: None,
    },
];

/// @brief Applies the changes of a check to a state.
///
/// @param before The state before the instruction.
///
/// @param check The check.
///
/// @return The state that is expected.
fn expected(before: &MachineState, check: &Check) -> MachineState {
    let mut after = before.clone();
    for (name, value) in check.registers {
        let number = u64::try_from(*value);
        let short = || number.expect("a number of 64 bits");
        match *name {
            "rip" => after.cpu.rip = short(),
            "rflags" => after.cpu.rflags = short(),
            _ if name.starts_with("xmm") => {
                let index: usize = name[3..].parse().expect("a number");
                after.cpu.xmm[index] = *value;
            }
            _ => {
                let index = REGISTER_NAMES.iter().position(|register| register == name);
                after.cpu.gpr[index.expect("a register")] = short();
            }
        }
    }
    if let Some((address, bytes)) = check.memory {
        after.memory.write(address, bytes);
    }
    after
}

/// @brief An implementation that passed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passed {
    /// @brief How many cases it executed as expected.
    pub cases: usize,
    /// @brief The cases with an instruction that it does not support. Only one
    /// that is not under test can be here.
    pub unsupported: Vec<&'static str>,
}

/// @brief Runs the battery on an implementation.
///
/// @param processor The implementation.
///
/// @return How it passed.
///
/// @retval `Err` A sentence for each wrong answer.
pub fn check(processor: &mut dyn Processor) -> Result<Passed, Vec<String>> {
    let mut wrong = Vec::new();
    let mut unsupported = Vec::new();
    // Twice, so that each case also runs after a different one.
    for check in CHECKS.iter().chain(CHECKS.iter().rev()) {
        let case: Case = match check.case.parse() {
            Ok(case) => case,
            Err(error) => {
                wrong.push(format!("{}: {error}", check.name));
                continue;
            }
        };
        let before = case.machine();
        let expected = Outcome {
            after: expected(&before, check),
            end: check.end,
        };
        let answer = match processor.step(&before) {
            Ok(answer) => answer,
            Err(error) => {
                wrong.push(format!("{}: {error}", check.name));
                continue;
            }
        };
        let may_refuse = decode(&case.code, case.cpu.rip).is_none();
        let mut found = if answer.end == End::Unsupported && may_refuse {
            if !unsupported.contains(&check.name) {
                unsupported.push(check.name);
            }
            Vec::new()
        } else {
            differences(&expected, &answer)
        };
        found.extend(changed_by_fault(&before, &answer));
        for difference in found {
            let line = Line {
                difference,
                before: &before,
                a: &expected,
                b: &answer,
            };
            wrong.push(format!("{}: {line}", check.name));
        }
    }
    if wrong.is_empty() {
        Ok(Passed {
            cases: CHECKS.len() - unsupported.len(),
            unsupported,
        })
    } else {
        Err(wrong)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HarnessError;

    /// @brief A processor that knows the answers.
    struct Cheater {
        /// @brief Number of the check that it answers wrongly.
        wrong: Option<usize>,
    }

    impl Processor for Cheater {
        fn name(&self) -> &'static str {
            "cheater"
        }

        fn model(&self) -> String {
            String::new()
        }

        fn step(&mut self, before: &MachineState) -> Result<Outcome, HarnessError> {
            let index = CHECKS
                .iter()
                .position(|check| check.case.parse::<Case>().unwrap().machine() == *before)
                .unwrap();
            let mut after = expected(before, &CHECKS[index]);
            if self.wrong == Some(index) {
                after.cpu.gpr[13] ^= 1;
            }
            Ok(Outcome {
                after,
                end: CHECKS[index].end,
            })
        }
    }

    #[test]
    fn a_wrong_answer_to_any_case_is_noticed() {
        assert_eq!(
            check(&mut Cheater { wrong: None }),
            Ok(Passed {
                cases: CHECKS.len(),
                unsupported: Vec::new(),
            })
        );
        for index in 0..CHECKS.len() {
            let wrong = check(&mut Cheater { wrong: Some(index) }).unwrap_err();
            assert!(wrong[0].contains("r13"), "{wrong:?}");
        }
    }

    #[test]
    fn a_processor_that_fails_is_reported() {
        /// @brief A processor that never works.
        struct Broken;
        impl Processor for Broken {
            fn name(&self) -> &'static str {
                "broken"
            }

            fn model(&self) -> String {
                String::new()
            }

            fn step(&mut self, _before: &MachineState) -> Result<Outcome, HarnessError> {
                Err(HarnessError("out of order".to_owned()))
            }
        }
        let wrong = check(&mut Broken).unwrap_err();
        assert_eq!(wrong.len(), 2 * CHECKS.len());
        assert!(wrong[0].ends_with(": out of order"));
    }
}
