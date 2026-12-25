/*
 * @file mod.rs
 * @brief The `kernel-diff` subcommand: differential test of tailjump-elf
 *        against the running kernel.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Generates small ELF files, asks `tailjump-elf` for its verdict on
//! each, executes each one on the running kernel and fails if the kernel
//! contradicts the crate.

pub mod cases;
mod compare;
pub mod explain;
pub mod limits;
pub mod mutate;
pub mod runner;

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use tailjump_elf::{LoadLimits, SegmentKind, parse};

use cases::{Case, Expected};
use compare::{Class, Verdict, compare, fulfills, verdict};
use explain::{Explanation, Memory, explain};
use mutate::Rng;
use runner::{Measurement, Mode, Runner, WorkDir};

/// @brief Environment variable that must be 1 for the subcommand to run.
pub const GUARD: &str = "TAILJUMP_KERNEL_DIFF";
/// @brief Number of mutants without `--mutants`.
const DEFAULT_MUTANTS: u32 = 4000;
/// @brief Seed without `--seed`.
pub const DEFAULT_SEED: u64 = 20_261_224;
/// @brief Fewest distinct refusal errnos for a run to mean something.
const MINIMUM_ERRNOS: usize = 3;

/// @brief Command line options.
#[derive(Debug, PartialEq, Eq)]
struct Options {
    /// @brief Number of mutants to generate.
    mutants: u32,
    /// @brief Seed of the mutator.
    seed: u64,
    /// @brief Directory that receives the contradicting files.
    keep: Option<PathBuf>,
}

/// @brief Parses the command line.
///
/// @param args Arguments after the name of the subcommand.
///
/// @return The options.
///
/// @retval `Err` An option is unknown, or its value is missing or not a number.
fn options(args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        mutants: DEFAULT_MUTANTS,
        seed: DEFAULT_SEED,
        keep: None,
    };
    let mut args = args.iter();
    while let Some(name) = args.next() {
        let mut value = || args.next().ok_or(format!("{name} needs a value"));
        match name.as_str() {
            "--mutants" => {
                options.mutants = value()?.parse().map_err(|e| format!("--mutants: {e}"))?;
            }
            "--seed" => options.seed = value()?.parse().map_err(|e| format!("--seed: {e}"))?,
            "--keep" => options.keep = Some(PathBuf::from(value()?)),
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(options)
}

/// @brief Checks that the user asked to execute generated files and is not root.
///
/// @param guard Value of the guard variable, if set.
///
/// @param status Contents of `/proc/self/status`.
///
/// @param command Name of the subcommand, for the message.
///
/// @return Nothing if the run may go on.
///
/// @retval `Err` The variable is not 1, a user id is 0 or cannot be read.
pub fn permitted(guard: Option<&str>, status: &str, command: &str) -> Result<(), String> {
    let ids: Vec<&str> = status
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))
        .ok_or("cannot read the user id from /proc/self/status")?
        .split_whitespace()
        .collect();
    if ids.is_empty() || ids.contains(&"0") {
        return Err("refusing to run as uid 0: this executes generated files".into());
    }
    if guard != Some("1") {
        return Err(format!(
            "this subcommand executes generated files on this kernel. Run it in the \
             container: ./dev.sh sh -c '{GUARD}=1 cargo xtask {command}'"
        ));
    }
    Ok(())
}

/// @brief One generated file and what is known about it.
pub struct Subject {
    /// @brief File name inside the case directory.
    pub name: String,
    /// @brief Contents of the file.
    pub data: Vec<u8>,
    /// @brief Outcome predicted by hand, for the hand-written cases.
    pub expected: Option<Expected>,
}

/// @brief Builds the hand-written cases followed by the mutants.
///
/// @param directory Directory in which the files will be.
///
/// @param mutants Number of mutants.
///
/// @param seed Seed of the mutator.
///
/// @param limits Address space of the machine that runs the files.
///
/// @return The files, and the number of hand-written ones at the front.
pub fn subjects(
    directory: &str,
    mutants: u32,
    seed: u64,
    limits: &LoadLimits,
) -> (Vec<Subject>, usize) {
    let mut subjects: Vec<Subject> = cases::hand_written(directory, limits)
        .into_iter()
        .map(
            |Case {
                 name,
                 data,
                 expected,
             }| Subject {
                name: name.to_owned(),
                data,
                expected: Some(expected),
            },
        )
        .collect();
    let written = subjects.len();
    let bases = cases::bases(directory);
    let values = mutate::values(limits);
    let mut rng = Rng::new(seed);
    subjects.extend((0..mutants).map(|index| Subject {
        name: format!("m{index:05}"),
        data: mutate::mutant(&bases, &values, &mut rng),
        expected: None,
    }));
    (subjects, written)
}

/// @brief What the comparison of all files produced.
#[derive(Default)]
struct Report {
    /// @brief Files whose refusal the kernel repeated.
    refusals: usize,
    /// @brief The distinct errnos among them.
    errnos: BTreeSet<i32>,
    /// @brief Files killed while loading, as predicted.
    killed: usize,
    /// @brief Files that load, as predicted.
    loaded: usize,
    /// @brief Files whose outcome depends on the interpreter file.
    interpreter: usize,
    /// @brief Indexes of the files accepted by the crate and killed by the
    /// kernel for a reason that can be named.
    accepted_killed: Vec<(usize, Explanation)>,
    /// @brief Indexes of the contradicting files, with the explanation.
    contradictions: Vec<(usize, String)>,
}

impl Report {
    /// @brief Adds one file to the report.
    ///
    /// @param index Position of the file.
    ///
    /// @param verdict Verdict of the crate.
    ///
    /// @param measured What the kernel did.
    ///
    /// @param expected Prediction written next to a hand-written case.
    ///
    /// @param explanation Why the kernel may kill this file although the crate
    /// accepts it.
    fn add(
        &mut self,
        index: usize,
        verdict: &Verdict,
        measured: Measurement,
        expected: Option<Expected>,
        explanation: Option<Explanation>,
    ) {
        match compare(verdict, measured) {
            Class::Refusal(errno) => {
                self.refusals += 1;
                self.errnos.insert(errno);
            }
            Class::Killed => self.killed += 1,
            Class::Loads => self.loaded += 1,
            Class::Interpreter => self.interpreter += 1,
            Class::AcceptedButKilled => match explanation {
                Some(explanation) => self.accepted_killed.push((index, explanation)),
                None => self.contradictions.push((
                    index,
                    "accepted, killed by the kernel, and no explanation applies".into(),
                )),
            },
            Class::Contradiction(rule) => self.contradictions.push((
                index,
                format!("{rule}: crate {verdict:?}, kernel {measured:?}"),
            )),
        }
        if let Some(expected) = expected.filter(|e| !fulfills(*e, measured)) {
            self.contradictions.push((
                index,
                format!("prediction of the case: expected {expected:?}, kernel {measured:?}"),
            ));
        }
    }

    /// @brief Formats the counts of each class.
    ///
    /// @return One line per class.
    fn tally(&self) -> String {
        let mut counts = vec![
            (self.refusals, "refusal, same errno".to_owned()),
            (self.killed, "killed while loading, both".to_owned()),
            (self.loaded, "loads, both".to_owned()),
            (
                self.interpreter,
                "depends on the interpreter file (not compared)".to_owned(),
            ),
        ];
        counts.extend(Explanation::ALL.map(|wanted| {
            let found = self.accepted_killed.iter().filter(|(_, e)| *e == wanted);
            (
                found.count(),
                format!("accepted, killed by the kernel: {}", wanted.name()),
            )
        }));
        counts.push((self.contradictions.len(), "CONTRADICTIONS".to_owned()));
        let mut text = String::new();
        for (count, label) in counts {
            // Writing to a string cannot fail.
            let _ = writeln!(text, "{count:6}  {label}");
        }
        text
    }

    /// @brief Decides whether the run succeeded.
    ///
    /// @return Nothing if it did.
    ///
    /// @retval `Err` There is a contradiction, or too little was exercised for
    /// the absence of one to mean anything.
    fn result(&self) -> Result<(), String> {
        if !self.contradictions.is_empty() {
            return Err(format!(
                "{} contradictions between tailjump-elf and the kernel",
                self.contradictions.len()
            ));
        }
        if self.errnos.len() < MINIMUM_ERRNOS || self.killed == 0 {
            return Err(format!(
                "vacuous run: {} distinct refusal errnos and {} load failures exercised",
                self.errnos.len(),
                self.killed
            ));
        }
        Ok(())
    }
}

/// @brief Describes the headers of a file that the parser accepts.
///
/// @param data Contents of the file.
///
/// @return The fields that decide how the file is loaded.
pub fn describe(data: &[u8]) -> String {
    let Ok(elf) = parse(data) else {
        return "refused".into();
    };
    let header = elf.header();
    let mut text = format!(
        "size={} e_type={} e_entry={:#x} e_phoff={:#x} e_phnum={}",
        data.len(),
        header.e_type,
        header.e_entry,
        header.e_phoff,
        header.e_phnum
    );
    for s in elf
        .segments()
        .iter()
        .filter(|s| s.kind() == SegmentKind::Load)
    {
        // Writing to a string cannot fail.
        let _ = write!(
            text,
            "\n        PT_LOAD flags={:#x} offset={:#x} vaddr={:#x} filesz={:#x} memsz={:#x} align={:#x}",
            s.p_flags, s.p_offset, s.p_vaddr, s.p_filesz, s.p_memsz, s.p_align
        );
    }
    text
}

/// @brief Copies the contradicting files out of the working directory.
///
/// @param keep Destination directory, created if missing.
///
/// @param subjects All files.
///
/// @param report Result of the comparison.
///
/// @return Nothing.
///
/// @retval `Err` The directory or a file cannot be written.
fn keep_files(keep: &Path, subjects: &[Subject], report: &Report) -> Result<(), String> {
    fs::create_dir_all(keep).map_err(|e| format!("{}: {e}", keep.display()))?;
    for (index, _) in &report.contradictions {
        if let Some(subject) = subjects.get(*index) {
            let path = keep.join(&subject.name);
            fs::write(&path, &subject.data).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    Ok(())
}

/// @brief Runs the differential test.
///
/// @param args Arguments after the name of the subcommand.
///
/// @return Nothing if the kernel never contradicted the crate.
///
/// @retval `Err` Bad arguments, a guard refused, the runner could not be built
/// or could not trace, a contradiction, or a run that exercised too little.
pub fn run(args: &[String]) -> Result<(), String> {
    let options = options(args)?;
    let status = fs::read_to_string("/proc/self/status")
        .map_err(|e| format!("this subcommand needs Linux: /proc/self/status: {e}"))?;
    permitted(std::env::var(GUARD).ok().as_deref(), &status, "kernel-diff")?;
    let release = fs::read_to_string("/proc/sys/kernel/osrelease")
        .map_err(|e| format!("/proc/sys/kernel/osrelease: {e}"))?;
    let limits = limits::detect()?;
    let memory = Memory::detect()?;

    let work = WorkDir::create()?;
    let runner = Runner::build(work.path())?;
    let directory = work
        .path()
        .to_str()
        .ok_or("the temporary directory is not UTF-8")?;
    let (subjects, written) = subjects(directory, options.mutants, options.seed, &limits);
    for subject in &subjects {
        work.write_executable(&subject.name, &subject.data)?;
    }

    // Only the hand-written cases run to the end, for their predictions. A
    // mutant is killed as soon as its exec completes, which is all the
    // comparison needs, so none of its instructions is ever executed.
    let names: Vec<&str> = subjects.iter().map(|s| s.name.as_str()).collect();
    let (hand, mutants) = names.split_at(written);
    let mut measured = runner.run(Mode::Complete, hand)?;
    measured.extend(runner.run(Mode::StopAtExec, mutants)?);

    let mut report = Report::default();
    for (index, (subject, measured)) in subjects.iter().zip(measured).enumerate() {
        let verdict = verdict(&subject.data, &limits);
        let explanation = explain(&subject.data, &limits, &memory);
        report.add(index, &verdict, measured, subject.expected, explanation);
    }

    println!("kernel {}", release.trim());
    println!(
        "task size {:#x}, map window {:#x}, vm.mmap_min_addr {:#x}",
        limits.task_size, limits.map_window, limits.minimum_address
    );
    println!("{memory}");
    if limits.minimum_address == 0 {
        println!("skipped the cases that need a minimum address: vm.mmap_min_addr is 0");
    }
    println!(
        "seed {}, {written} hand-written cases, {} mutants",
        options.seed, options.mutants
    );
    print!("{}", report.tally());
    println!("refusal errnos exercised: {:?}", report.errnos);
    for (index, explanation) in &report.accepted_killed {
        if let Some(subject) = subjects.get(*index) {
            println!(
                "accepted, killed by the kernel ({}): {} {}",
                explanation.name(),
                subject.name,
                describe(&subject.data)
            );
        }
    }
    for (index, explanation) in &report.contradictions {
        if let Some(subject) = subjects.get(*index) {
            println!("CONTRADICTION {} {explanation}", subject.name);
        }
    }
    if let Some(keep) = &options.keep {
        keep_files(keep, &subjects, &report)?;
    }
    report.result()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// @brief Turns words into arguments.
    ///
    /// @param words The words.
    ///
    /// @return Owned copies.
    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|&w| w.to_owned()).collect()
    }

    /// @brief Options are read, and unknown or incomplete ones are errors.
    #[test]
    fn options_are_parsed() {
        let parsed = options(&args(&["--mutants", "5", "--seed", "7", "--keep", "d"]));
        let expected = Options {
            mutants: 5,
            seed: 7,
            keep: Some("d".into()),
        };
        assert_eq!(parsed, Ok(expected));
        assert!(options(&args(&["--seed"])).is_err());
        assert!(options(&args(&["--seed", "x"])).is_err());
        assert!(options(&args(&["--other"])).is_err());
    }

    /// @brief Root and a missing variable are refused.
    #[test]
    fn guards_refuse() {
        let user = "Name:\tx\nUid:\t1000\t1000\t1000\t1000\n";
        assert_eq!(permitted(Some("1"), user, "x"), Ok(()));
        assert!(permitted(None, user, "x").is_err());
        assert!(permitted(Some("yes"), user, "x").is_err());
        assert!(permitted(Some("1"), "Uid:\t1000\t0\t0\t0\n", "x").is_err());
        assert!(permitted(Some("1"), "", "x").is_err());
    }

    /// @brief A run that exercised nothing does not count as a success.
    #[test]
    fn vacuous_run_fails() {
        let mut report = Report {
            errnos: BTreeSet::from([2, 8]),
            killed: 1,
            ..Report::default()
        };
        assert!(report.result().is_err());
        report.errnos.insert(22);
        assert_eq!(report.result(), Ok(()));
        report.killed = 0;
        assert!(report.result().is_err());
    }

    /// @brief A wrong prediction is a failure even when crate and kernel agree.
    #[test]
    fn wrong_prediction_is_reported() {
        let mut report = Report::default();
        let measured = Measurement::Errno(8);
        report.add(
            0,
            &Verdict::Refusal(8),
            measured,
            Some(Expected::Kill),
            None,
        );
        assert_eq!((report.refusals, report.contradictions.len()), (1, 1));
    }

    /// @brief A kill of an accepted file passes only with an explanation.
    #[test]
    fn unexplained_kill_is_a_contradiction() {
        let mut report = Report::default();
        let verdict = Verdict::Accepted { interpreter: false };
        let kill = Measurement::Signal {
            exec: false,
            signal: 11,
        };
        report.add(0, &verdict, kill, None, Some(Explanation::Stack));
        assert_eq!(report.contradictions.len(), 0);
        report.add(1, &verdict, kill, None, None);
        assert_eq!(report.contradictions.len(), 1);
        assert!(
            report
                .tally()
                .contains("1  accepted, killed by the kernel: stack")
        );
    }

    /// @brief The same seed gives the same files.
    #[test]
    fn same_seed_same_files() {
        let bytes = |seed| -> Vec<Vec<u8>> {
            subjects("/tmp/d", 200, seed, &LoadLimits::default())
                .0
                .into_iter()
                .map(|s| s.data)
                .collect()
        };
        assert_eq!(bytes(1), bytes(1));
        assert_ne!(bytes(1), bytes(2));
    }
}
