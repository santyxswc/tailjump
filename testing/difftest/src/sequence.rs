/*
 * @file sequence.rs
 * @brief Short programs that every processor executes step by step.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Short programs that every processor executes step by step.
//!
//! A case of one instruction has a state that was made for it. In a sequence each
//! instruction gets what the ones before it left: flags of an addition for a
//! subtraction with borrow, half of a register, a value that was pushed. After
//! each step the states are compared and judged as those of any other case.
//!
//! A sequence is a [`Case`] with several instructions in its code. Its jumps are
//! conditional and skip one instruction, and there are no other branches. The
//! registers that give an address are chosen before any instruction writes to
//! them, so most sequences are executed to the end.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use iced_x86::{InstructionInfoFactory, OpAccess, Register};

use crate::campaign::{
    ALIKE, Failure, KEPT, Processors, Report, Verdict, execute, judge, shape, vendor,
};
use crate::random::Random;
use crate::reduce::reduce;
use crate::subject::{LONGEST, decode, is_memory, register_value};
use crate::{
    Case, CpuState, End, FLAGS_ALWAYS_SET, Generator, REGIONS, STATUS_FLAGS, layout, operations,
    prepare,
};

/// @brief Name of the sequences in the reports.
pub const NAME: &str = "sequence";
/// @brief The most instructions that a sequence has.
const MOST: u64 = 16;
/// @brief Steps after which a sequence is left. An iteration is a step.
const STEPS: usize = 128;
/// @brief Sequences that a thread takes each time.
const PART: u32 = 500;
/// @brief Operations that are not in a sequence: those that leave it, and `hlt`,
/// `int3` and `ud2`, which never complete.
const EXCLUDED: [&str; 9] = [
    "call", "hlt", "int3", "jcc", "jmp", "loop", "ret", "syscall", "ud2",
];
/// @brief Number of RCX.
const RCX: usize = 1;
/// @brief Number of RSP.
const RSP: usize = 4;

/// @brief Which sequences to execute.
#[derive(Debug, Clone, Copy)]
pub struct Plan {
    /// @brief Number of the first one.
    pub first: u32,
    /// @brief How many.
    pub count: u32,
    /// @brief The seed.
    pub seed: u64,
    /// @brief How many threads.
    pub jobs: usize,
}

/// @brief A sequence while it is written.
struct Draft {
    /// @brief The sequence.
    case: Case,
    /// @brief The registers that an instruction has written, one bit for each.
    written: u16,
    /// @brief The registers that an address needs as they are.
    fixed: u16,
}

/// @brief The bit of a register in a set of them.
///
/// @param register The register, of any size.
///
/// @return The bit, or 0 if it is not a general one.
fn bit(register: Register) -> u16 {
    if register.is_gpr() {
        1 << register.full_register().number()
    } else {
        0
    }
}

impl Generator {
    /// @brief Produces a sequence.
    ///
    /// @param index Its number.
    ///
    /// @return The case. It has from 2 to 16 instructions, one after another.
    #[must_use]
    pub fn sequence(&self, index: u32) -> Case {
        let mut random = Random::for_case(self.seed, NAME, index);
        let mut cpu = CpuState {
            gpr: std::array::from_fn(|_| random.value()),
            rip: layout::CODE + random.below(layout::PAGE - MOST * LONGEST as u64),
            rflags: FLAGS_ALWAYS_SET | random.next() & STATUS_FLAGS,
            fs_base: prepare::segment_base(&mut random),
            gs_base: prepare::segment_base(&mut random),
            xmm: std::array::from_fn(|_| random.vector()),
            mxcsr: random.mxcsr(),
        };
        if random.chance(50) {
            // Two floating-point numbers of 32 bits or one of 64 in each register.
            cpu.mxcsr = random.float_mxcsr();
            for vector in &mut cpu.xmm {
                let low = if random.chance(50) {
                    random.float(64)
                } else {
                    random.float(32) << 32 | random.float(32)
                };
                *vector = *vector >> 64 << 64 | u128::from(low);
            }
        }
        cpu.gpr[RSP] = layout::STACK + layout::PAGE / 4 + random.below(layout::PAGE / 2);
        let mut draft = Draft {
            case: Case {
                cpu,
                code: Vec::new(),
                fill: random.next(),
                patches: Vec::new(),
            },
            written: 0,
            fixed: 1 << RSP,
        };
        let mut operations = operations();
        operations.retain(|name| !EXCLUDED.contains(name));
        let length = 2 + random.below(MOST - 1);
        // Where a jump has the distance that is still to be written.
        let mut jump = None;
        for number in 0..length {
            if jump.is_none() && number + 1 < length && random.chance(8) {
                let condition =
                    random.pick(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);
                jump = Some(draft.case.code.len());
                draft.case.code.extend([0x70 | condition, 0]);
                continue;
            }
            let start = draft.case.code.len();
            while !draft.push(*self, random.pick(&operations), &mut random) {}
            if let Some(from) = jump.take() {
                let skipped = draft.case.code.len() - start;
                draft.case.code[from + 1] = u8::try_from(skipped).unwrap_or_default();
            }
        }
        draft.case
    }
}

impl Draft {
    /// @brief Adds an instruction.
    ///
    /// @param generator Source of the instructions.
    ///
    /// @param operation The operation.
    ///
    /// @param random Source of the choices.
    ///
    /// @return Whether it was added. It is not if it would almost surely fail.
    fn push(&mut self, generator: Generator, operation: &str, random: &mut Random) -> bool {
        let index = u32::try_from(random.below(1 << 31)).unwrap_or_default();
        let Some(Case { code, .. }) = generator.case(operation, index) else {
            return false;
        };
        // Most divisions overflow.
        if code.len() > LONGEST || matches!(operation, "div" | "idiv") && random.chance(70) {
            return false;
        }
        let mut alone = Case {
            code,
            patches: Vec::new(),
            ..self.case.clone()
        };
        alone.cpu.rip += self.case.code.len() as u64;
        let Some((instruction, _)) = decode(&alone.code, alone.cpu.rip) else {
            return false;
        };
        let mut factory = InstructionInfoFactory::new();
        let info = factory.info(&instruction);
        let mut addresses = 0;
        for memory in info.used_memory() {
            addresses |= bit(memory.base()) | bit(memory.index());
        }
        let repeated = instruction.is_string_instruction()
            && (instruction.has_rep_prefix() || instruction.has_repne_prefix());
        // The distance of `bt` is one more register in the address.
        let distant = matches!(operation, "bt" | "btr" | "bts")
            && instruction.op1_kind() == iced_x86::OpKind::Register;
        let counter = if repeated { 1 << RCX } else { 0 };
        if addresses & self.written != 0
            || counter & (self.written | self.fixed | addresses) != 0
            || distant && !info.used_memory().is_empty()
        {
            return false;
        }
        if repeated {
            alone.cpu.gpr[RCX] = random.below(5);
        }
        if addresses & self.fixed == 0 {
            let size = instruction.memory_size().size().max(1) as u64;
            for operand in 0..instruction.op_count() {
                if is_memory(instruction.op_kind(operand)) {
                    let target = prepare::target(size, random);
                    prepare::point(&mut alone, &instruction, operand, target);
                }
            }
        }
        // The displacement may have changed.
        let Some((instruction, _)) = decode(&alone.code, alone.cpu.rip) else {
            return false;
        };
        let info = factory.info(&instruction);
        let reachable = info.used_memory().iter().all(|memory| {
            let writes = !matches!(memory.access(), OpAccess::Read | OpAccess::CondRead);
            let value = |register, _, _| register_value(&alone.cpu, register);
            let size = memory.memory_size().size().max(1) as u64;
            memory.access() == OpAccess::NoMemAccess
                || memory
                    .virtual_address(0, value)
                    .is_some_and(|address| is_reachable(address, size, writes))
        });
        if !reachable && random.chance(98) {
            return false;
        }
        for used in info.used_registers() {
            let reads = matches!(
                used.access(),
                OpAccess::Read | OpAccess::CondRead | OpAccess::NoMemAccess
            );
            // A push or a pop moves RSP by little.
            let moves = matches!(operation, "push" | "pop")
                && used.register().full_register() == Register::RSP
                && instruction.op0_register().full_register() != Register::RSP;
            if !reads && !moves {
                self.written |= bit(used.register());
            }
        }
        self.fixed |= addresses | counter;
        self.case.cpu.gpr = alone.cpu.gpr;
        self.case.code.extend(alone.code);
        true
    }
}

/// @brief Tells whether an access is possible.
///
/// @param address The first byte.
///
/// @param size How many bytes.
///
/// @param writes Whether it is a write.
///
/// @return Whether all of it is in one region that allows it.
fn is_reachable(address: u64, size: u64, writes: bool) -> bool {
    let inside = |region: &crate::Region| {
        let last = address.wrapping_add(size - 1);
        address <= last
            && (region.start..region.end()).contains(&address)
            && last < region.end()
            && (region.writable || !writes)
    };
    REGIONS.iter().any(inside)
}

/// @brief How the execution of a sequence ended.
#[derive(Debug)]
pub enum Ending {
    /// @brief After the last instruction.
    Whole,
    /// @brief Before it, with an exception or too many steps.
    Early,
    /// @brief With a difference that nothing explains.
    Different {
        /// @brief Position in the code of the instruction.
        offset: usize,
        /// @brief Its size.
        length: usize,
        /// @brief What was found.
        verdict: Verdict,
    },
}

/// @brief Something that receives the operation and the verdict of each step.
type Observer<'a> = &'a mut dyn FnMut(&'static str, &Verdict);

/// @brief Executes a sequence and compares the states after each step.
///
/// The next step starts from the state of the first processor, for all of them.
/// If nothing was different, that is also the state of the others.
///
/// @param case The sequence.
///
/// @param processors The processors.
///
/// @param\[out\] busy Receives the time that each one needed.
///
/// @param observe Receives each step.
///
/// @return How it ended.
///
/// @retval `Err` The operation where a processor failed, and its message.
fn walk(
    case: &Case,
    processors: &mut Processors,
    busy: &mut BTreeMap<&'static str, Duration>,
    observe: Observer<'_>,
) -> Result<Ending, (&'static str, String)> {
    let vendor = vendor(processors);
    let mut state = case.machine();
    for number in 0..STEPS {
        let distance = state.cpu.rip.wrapping_sub(case.cpu.rip);
        let offset = usize::try_from(distance).unwrap_or(usize::MAX);
        let Some(rest) = case.code.get(offset..).filter(|rest| !rest.is_empty()) else {
            return Ok(Ending::Whole);
        };
        let Some((instruction, operation)) = decode(rest, state.cpu.rip) else {
            return Err((NAME, format!("nothing under test at {:#x}", state.cpu.rip)));
        };
        let code = &rest[..instruction.len()];
        let mut outcomes = execute(&state, processors, number > 0, busy)
            .map_err(|message| (operation, message))?;
        let verdict = judge(code, &state, &outcomes, vendor);
        observe(operation, &verdict);
        if !verdict.problems.is_empty() {
            return Ok(Ending::Different {
                offset,
                length: code.len(),
                verdict,
            });
        }
        if outcomes.is_empty() || outcomes[0].1.end != End::Completed {
            return Ok(Ending::Early);
        }
        state = outcomes.swap_remove(0).1.after;
    }
    Ok(Ending::Early)
}

/// @brief Executes a sequence that was saved.
///
/// @param case The sequence.
///
/// @param processors The processors.
///
/// @return How it ended.
///
/// @retval `Err` The message of a processor that failed.
pub fn replay(case: &Case, processors: &mut Processors) -> Result<Ending, String> {
    walk(case, processors, &mut BTreeMap::new(), &mut |_, _| {}).map_err(|(_, message)| message)
}

/// @brief Reduces a sequence that failed.
///
/// @param case The sequence.
///
/// @param place Position and size of the instruction that failed.
///
/// @param verdict What was found.
///
/// @param processors The processors.
///
/// @return A sequence that fails in the same way, without the instructions and
/// the values that are not needed, and the differences.
fn smallest(
    case: &Case,
    place: (usize, usize),
    verdict: &Verdict,
    processors: &mut Processors,
) -> (Case, Vec<String>) {
    let signature = verdict.signature();
    let mut fails = |case: &Case| match replay(case, processors) {
        Ok(Ending::Different { verdict, .. }) => verdict.signature() == signature,
        _ => false,
    };
    let mut small = case.clone();
    small.code.truncate(place.0 + place.1);
    // From the last one, so that the positions before it stay the same.
    for (start, size) in instructions(&small).into_iter().rev() {
        let mut shorter = small.clone();
        shorter.code.drain(start..start + size);
        if fails(&shorter) {
            small = shorter;
        }
    }
    let small = reduce(&small, &mut fails);
    let lines = match replay(&small, processors) {
        Ok(Ending::Different {
            offset, verdict, ..
        }) => {
            let mut lines = vec![format!("in the instruction at byte {offset}")];
            lines.extend(verdict.lines());
            lines
        }
        _ => vec!["it does not fail again".to_owned()],
    };
    (small, lines)
}

/// @brief Finds the instructions of a sequence.
///
/// @param case The sequence.
///
/// @return The position and the size of each one.
fn instructions(case: &Case) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut start = 0;
    while let Some((instruction, _)) = decode(&case.code[start..], case.cpu.rip) {
        found.push((start, instruction.len()));
        start += instruction.len();
    }
    found
}

/// @brief Executes some sequences one after another.
///
/// @param plan What to run.
///
/// @param first Number of the first one.
///
/// @param processors The processors of this thread.
///
/// @return The report about them.
fn part(plan: &Plan, first: u32, processors: &mut Processors) -> Report {
    let generator = Generator::new(plan.seed);
    let mut report = Report::default();
    let mut busy = BTreeMap::new();
    let last = first.saturating_add(PART).min(plan.first + plan.count);
    for index in first..last {
        let case = generator.sequence(index);
        report.sequences += 1;
        let ending = walk(&case, processors, &mut busy, &mut |operation, verdict| {
            report.executed += 1;
            report.add(operation, verdict);
        });
        let (case, lines) = match ending {
            Ok(Ending::Whole) => {
                report.whole += 1;
                continue;
            }
            Ok(Ending::Early) => continue,
            Ok(Ending::Different { .. }) if report.failures.len() >= KEPT => continue,
            Ok(Ending::Different {
                offset,
                length,
                verdict,
            }) => smallest(&case, (offset, length), &verdict, processors),
            Err((operation, message)) => {
                report.executed += 1;
                report.add_error(operation, processors);
                (case, vec![message])
            }
        };
        report.failures.push(Failure {
            operation: NAME,
            index,
            case,
            lines,
        });
    }
    report.busy = busy;
    report
}

/// @brief Executes sequences.
///
/// @param plan What to run.
///
/// @param create Creates the processors of a thread, in the thread.
///
/// @return The report. The counts are of steps, by operation. It does not depend
/// on the number of threads, except for the times.
///
/// @retval `Err` The processors could not be created.
pub fn run(
    plan: &Plan,
    create: &(dyn Fn() -> Result<Processors, String> + Sync),
) -> Result<Report, String> {
    let next = AtomicU32::new(0);
    let report = Mutex::new(Report::default());
    let worker = || -> Result<(), String> {
        let mut processors = create()?;
        loop {
            let done = next.fetch_add(1, Ordering::Relaxed).saturating_mul(PART);
            if done >= plan.count {
                return Ok(());
            }
            let part = part(plan, plan.first + done, &mut processors);
            report.lock().map_err(|_| "a thread panicked")?.merge(part);
        }
    };
    std::thread::scope(|scope| {
        let threads: Vec<_> = (0..plan.jobs.max(1)).map(|_| scope.spawn(worker)).collect();
        threads
            .into_iter()
            .try_for_each(|thread| thread.join().map_err(|_| "a thread panicked".to_owned())?)
    })?;
    let mut report = report.into_inner().map_err(|_| "a thread panicked")?;
    report.failures.sort_by_key(|failure| failure.index);
    let mut shapes: Vec<Vec<String>> = Vec::new();
    report.failures.retain(|failure| {
        // The first line has the position.
        let shape = shape(&failure.lines[1..]);
        let alike = shapes.iter().filter(|other| **other == shape).count();
        shapes.push(shape);
        alike < ALIKE
    });
    report.failures.truncate(KEPT);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HarnessError, MachineState, Outcome, Processor};

    /// @brief A processor that skips every instruction, except that `cld` sets
    /// CF.
    struct Skipping {
        /// @brief Its name.
        name: &'static str,
        /// @brief Whether `adc` changes RAX if CF is set.
        wrong: bool,
    }

    impl Processor for Skipping {
        fn name(&self) -> &'static str {
            self.name
        }

        fn model(&self) -> String {
            String::new()
        }

        fn step(&mut self, before: &MachineState) -> Result<Outcome, HarnessError> {
            let mut after = before.clone();
            let code = before.memory.read(before.cpu.rip, LONGEST).unwrap();
            let (instruction, operation) = decode(&code, before.cpu.rip).unwrap();
            after.cpu.rip = instruction.next_ip();
            if operation == "cld" {
                after.cpu.rflags |= 1;
            }
            if self.wrong && operation == "adc" && before.cpu.rflags & 1 != 0 {
                after.cpu.gpr[0] ^= 1;
            }
            Ok(Outcome {
                after,
                end: End::Completed,
            })
        }
    }

    /// @brief Two processors, the second one with an error.
    #[allow(clippy::unnecessary_wraps)]
    fn two() -> Result<Processors, String> {
        let one = |name, wrong| Box::new(Skipping { name, wrong }) as Box<dyn Processor>;
        Ok(vec![one("a", false), one("b", true)])
    }

    #[test]
    fn a_sequence_only_depends_on_the_seed_and_the_index() {
        let generator = Generator::new(7);
        let mut lengths = std::collections::BTreeSet::new();
        let mut jumps = 0;
        for index in 0..500 {
            let case = generator.sequence(index);
            assert_eq!(case, generator.sequence(index));
            assert_ne!(case, generator.sequence(index + 1));
            let found = instructions(&case);
            let size: usize = found.iter().map(|(_, size)| size).sum();
            assert_eq!(size, case.code.len());
            jumps += found
                .iter()
                .filter(|(start, _)| case.code[*start] & 0xf0 == 0x70)
                .count();
            lengths.insert(found.len());
        }
        assert_eq!(lengths, (2..=16).collect());
        assert!(jumps > 100, "{jumps}");
    }

    #[test]
    fn an_error_that_needs_two_instructions_is_found_and_reduced() {
        // cld; nop; adc eax, ebx; nop
        let case: Case = "code fc 90 11 d8 90\nrip 0x10000000\nrcx 0x5"
            .parse()
            .unwrap();
        let mut processors = two().unwrap();
        let Ok(Ending::Different {
            offset,
            length,
            verdict,
        }) = replay(&case, &mut processors)
        else {
            panic!("it is found");
        };
        assert_eq!((offset, length), (2, 2));
        let (small, lines) = smallest(&case, (offset, length), &verdict, &mut processors);
        assert_eq!(small.code, [0xfc, 0x11, 0xd8]);
        assert_eq!(small.cpu.gpr[1], 0);
        assert_eq!(lines[0], "in the instruction at byte 1");
        assert!(lines[1].starts_with("a / b: rax"), "{lines:?}");
    }

    #[test]
    fn the_report_does_not_depend_on_the_threads() {
        let report = |jobs| {
            let plan = Plan {
                first: 0,
                count: 1200,
                seed: 1,
                jobs,
            };
            run(&plan, &two).unwrap()
        };
        let (one, three) = (report(1), report(3));
        assert_eq!(one.counts, three.counts);
        assert_eq!((one.sequences, three.sequences), (1200, 1200));
        assert!(!one.passed() && !one.failures.is_empty());
        let cases = |report: &Report| -> Vec<(u32, Case)> {
            let failures = report.failures.iter();
            failures.map(|f| (f.index, f.case.clone())).collect()
        };
        assert_eq!(cases(&one), cases(&three));
    }

    #[test]
    fn processors_that_cannot_be_created_are_an_error() {
        let plan = Plan {
            first: 0,
            count: 1,
            seed: 1,
            jobs: 1,
        };
        assert_eq!(run(&plan, &|| Err("none".to_owned())).unwrap_err(), "none");
    }
}
