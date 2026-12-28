/*
 * @file campaign.rs
 * @brief Runs many cases on every processor and counts what happens.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Runs many cases on every processor and counts what happens.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use iced_x86::Code;

use crate::compare::{Difference, Line, changed_by_fault, differences, without_undefined};
use crate::explain::{Disagreement, Explanation, explain};
use crate::operation::{REFUSED, forms};
use crate::{Case, End, Generator, MachineState, Outcome, Processor, Subject, Vendor, reduce};

/// @brief The processors of one thread.
pub type Processors = Vec<Box<dyn Processor>>;

/// @brief What to run.
#[derive(Debug, Clone)]
pub struct Plan {
    /// @brief Names of the operations.
    pub operations: Vec<&'static str>,
    /// @brief Number of the first case of each one.
    pub first: u32,
    /// @brief How many cases of each one.
    pub cases: u32,
    /// @brief How many cases every encoding needs in which both processors gave
    /// an answer. An operation goes on after its cases until all of its encodings
    /// have them. With 0 it stops there.
    pub least: u32,
    /// @brief The seed.
    pub seed: u64,
    /// @brief How many threads. Each one has its own processors.
    pub jobs: usize,
}

/// @brief The result of one case, from the best to the worst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    /// @brief All the outcomes are equal.
    Agreed,
    /// @brief They are equal in everything that is defined.
    Masked,
    /// @brief The rest is in the list of explanations.
    Explained,
    /// @brief One of the two does not support the instruction.
    Unsupported,
    /// @brief There is a difference that nothing explains.
    Failed,
}

/// @brief Two processors that differ without an explanation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// @brief Their names. The second one is [`UNCHANGED`] if the first one
    /// changed something although the instruction failed.
    pub between: (&'static str, &'static str),
    /// @brief The differences that are not masked.
    pub differences: Vec<Difference>,
    /// @brief The same in words, one line each.
    pub lines: Vec<String>,
}

/// @brief The names of two processors.
pub type Pair = (&'static str, &'static str);

/// @brief What the comparison of two processors found about one case.
#[derive(Debug, Clone)]
pub struct Comparison {
    /// @brief The two. The second one is [`UNCHANGED`] if there is only one.
    pub between: Pair,
    /// @brief The result.
    pub status: Status,
    /// @brief The explanations that were needed.
    pub explanations: Vec<&'static Explanation>,
}

/// @brief What was found about one case.
#[derive(Debug)]
pub struct Verdict {
    /// @brief The comparison of every processor with every other one.
    pub comparisons: Vec<Comparison>,
    /// @brief The encoding, if a processor does not support it.
    pub unsupported: Option<String>,
    /// @brief What is not explained.
    pub problems: Vec<Problem>,
    /// @brief The encoding, unless it is not under test or is too long for a
    /// processor, which says nothing about it.
    code: Option<Code>,
    /// @brief The vendor of the processor of the machine, if it takes part.
    vendor: Option<Vendor>,
}

/// @brief Name of what an instruction that failed is compared with: the state
/// before it.
pub const UNCHANGED: &str = "unchanged";

/// @brief Compares every outcome of a case with every other one.
///
/// @param code The bytes of the instruction.
///
/// @param before The state before it.
///
/// @param outcomes The answers, with the name of each processor.
///
/// @param vendor The vendor of the processor of the machine, if it takes part.
///
/// @return The verdict.
#[must_use]
pub fn judge(
    code: &[u8],
    before: &MachineState,
    outcomes: &[(&'static str, Outcome)],
    vendor: Option<Vendor>,
) -> Verdict {
    let mut verdict = Verdict {
        comparisons: Vec::new(),
        unsupported: None,
        problems: Vec::new(),
        code: None,
        vendor,
    };
    let subject = Subject::new(code, before);
    verdict.code = subject.as_ref().and_then(Subject::code);
    if subject.is_none() {
        // Without knowing the instruction, nothing can be masked.
        verdict.problems.push(Problem {
            between: ("case", "decoder"),
            differences: Vec::new(),
            lines: vec!["the instruction is not under test".to_owned()],
        });
    }
    let refused = |outcome: &Outcome| outcome.end == End::Unsupported;
    if outcomes.iter().any(|(_, outcome)| refused(outcome)) {
        verdict.unsupported = subject.as_ref().map(Subject::form);
    }
    // Whether each one left the state alone if the instruction failed.
    let mut alone = Vec::new();
    for (name, outcome) in outcomes {
        let unchanged = Outcome {
            after: before.clone(),
            end: outcome.end,
        };
        let found = changed_by_fault(before, outcome);
        let sides = [(*name, outcome), (UNCHANGED, &unchanged)];
        alone.push(verdict.compare(subject.as_ref(), sides, &found));
    }
    for (index, (name, outcome)) in outcomes.iter().enumerate() {
        for (offset, (other_name, other)) in outcomes[index + 1..].iter().enumerate() {
            let sides = [(*name, outcome), (*other_name, other)];
            let mut comparison = if refused(outcome) || refused(other) {
                Comparison {
                    between: (name, other_name),
                    status: Status::Unsupported,
                    explanations: Vec::new(),
                }
            } else {
                verdict.compare(subject.as_ref(), sides, &differences(outcome, other))
            };
            for one in [&alone[index], &alone[index + 1 + offset]] {
                comparison.status = comparison.status.max(one.status);
                comparison.explanations.extend(&one.explanations);
            }
            verdict.comparisons.push(comparison);
        }
    }
    if let [(_, outcome)] = outcomes {
        if refused(outcome) {
            alone[0].status = alone[0].status.max(Status::Unsupported);
        }
        verdict.comparisons = alone;
    }
    verdict
}

impl Verdict {
    /// @brief Compares two answers.
    ///
    /// @param subject The instruction, or `None` if it is not under test.
    ///
    /// @param sides Name and answer of each processor.
    ///
    /// @param found The differences, with nothing masked.
    ///
    /// @return The result. What is not explained is added to the problems.
    fn compare(
        &mut self,
        subject: Option<&Subject<'_>>,
        sides: [(&'static str, &Outcome); 2],
        found: &[Difference],
    ) -> Comparison {
        let [a, b] = sides;
        let mut comparison = Comparison {
            between: (a.0, b.0),
            status: Status::Agreed,
            explanations: Vec::new(),
        };
        let Some(subject) = subject else {
            comparison.status = Status::Failed;
            return comparison;
        };
        if found.is_empty() {
            return comparison;
        }
        let left = without_undefined(subject, a.1.end, found);
        if left.is_empty() {
            comparison.status = Status::Masked;
            return comparison;
        }
        let seen_from = |outcome, other| Disagreement {
            subject,
            outcome,
            other,
            differences: &left,
        };
        let seen = [(a.0, seen_from(a.1, b.1)), (b.0, seen_from(b.1, a.1))];
        if let Some(entry) = explain(self.vendor, &seen) {
            comparison.explanations.push(entry);
            comparison.status = Status::Explained;
            return comparison;
        }
        let line = |difference: &Difference| Line {
            difference: *difference,
            before: subject.before,
            a: a.1,
            b: b.1,
        };
        self.problems.push(Problem {
            between: comparison.between,
            lines: left.iter().map(|d| line(d).to_string()).collect(),
            differences: left,
        });
        comparison.status = Status::Failed;
        comparison
    }

    /// @brief The explanations that were needed, for any two processors.
    ///
    /// @return The entries. One can be there more than once.
    pub fn explanations(&self) -> impl Iterator<Item = &'static Explanation> {
        self.comparisons
            .iter()
            .flat_map(|c| c.explanations.iter().copied())
    }

    /// @brief Writes the problems.
    ///
    /// @return One line for each difference that nothing explains.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let problems = self.problems.iter();
        problems
            .flat_map(|problem| {
                let (a, b) = problem.between;
                let lines = problem.lines.iter();
                lines.map(move |line| format!("{a} / {b}: {line}"))
            })
            .collect()
    }

    /// @brief What the problems look like, without the values. Two cases with
    /// the same signature fail in the same way.
    ///
    /// @return The processors and the kinds of differences.
    pub(crate) fn signature(
        &self,
    ) -> Vec<(
        &'static str,
        &'static str,
        Vec<std::mem::Discriminant<Difference>>,
    )> {
        let problems = self.problems.iter();
        problems
            .map(|problem| {
                let mut kinds: Vec<_> = problem
                    .differences
                    .iter()
                    .map(std::mem::discriminant)
                    .collect();
                kinds.dedup();
                (problem.between.0, problem.between.1, kinds)
            })
            .collect()
    }
}

/// @brief The lines without the numbers, to notice a failure that is not like the
/// others.
///
/// @param lines The lines of a failure.
///
/// @return The words, with equal lines in a row only once.
pub(crate) fn shape(lines: &[String]) -> Vec<String> {
    let words = |line: &String| {
        let words = line.split(' ').filter(|word| !word.starts_with("0x"));
        words.collect::<Vec<_>>().join(" ")
    };
    let mut lines: Vec<String> = lines.iter().map(words).collect();
    lines.dedup();
    lines
}

/// @brief The counts of one operation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Counts {
    /// @brief Cases executed.
    pub cases: u64,
    /// @brief Those in which all the outcomes were equal.
    pub agreed: u64,
    /// @brief Those that only differ in something undefined.
    pub masked: u64,
    /// @brief Those that needed an explanation.
    pub explained: u64,
    /// @brief Those that one of the two does not support.
    pub unsupported: u64,
    /// @brief Those with a difference that nothing explains.
    pub failed: u64,
    /// @brief Those that could not be executed.
    pub errors: u64,
}

impl Counts {
    /// @brief Counts one more case.
    ///
    /// @param status Its result.
    pub(crate) const fn count(&mut self, status: Status) {
        self.cases += 1;
        *match status {
            Status::Agreed => &mut self.agreed,
            Status::Masked => &mut self.masked,
            Status::Explained => &mut self.explained,
            Status::Unsupported => &mut self.unsupported,
            Status::Failed => &mut self.failed,
        } += 1;
    }

    /// @brief Adds the counts of another part.
    ///
    /// @param other The other counts.
    fn add(&mut self, other: &Self) {
        self.cases += other.cases;
        self.agreed += other.agreed;
        self.masked += other.masked;
        self.explained += other.explained;
        self.unsupported += other.unsupported;
        self.failed += other.failed;
        self.errors += other.errors;
    }
}

/// @brief A case that failed, made as small as possible.
#[derive(Debug, Clone)]
pub struct Failure {
    /// @brief The operation.
    pub operation: &'static str,
    /// @brief Number of the case.
    pub index: u32,
    /// @brief The case after reducing it.
    pub case: Case,
    /// @brief What is different, one line each.
    pub lines: Vec<String>,
}

/// @brief How many failures of each operation are reduced and kept.
pub(crate) const KEPT: usize = 10;
/// @brief How many of them can look the same. A machine where the tests run may
/// not be at hand, so one report has to show everything that happens.
pub(crate) const ALIKE: usize = 2;

/// @brief The result of a campaign.
#[derive(Debug, Default)]
pub struct Report {
    /// @brief The counts of each operation, for every two processors.
    pub counts: BTreeMap<Pair, BTreeMap<&'static str, Counts>>,
    /// @brief How many times each explanation was needed.
    pub explanations: BTreeMap<(Pair, &'static str), u64>,
    /// @brief How many cases of each encoding were not supported.
    pub unsupported: BTreeMap<String, u64>,
    /// @brief How many cases of each encoding both processors answered, for every
    /// two of them. One that a processor never answers has a zero.
    pub answered: BTreeMap<Pair, BTreeMap<Code, u64>>,
    /// @brief The first failures of each operation.
    pub failures: Vec<Failure>,
    /// @brief How many cases were executed. In a sequence each step is one.
    pub executed: u64,
    /// @brief How many sequences there were.
    pub sequences: u64,
    /// @brief How many of them were executed to the end.
    pub whole: u64,
    /// @brief The time that each processor needed, added over the threads.
    pub busy: BTreeMap<&'static str, Duration>,
}

/// @brief Runs a campaign.
///
/// @param plan What to run.
///
/// @param create Creates the processors of a thread. It is called in the thread
/// that uses them, once for each one.
///
/// @return The report. It does not depend on the number of threads, except for
/// the times.
///
/// @retval `Err` The processors could not be created.
pub fn run(
    plan: &Plan,
    create: &(dyn Fn() -> Result<Processors, String> + Sync),
) -> Result<Report, String> {
    let next = AtomicUsize::new(0);
    let report = Mutex::new(Report::default());
    let worker = || -> Result<(), String> {
        let mut processors = create()?;
        while let Some(operation) = plan.operations.get(next.fetch_add(1, Ordering::Relaxed)) {
            let part = one_operation(plan, operation, &mut processors);
            let mut report = report.lock().map_err(|_| "a thread panicked")?;
            report.merge(part);
        }
        Ok(())
    };
    std::thread::scope(|scope| {
        let threads: Vec<_> = (0..plan.jobs.max(1)).map(|_| scope.spawn(worker)).collect();
        threads
            .into_iter()
            .try_for_each(|thread| thread.join().map_err(|_| "a thread panicked".to_owned())?)
    })?;
    let mut report = report.into_inner().map_err(|_| "a thread panicked")?;
    report
        .failures
        .sort_by_key(|failure| (failure.operation, failure.index));
    Ok(report)
}

/// @brief Executes a state on every processor.
///
/// @param before The state.
///
/// @param processors The processors.
///
/// @param follows Whether it is the next step of a sequence.
///
/// @param\[out\] busy Receives the time that each one needed.
///
/// @return The answers.
///
/// @retval `Err` The message of a processor that failed.
pub(crate) fn execute(
    before: &MachineState,
    processors: &mut Processors,
    follows: bool,
    busy: &mut BTreeMap<&'static str, Duration>,
) -> Result<Vec<(&'static str, Outcome)>, String> {
    let steps = processors.iter_mut().map(|processor| {
        let start = Instant::now();
        let outcome = if follows {
            processor.follow(before)
        } else {
            processor.step(before)
        };
        *busy.entry(processor.name()).or_default() += start.elapsed();
        let outcome = outcome.map_err(|error| format!("{}: {error}", processor.name()))?;
        Ok((processor.name(), outcome))
    });
    steps.collect()
}

/// @brief Runs the cases of one operation.
///
/// @param plan What to run.
///
/// @param operation The operation.
///
/// @param processors The processors of this thread.
///
/// @return The report about them.
fn one_operation(plan: &Plan, operation: &'static str, processors: &mut Processors) -> Report {
    let generator = Generator::new(plan.seed);
    let mut report = Report::default();
    let mut shapes: Vec<Vec<String>> = Vec::new();
    let of_each = u64::from(plan.least);
    let codes = forms(operation);
    for index in plan.first..plan.first.saturating_add(most(plan, codes.len())) {
        let done = index - plan.first;
        if done >= plan.cases
            && done.is_multiple_of(ROUND)
            && report.lacking(codes, of_each).is_empty()
        {
            break;
        }
        let Some(case) = generator.case(operation, index) else {
            break;
        };
        report.executed += 1;
        let before = case.machine();
        let outcomes = match execute(&before, processors, false, &mut report.busy) {
            Ok(outcomes) => outcomes,
            Err(message) => {
                report.add_error(operation, processors);
                report.keep(operation, index, &case, vec![message]);
                continue;
            }
        };
        let verdict = judge(&case.code, &before, &outcomes, vendor(processors));
        report.add(operation, &verdict);
        if verdict.problems.is_empty() {
            continue;
        }
        let shape = shape(&verdict.lines());
        let alike = shapes.iter().filter(|other| **other == shape).count();
        if alike < ALIKE && report.failures.len() < KEPT {
            shapes.push(shape);
            let (case, lines) = smallest(&case, &verdict, processors);
            report.keep(operation, index, &case, lines);
        }
    }
    report
}

/// @brief After how many cases an operation looks again at what its encodings lack.
const ROUND: u32 = 256;

/// @brief The most cases that an operation can have.
///
/// @param plan What to run.
///
/// @param codes How many encodings it has.
///
/// @return The cases of the plan, or four times what its encodings need. They
/// take turns, but the bytes of a case can turn out to be another one.
fn most(plan: &Plan, codes: usize) -> u32 {
    let needed = u32::try_from(codes).unwrap_or(u32::MAX);
    let needed = needed.saturating_mul(plan.least).saturating_mul(4);
    plan.cases.max(needed)
}

/// @brief An encoding that has too few cases with an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lacking {
    /// @brief The two processors.
    pub between: Pair,
    /// @brief The encoding.
    pub code: Code,
    /// @brief The cases that it has.
    pub cases: u64,
}

impl fmt::Display for Lacking {
    /// @brief Writes it as the manuals do.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (one, other) = self.between;
        write!(f, "{one} / {other}: {}: {}", name(self.code), self.cases)
    }
}

/// @brief Writes an encoding as the manuals do.
///
/// @param code The encoding.
///
/// @return The instruction and its bytes.
fn name(code: Code) -> String {
    let info = code.op_code();
    format!("{} ({})", info.instruction_string(), info.op_code_string())
}

/// @brief The vendor of the processor of the machine.
///
/// @param processors The processors.
///
/// @return The vendor, or `None` if it takes no part or is not known.
pub(crate) fn vendor(processors: &Processors) -> Option<Vendor> {
    processors.iter().find_map(|processor| processor.vendor())
}

/// @brief Lists every two processors.
///
/// @param processors The processors.
///
/// @return The pairs, in the order of [`judge`].
fn pairs(processors: &Processors) -> Vec<Pair> {
    let names: Vec<_> = processors
        .iter()
        .map(|processor| processor.name())
        .collect();
    if let [name] = names[..] {
        return vec![(name, UNCHANGED)];
    }
    let from = |(index, name): (usize, &&'static str)| {
        let name = *name;
        let others = names[index + 1..].iter();
        others.map(move |other| (name, *other)).collect::<Vec<_>>()
    };
    names.iter().enumerate().flat_map(from).collect()
}

/// @brief Reduces a case that failed.
///
/// @param case The case.
///
/// @param verdict What was found about it.
///
/// @param processors The processors.
///
/// @return The smallest case that fails in the same way, and the differences.
fn smallest(case: &Case, verdict: &Verdict, processors: &mut Processors) -> (Case, Vec<String>) {
    let signature = verdict.signature();
    let mut again = |case: &Case| {
        let before = case.machine();
        let outcomes = execute(&before, processors, false, &mut BTreeMap::new()).ok()?;
        Some(judge(&case.code, &before, &outcomes, vendor(processors)))
    };
    let small = reduce(case, |case| {
        again(case).is_some_and(|verdict| verdict.signature() == signature)
    });
    let lines = again(&small).map_or_else(Vec::new, |verdict| verdict.lines());
    (small, lines)
}

/// @brief Executes one case on every processor and compares them.
///
/// @param case The case.
///
/// @param processors The processors.
///
/// @return The verdict.
///
/// @retval `Err` A processor failed.
pub fn replay(case: &Case, processors: &mut Processors) -> Result<Verdict, String> {
    let before = case.machine();
    let outcomes = execute(&before, processors, false, &mut BTreeMap::new())?;
    Ok(judge(&case.code, &before, &outcomes, vendor(processors)))
}

impl Report {
    /// @brief Adds the report about other operations.
    ///
    /// @param other The other report.
    pub(crate) fn merge(&mut self, other: Self) {
        for (pair, counts) in other.counts {
            for (operation, counts) in counts {
                self.of(pair, operation).add(&counts);
            }
        }
        for (id, count) in other.explanations {
            *self.explanations.entry(id).or_default() += count;
        }
        for (form, count) in other.unsupported {
            *self.unsupported.entry(form).or_default() += count;
        }
        for (pair, codes) in other.answered {
            let answered = self.answered.entry(pair).or_default();
            for (code, count) in codes {
                *answered.entry(code).or_default() += count;
            }
        }
        self.executed += other.executed;
        self.sequences += other.sequences;
        self.whole += other.whole;
        for (name, time) in other.busy {
            *self.busy.entry(name).or_default() += time;
        }
        self.failures.extend(other.failures);
    }

    /// @brief The counts of an operation.
    ///
    /// @param pair The two processors.
    ///
    /// @param operation The operation.
    ///
    /// @return The counts, zeros the first time.
    fn of(&mut self, pair: Pair, operation: &'static str) -> &mut Counts {
        let counts = self.counts.entry(pair).or_default();
        counts.entry(operation).or_default()
    }

    /// @brief Adds what was found about a case.
    ///
    /// @param operation The operation.
    ///
    /// @param verdict The verdict.
    pub(crate) fn add(&mut self, operation: &'static str, verdict: &Verdict) {
        for comparison in &verdict.comparisons {
            let pair = comparison.between;
            self.of(pair, operation).count(comparison.status);
            if let Some(code) = verdict.code {
                let answered = self.answered.entry(pair).or_default();
                let answers = comparison.status != Status::Unsupported;
                *answered.entry(code).or_default() += u64::from(answers);
            }
            for entry in &comparison.explanations {
                *self.explanations.entry((pair, entry.id)).or_default() += 1;
            }
        }
        if let Some(form) = &verdict.unsupported {
            *self.unsupported.entry(form.clone()).or_default() += 1;
        }
    }

    /// @brief Adds a case that could not be executed.
    ///
    /// @param operation The operation.
    ///
    /// @param processors The processors.
    pub(crate) fn add_error(&mut self, operation: &'static str, processors: &Processors) {
        for pair in pairs(processors) {
            let counts = self.of(pair, operation);
            counts.cases += 1;
            counts.errors += 1;
        }
    }

    /// @brief Keeps a failure, unless there are enough.
    ///
    /// @param operation The operation.
    ///
    /// @param index Number of the case.
    ///
    /// @param case The case.
    ///
    /// @param lines What is wrong.
    fn keep(&mut self, operation: &'static str, index: u32, case: &Case, lines: Vec<String>) {
        if self.failures.len() < KEPT {
            self.failures.push(Failure {
                operation,
                index,
                case: case.clone(),
                lines,
            });
        }
    }

    /// @brief Adds up all the operations.
    ///
    /// @param pair The two processors.
    ///
    /// @return The totals.
    #[must_use]
    pub fn total(&self, pair: Pair) -> Counts {
        let mut total = Counts::default();
        for counts in self
            .counts
            .get(&pair)
            .into_iter()
            .flat_map(BTreeMap::values)
        {
            total.add(counts);
        }
        total
    }

    /// @brief Lists the encodings that have too few cases with an answer.
    ///
    /// @param codes The encodings.
    ///
    /// @param least How many each one needs.
    ///
    /// @return Those that have fewer with some two processors, without what is
    /// known to be refused.
    fn lacking(&self, codes: &[Code], least: u64) -> Vec<Lacking> {
        let mut lacking = Vec::new();
        for (pair, answered) in &self.answered {
            for code in codes {
                let cases = answered.get(code).copied().unwrap_or_default();
                if cases < least && !REFUSED.contains(code) {
                    lacking.push(Lacking {
                        between: *pair,
                        code: *code,
                        cases,
                    });
                }
            }
        }
        lacking
    }

    /// @brief Lists the encodings of a plan that have too few cases.
    ///
    /// @param plan What was run.
    ///
    /// @return The encodings, for every two processors. It is empty if all of
    /// them have what the plan asks for.
    #[must_use]
    pub fn short_of(&self, plan: &Plan) -> Vec<Lacking> {
        let operations = plan.operations.iter();
        let codes: Vec<Code> = operations.flat_map(|name| forms(name)).copied().collect();
        self.lacking(&codes, u64::from(plan.least))
    }

    /// @brief Finds the encoding with the fewest cases for two processors.
    ///
    /// @param pair The two processors.
    ///
    /// @return How many encodings there are, and the fewest cases, with the name
    /// of the encoding that has them. What is known to be refused is not in them.
    /// `None` if there is none.
    #[must_use]
    pub fn fewest(&self, pair: Pair) -> Option<(usize, u64, String)> {
        let answered = self.answered.get(&pair)?.iter();
        let mut known: Vec<_> = answered
            .filter(|(code, _)| !REFUSED.contains(code))
            .collect();
        known.sort_by_key(|(_, count)| **count);
        let (code, least) = known.first()?;
        Some((known.len(), **least, name(**code)))
    }

    /// @brief Tells whether every case was executed and none failed.
    ///
    /// @return Whether the campaign is a success.
    #[must_use]
    pub fn passed(&self) -> bool {
        self.executed > 0
            && self.counts.keys().all(|pair| {
                let total = self.total(*pair);
                total.cases == self.executed && total.failed == 0 && total.errors == 0
            })
    }
}

impl fmt::Display for Report {
    /// @brief Writes a table for every two processors, the explanations that
    /// were needed, what is not supported, the speed of each processor and the
    /// failures.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.sequences > 0 {
            writeln!(
                f,
                "{} sequences, {} steps, {} sequences executed to the end\n",
                self.sequences, self.executed, self.whole
            )?;
        }
        for (pair, counts) in &self.counts {
            writeln!(f, "== {} / {}\n", pair.0, pair.1)?;
            writeln!(
                f,
                "{:<9} {:>8} {:>8} {:>8} {:>9} {:>11} {:>8} {:>8}",
                "operation",
                "cases",
                "agree",
                "masked",
                "explained",
                "unsupported",
                "failed",
                "errors"
            )?;
            let total = self.total(*pair);
            for (name, row) in counts.iter().chain([(&"total", &total)]) {
                writeln!(
                    f,
                    "{name:<9} {:>8} {:>8} {:>8} {:>9} {:>11} {:>8} {:>8}",
                    row.cases,
                    row.agreed,
                    row.masked,
                    row.explained,
                    row.unsupported,
                    row.failed,
                    row.errors
                )?;
            }
            writeln!(f)?;
            for ((of, id), count) in &self.explanations {
                if of == pair {
                    writeln!(f, "explained by {id}: {count}")?;
                }
            }
            if let Some((codes, least, name)) = self.fewest(*pair) {
                writeln!(
                    f,
                    "{codes} encodings; the one with the fewest answers has {least}: {name}"
                )?;
            }
            writeln!(f)?;
        }
        for (form, count) in &self.unsupported {
            writeln!(f, "not supported: {form}: {count}")?;
        }
        for (name, time) in &self.busy {
            let seconds = time.as_secs_f64();
            #[expect(clippy::cast_precision_loss, reason = "a speed for people to read")]
            let speed = self.executed as f64 / seconds.max(f64::EPSILON);
            writeln!(
                f,
                "{name}: {speed:.0} cases per second, {seconds:.1} s in total"
            )?;
        }
        for failure in &self.failures {
            writeln!(f, "\nFAILED {} case {}", failure.operation, failure.index)?;
            for line in &failure.lines {
                writeln!(f, "# {line}")?;
            }
            write!(f, "{}", failure.case)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HarnessError;

    /// @brief A processor that does nothing, or almost.
    struct Idle {
        /// @brief Its name.
        name: &'static str,
        /// @brief What it adds to RAX when RBX is not zero.
        error: u64,
    }

    impl Processor for Idle {
        fn name(&self) -> &'static str {
            self.name
        }

        fn model(&self) -> String {
            String::new()
        }

        fn step(&mut self, before: &MachineState) -> Result<Outcome, HarnessError> {
            let mut after = before.clone();
            if before.cpu.gpr[3] == u64::MAX {
                return Err(HarnessError("broken".to_owned()));
            }
            if before.cpu.gpr[3] != 0 {
                after.cpu.gpr[0] = after.cpu.gpr[0].wrapping_add(self.error);
            }
            Ok(Outcome {
                after,
                end: End::Completed,
            })
        }
    }

    /// @brief Two processors, the second one with an error.
    #[allow(clippy::unnecessary_wraps)]
    fn two(error: u64) -> Result<Processors, String> {
        let idle = |name, error| Box::new(Idle { name, error }) as Box<dyn Processor>;
        Ok(vec![idle("a", 0), idle("b", error)])
    }

    /// @brief A small plan.
    fn plan(jobs: usize) -> Plan {
        Plan {
            operations: vec!["add", "nop"],
            first: 0,
            cases: 200,
            least: 0,
            seed: 1,
            jobs,
        }
    }

    #[test]
    fn an_operation_goes_on_until_each_encoding_has_enough() {
        let pair = ("a", "b");
        let plan = Plan {
            cases: 10,
            least: 30,
            ..plan(2)
        };
        let report = run(&plan, &|| two(0)).unwrap();
        assert_eq!(report.short_of(&plan), []);
        let (codes, least, _) = report.fewest(pair).unwrap();
        assert_eq!(codes, forms("add").len() + forms("nop").len());
        assert!(least >= 30, "{least}");
        // Without it there are only the cases of the plan.
        let few = run(
            &Plan {
                least: 0,
                ..plan.clone()
            },
            &|| two(0),
        )
        .unwrap();
        assert_eq!(few.total(pair).cases, 20);
        let lacking = few.short_of(&plan);
        let text = lacking[0].to_string();
        assert!(text.starts_with("a / b: ") && text.contains(" ("), "{text}");
    }

    #[test]
    fn an_encoding_that_is_known_to_be_refused_is_not_lacking() {
        let mut report = Report::default();
        assert_eq!(report.fewest(("a", "b")), None);
        let codes = forms("loop");
        assert!(REFUSED.iter().all(|code| codes.contains(code)));
        let answered = report.answered.entry(("a", "b")).or_default();
        answered.extend(codes.iter().map(|code| (*code, 0)));
        assert_eq!(report.lacking(codes, 5).len(), codes.len() - REFUSED.len());
        let (known, least, _) = report.fewest(("a", "b")).unwrap();
        assert_eq!((known, least), (codes.len() - REFUSED.len(), 0));
    }

    #[test]
    fn a_wrong_processor_fails_and_the_case_is_reduced() {
        let report = run(&plan(2), &|| two(1)).unwrap();
        assert!(!report.passed());
        let total = report.total(("a", "b"));
        assert_eq!(total.cases, 400);
        assert_eq!(
            total.cases,
            total.agreed
                + total.masked
                + total.explained
                + total.unsupported
                + total.failed
                + total.errors
        );
        assert!(total.failed > 0 && total.agreed > 0 && total.errors > 0);
        let failure = report
            .failures
            .iter()
            .find(|failure| failure.lines[0].starts_with("a / b: rax: before 0x0; 0x0; 0x1"))
            .expect("a reduced failure");
        assert_eq!(failure.case.fill, 0);
        assert_eq!(failure.case.patches, []);
        let text = report.to_string();
        assert!(text.contains("FAILED add case "), "{text}");
        let lines = |bug| {
            replay(&failure.case, &mut two(bug).unwrap())
                .unwrap()
                .lines()
        };
        assert_eq!(lines(1), failure.lines);
        assert_eq!(lines(0), [""; 0]);
    }

    #[test]
    fn the_result_does_not_depend_on_the_threads() {
        let counts = |jobs| run(&plan(jobs), &|| two(1)).unwrap().counts;
        assert_eq!(counts(1), counts(3));
    }

    #[test]
    fn processors_that_cannot_be_created_are_an_error() {
        let result = run(&plan(1), &|| Err("none".to_owned()));
        assert_eq!(result.unwrap_err(), "none");
    }

    #[test]
    fn an_instruction_that_is_not_under_test_is_a_failure() {
        // emms
        let case: Case = "code 0f 77".parse().unwrap();
        let lines = replay(&case, &mut two(0).unwrap()).unwrap().lines();
        assert_eq!(lines, ["case / decoder: the instruction is not under test"]);
    }
}
