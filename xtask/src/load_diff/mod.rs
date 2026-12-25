/*
 * @file mod.rs
 * @brief The `load-diff` subcommand: differential test of the loader of
 *        tailjump-linux against the running kernel.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Executes files up to the end of their exec, loads the same files with
//! `tailjump-linux`, and fails if one byte of the image is different.
//!
//! It uses the runner and the generator of `kernel-diff`. No instruction of any
//! file is executed.

mod cases;
mod compare;
mod placement;
mod process;

use std::fs;
use std::path::{Path, PathBuf};

use tailjump_core::mem::{PageRange, Paging};
use tailjump_elf::{LoadLimits, parse};
use tailjump_linux::binfmt::Layout;

use crate::kernel_diff::explain::{Explanation, Memory, explain};
use crate::kernel_diff::mutate::{Rng, mutant, values};
use crate::kernel_diff::runner::{Measurement, Runner, WorkDir};
use crate::kernel_diff::{DEFAULT_SEED, GUARD, describe, limits, permitted, subjects};
use compare::{Findings, compare, compare_copy, emulate};
use placement::Policy;
use process::Process;

/// @brief Number of mutants without `--mutants`: half from the files of
/// `kernel-diff` and half from those of this module.
const DEFAULT_MUTANTS: u32 = 4000;
/// @brief Fewest generated files that have to load for a run to mean something,
/// as a percentage of the mutants.
const LEAST_LOADED: usize = 25;
/// @brief Size of the stack when the program is mapped: 128 KiB and the page of
/// the arguments (`setup_arg_pages`, `fs/exec.c`, v6.18).
const STACK_SIZE: u64 = 0x2_1000;
/// @brief Number of `SIGSEGV`.
const SIGSEGV: i32 = 11;

/// @brief Command line options.
#[derive(Debug, PartialEq, Eq)]
struct Options {
    /// @brief Number of mutants to generate.
    mutants: u32,
    /// @brief Seed of the mutator.
    seed: u64,
    /// @brief Directory of real programs.
    programs: Option<PathBuf>,
    /// @brief Directory that receives the files that differ.
    keep: Option<PathBuf>,
    /// @brief Whether a run in which the kernel randomized the addresses is a
    /// failure.
    exact: bool,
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
        programs: None,
        keep: None,
        exact: false,
    };
    let mut args = args.iter();
    while let Some(name) = args.next() {
        let mut value = || args.next().ok_or(format!("{name} needs a value"));
        match name.as_str() {
            "--mutants" => {
                options.mutants = value()?.parse().map_err(|e| format!("--mutants: {e}"))?;
            }
            "--seed" => options.seed = value()?.parse().map_err(|e| format!("--seed: {e}"))?,
            "--programs" => options.programs = Some(PathBuf::from(value()?)),
            "--keep" => options.keep = Some(PathBuf::from(value()?)),
            "--exact" => options.exact = true,
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(options)
}

/// @brief A file to load.
struct Subject {
    /// @brief Name in the working directory.
    name: String,
    /// @brief Contents.
    data: Vec<u8>,
    /// @brief Position of the file of which this is a copy without section
    /// table.
    original: Option<usize>,
}

/// @brief Adds a file, and two copies of it with the section table destroyed.
///
/// @param subjects Receives the three.
///
/// @param name Name of the file.
///
/// @param data Its contents.
fn add_with_copies(subjects: &mut Vec<Subject>, name: &str, data: Vec<u8>) {
    let original = subjects.len();
    let copies = [("zeros", 0), ("garbage", 0xff)].map(|(kind, value)| Subject {
        name: format!("{name}.{kind}"),
        data: cases::without_sections(&data, value),
        original: Some(original),
    });
    subjects.push(Subject {
        name: name.to_owned(),
        data,
        original: None,
    });
    subjects.extend(copies);
}

/// @brief Generates the hand-written files of both subcommands and the mutants.
///
/// @param directory Directory in which the files will be.
///
/// @param options Number of mutants and seed.
///
/// @param limits Address space of the machine.
///
/// @return The files.
fn generated(directory: &str, options: &Options, limits: &LoadLimits) -> Vec<Subject> {
    let mut files = Vec::new();
    let half = options.mutants / 2;
    let (parser_files, _) = subjects(directory, half, options.seed, limits);
    files.extend(parser_files.into_iter().map(|subject| Subject {
        data: if subject.name == cases::INTERPRETER {
            cases::interpreter()
        } else {
            subject.data
        },
        name: subject.name,
        original: None,
    }));
    let bases = cases::all();
    let contents: Vec<Vec<u8>> = bases.iter().map(|(_, data)| data.clone()).collect();
    for (name, data) in bases {
        add_with_copies(&mut files, &name, data);
    }
    let values = values(limits);
    let mut rng = Rng::new(options.seed);
    files.extend((half..options.mutants).map(|index| Subject {
        name: format!("n{index:05}"),
        data: mutant(&contents, &values, &mut rng),
        original: None,
    }));
    files
}

/// @brief Reads the programs of a directory.
///
/// @param directory The directory.
///
/// @return Every ELF file in it with its two copies.
///
/// @retval `Err` It cannot be read, it has no ELF file, or a program has an
/// interpreter path too short to be replaced.
fn programs(directory: &Path) -> Result<Vec<Subject>, String> {
    let failed = |e: &dyn std::fmt::Display| format!("{}: {e}", directory.display());
    let mut paths = Vec::new();
    for entry in fs::read_dir(directory).map_err(|e| failed(&e))? {
        let path = entry.map_err(|e| failed(&e))?.path();
        if path.is_file() {
            paths.push(path);
        }
    }
    paths.sort();
    let mut found = Vec::new();
    for path in paths {
        let data = fs::read(&path).map_err(|e| failed(&e))?;
        if !data.starts_with(b"\x7fELF") {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| failed(&"a name is not UTF-8"))?;
        let data = cases::with_own_interpreter(&data)
            .ok_or_else(|| failed(&format!("{name}: cannot replace its interpreter")))?;
        add_with_copies(&mut found, name, data);
    }
    if found.is_empty() {
        return Err(failed(&"has no ELF file"));
    }
    Ok(found)
}

/// @brief The results of a run.
#[derive(Default)]
struct Report {
    /// @brief Files that load on both sides.
    loaded: usize,
    /// @brief Copies without section table with the image of their original.
    copies: usize,
    /// @brief Files that the kernel refuses with an error number.
    refused: usize,
    /// @brief Files that both kill.
    killed: usize,
    /// @brief Files with an interpreter that did not complete the exec.
    interpreter: usize,
    /// @brief Files with a segment in the place of the top of the stack, by
    /// name.
    stack_replaced: Vec<String>,
    /// @brief Files that the kernel kills for a reason that can be named, by
    /// that name.
    explained: Vec<(String, Explanation)>,
    /// @brief Everything that was counted.
    findings: Findings,
    /// @brief Files that differ, by position, and how.
    failures: Vec<(usize, String)>,
}

/// @brief The machine and how to compare on it.
struct Machine {
    /// @brief The limits for the parser.
    limits: LoadLimits,
    /// @brief The memory policy.
    memory: Memory,
    /// @brief What decides the addresses.
    policy: Policy,
}

impl Report {
    /// @brief Adds the outcome of one file.
    ///
    /// @param index Position of the file.
    ///
    /// @param subject The file.
    ///
    /// @param measured What the kernel did.
    ///
    /// @param findings The comparison, if the exec completed.
    ///
    /// @param machine The machine.
    fn add(
        &mut self,
        index: usize,
        subject: &Subject,
        measured: Measurement,
        findings: Option<Findings>,
        machine: &Machine,
    ) {
        if let Some(findings) = findings {
            if findings.stack_replaced {
                self.stack_replaced.push(subject.name.clone());
                return;
            }
            self.findings.add(&findings);
            if findings.differences.is_empty() {
                self.loaded += 1;
            }
            for difference in findings.differences {
                self.failures.push((index, difference));
            }
            return;
        }
        let elf = parse(&subject.data);
        match (measured, elf) {
            (Measurement::Errno(_), Err(_)) => self.refused += 1,
            (Measurement::Errno(_), Ok(elf)) if elf.interpreter().is_some() => {
                self.interpreter += 1;
            }
            (
                Measurement::Signal {
                    exec: false,
                    signal: SIGSEGV,
                },
                Ok(elf),
            ) => {
                let layout = &machine.policy.layout;
                let stack = layout.map_window.checked_sub(STACK_SIZE);
                let stack = stack.and_then(|start| PageRange::new(start, STACK_SIZE).ok());
                match emulate(&subject.data, &elf, layout, stack) {
                    Err(error) if error.is_kill() => self.killed += 1,
                    Err(error) => self.failures.push((index, format!("the loader: {error}"))),
                    Ok(_) if elf.interpreter().is_some() => self.interpreter += 1,
                    Ok(_) => match explain(&subject.data, &machine.limits, &machine.memory) {
                        Some(why) => self.explained.push((subject.name.clone(), why)),
                        None => self.failures.push((
                            index,
                            "the kernel kills it, the loader loads it, and no explanation applies"
                                .into(),
                        )),
                    },
                }
            }
            (measured, _) => self
                .failures
                .push((index, format!("unexpected outcome: {measured:?}"))),
        }
    }

    /// @brief Writes the counts.
    ///
    /// @param randomized Whether the kernel randomized the addresses.
    fn print(&self, randomized: bool) {
        let found = &self.findings;
        let mut lines = vec![
            (self.loaded as u64, "files loaded, no difference".to_owned()),
            (
                self.killed as u64,
                "files killed while loading, both".into(),
            ),
            (
                self.refused as u64,
                "files refused by the parser and the kernel".into(),
            ),
            (
                self.interpreter as u64,
                "files that depend on the interpreter file (not compared)".into(),
            ),
            (
                self.stack_replaced.len() as u64,
                "files with a segment over the top of the stack (not compared)".into(),
            ),
        ];
        for wanted in Explanation::ALL {
            let count = self
                .explained
                .iter()
                .filter(|(_, why)| *why == wanted)
                .count();
            lines.push((
                count as u64,
                format!("files killed by the kernel: {}", wanted.name()),
            ));
        }
        lines.extend([
            (
                self.copies as u64,
                "copies without section table with the image of the original".into(),
            ),
            (found.mappings as u64, "mappings compared".into()),
            (found.bytes, "bytes compared".into()),
            (
                found.untouched,
                "bytes of large zeroed mappings, no page exists".into(),
            ),
            (
                found.inaccessible,
                "pages past the end of the file, inaccessible in both".into(),
            ),
            (
                found.untried,
                "pages past the end of the file, not tried".into(),
            ),
            (
                found.joined as u64,
                "areas joined with the one before".into(),
            ),
            (
                found.read_added as u64,
                "areas written or executed and not read, READ added".into(),
            ),
        ]);
        for (name, count) in &found.excluded {
            lines.push((*count as u64, format!("areas excluded: {name}")));
        }
        for (count, label) in lines {
            println!("{count:14}  {label}");
        }
        for (name, count) in &found.solved {
            println!("{count:14}  files placed with the {name} of the process");
        }
        for (name, (count, least, most)) in &found.random {
            println!(
                "{count:14}  {name}: {least:#x} to {most:#x} away from its place without \
                 randomization"
            );
        }
        if randomized {
            println!(
                "address randomization could not be disabled here: the base of a \
                 position-independent file and the program break were not compared exactly"
            );
        }
        for (name, why) in &self.explained {
            println!("killed by the kernel ({}): {name}", why.name());
        }
        for name in &self.stack_replaced {
            println!("a segment over the top of the stack: {name}");
        }
    }

    /// @brief Decides whether the run succeeded.
    ///
    /// @param least Fewest files that have to load.
    ///
    /// @return Nothing if it did.
    ///
    /// @retval `Err` A file differs, or too few loaded.
    fn result(&self, least: usize) -> Result<(), String> {
        if !self.failures.is_empty() {
            return Err(format!(
                "{} differences between tailjump-linux and the kernel",
                self.failures.len()
            ));
        }
        if self.loaded < least {
            return Err(format!(
                "vacuous run: {} files loaded and at least {least} should",
                self.loaded
            ));
        }
        Ok(())
    }
}

/// @brief Finds the machine and the files that will be loaded on it.
///
/// @param directory The working directory.
///
/// @param options The options.
///
/// @return The machine, the files and the fewest of them that have to load.
///
/// @retval `Err` The machine cannot be examined, or the programs cannot be read.
fn prepare(directory: &Path, options: &Options) -> Result<(Machine, Vec<Subject>, usize), String> {
    let limits = limits::detect()?;
    let layout = Layout {
        paging: if limits.task_size == limits.map_window {
            Paging::FourLevel
        } else {
            Paging::FiveLevel
        },
        map_window: limits.map_window,
        minimum_address: limits.minimum_address,
        ..Layout::default()
    };
    let machine = Machine {
        limits,
        memory: Memory::detect()?,
        policy: Policy::detect(layout, directory)?,
    };
    let text = directory
        .to_str()
        .ok_or("the temporary directory is not UTF-8")?;
    let mut subjects = generated(text, options, &limits);
    let mut least = usize::try_from(options.mutants).unwrap_or(0) * LEAST_LOADED / 100;
    if let Some(programs_directory) = &options.programs {
        // Each of them has to load, and so do its copies.
        let mut found = programs(programs_directory)?;
        least += found.len();
        for subject in &mut found {
            subject.original = subject.original.map(|index| index + subjects.len());
        }
        subjects.extend(found);
    }
    Ok((machine, subjects, least))
}

/// @brief Copies the files that differ out of the working directory.
///
/// @param keep Destination directory, created if missing.
///
/// @param subjects All files.
///
/// @param report The results.
///
/// @return Nothing.
///
/// @retval `Err` The directory or a file cannot be written.
fn keep_files(keep: &Path, subjects: &[Subject], report: &Report) -> Result<(), String> {
    fs::create_dir_all(keep).map_err(|e| format!("{}: {e}", keep.display()))?;
    for (index, _) in &report.failures {
        let subject = &subjects[*index];
        let path = keep.join(&subject.name);
        fs::write(&path, &subject.data).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

/// @brief Runs the differential test.
///
/// @param args Arguments after the name of the subcommand.
///
/// @return Nothing if every image is that of the kernel.
///
/// @retval `Err` Bad arguments, a guard refused, the runner could not be built
/// or could not trace, a difference, or a run that loaded too little.
pub fn run(args: &[String]) -> Result<(), String> {
    let options = options(args)?;
    let status = fs::read_to_string("/proc/self/status")
        .map_err(|e| format!("this subcommand needs Linux: /proc/self/status: {e}"))?;
    permitted(std::env::var(GUARD).ok().as_deref(), &status, "load-diff")?;
    let release = fs::read_to_string("/proc/sys/kernel/osrelease")
        .map_err(|e| format!("/proc/sys/kernel/osrelease: {e}"))?;

    let work = WorkDir::create()?;
    let runner = Runner::build(work.path())?;
    let (mut machine, subjects, least) = prepare(work.path(), &options)?;
    for subject in &subjects {
        work.write_executable(&subject.name, &subject.data)?;
    }

    let names: Vec<&str> = subjects.iter().map(|s| s.name.as_str()).collect();
    let holding = runner.hold(&names, |index, randomized, held| {
        let subject = &subjects[index];
        machine.policy.randomized = randomized;
        let process = Process::read(held).map_err(|e| format!("{}: {e}", subject.name))?;
        let path = work.path().join(&subject.name);
        let Ok(elf) = parse(&subject.data) else {
            let mut findings = Findings::default();
            findings
                .differences
                .push("the parser refuses it and the kernel loads it".into());
            return Ok(findings);
        };
        let program = path.display().to_string();
        compare(&process, &program, &subject.data, &elf, &machine.policy)
            .map_err(|e| format!("{}: {e}", subject.name))
    })?;

    let mut report = Report::default();
    for (index, (measured, findings)) in holding.files.into_iter().enumerate() {
        report.add(index, &subjects[index], measured, findings, &machine);
    }
    for (index, subject) in subjects.iter().enumerate() {
        let Some(original) = subject.original else {
            continue;
        };
        let original = &subjects[original].data;
        match compare_copy(original, &subject.data, &machine.policy.layout) {
            Ok(Some(_)) => report.copies += 1,
            Ok(None) => {}
            Err(text) => report
                .failures
                .push((index, format!("compared with its original: {text}"))),
        }
    }

    println!("kernel {}", release.trim());
    println!(
        "task size {:#x}, map window {:#x}, vm.mmap_min_addr {:#x}",
        machine.limits.task_size, machine.limits.map_window, machine.limits.minimum_address
    );
    println!("{}", machine.memory);
    println!(
        "address randomization {}, seed {}, {} files",
        if holding.randomized { "on" } else { "off" },
        options.seed,
        subjects.len()
    );
    report.print(holding.randomized);
    println!("{:14}  DIFFERENCES", report.failures.len());
    for (index, text) in &report.failures {
        let subject = &subjects[*index];
        println!(
            "DIFFERENCE {}: {text}\n    {}",
            subject.name,
            describe(&subject.data)
        );
    }
    if let Some(keep) = &options.keep {
        keep_files(keep, &subjects, &report)?;
    }
    // Asked for by the runs that are meant to measure the addresses
    // themselves: falling back in silence would hide that they did not.
    if options.exact && holding.randomized {
        return Err(
            "--exact: address randomization could not be disabled, so the \
                    addresses were not compared exactly"
                .to_owned(),
        );
    }
    report.result(least)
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
        let words = [
            "--mutants",
            "5",
            "--seed",
            "7",
            "--programs",
            "p",
            "--keep",
            "d",
            "--exact",
        ];
        let expected = Options {
            mutants: 5,
            seed: 7,
            programs: Some("p".into()),
            keep: Some("d".into()),
            exact: true,
        };
        assert_eq!(options(&args(&words)), Ok(expected));
        assert!(options(&args(&["--programs"])).is_err());
        assert!(options(&args(&["--mutants", "x"])).is_err());
        assert!(options(&args(&["--other"])).is_err());
    }

    /// @brief The files have names of their own, and a copy points at its
    /// original.
    #[test]
    fn generated_files() {
        let options = options(&args(&["--mutants", "100"])).unwrap();
        let files = generated("/tmp/d", &options, &LoadLimits::default());
        let names: std::collections::BTreeSet<&str> =
            files.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(names.len(), files.len());
        let copies: Vec<&Subject> = files.iter().filter(|f| f.original.is_some()).collect();
        assert_eq!(copies.len(), 2 * cases::all().len());
        for copy in copies {
            let original = &files[copy.original.unwrap()];
            assert!(copy.name.starts_with(&original.name));
        }
    }

    /// @brief A difference fails the run, and so does loading too little.
    #[test]
    fn results() {
        let mut report = Report {
            loaded: 9,
            ..Report::default()
        };
        assert_eq!(report.result(9), Ok(()));
        assert!(report.result(10).is_err());
        report.failures.push((0, "text".into()));
        assert!(report.result(0).is_err());
    }
}
