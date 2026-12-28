/*
 * @file mod.rs
 * @brief The `syscall-diff` subcommand: differential test of the simulated kernel against the running one.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Runs samples on the kernel, under `ptrace`, and in the emulator, and
//! fails if they do not do the same.
//!
//! Every static program runs to its end, packed or not. What is compared is the
//! initial stack, every system call with its arguments, what they point at and
//! its result, and how it ends. The packed ones run once more, up to the entry
//! point of the original program, and there the registers, the stack and all the
//! memory are compared.
//!
//! The samples are those of `samples/build.sh`. They are executed, so this
//! belongs in a container.

mod compare;
mod emulate;
mod trace;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tailjump_elf::{SegmentKind, parse};

use crate::kernel_diff::runner::WorkDir;
use crate::kernel_diff::{GUARD, permitted};
use crate::samples::{Sample, without_interpreter};
use compare::{Findings, compare};
use emulate::{Input, emulate, find_entry};
use trace::{End, Native};

/// @brief Source of the tracer.
const SOURCE: &str = include_str!("tracer.c");

/// @brief The environment of the samples.
const ENVIRONMENT: [(&str, &str); 3] = [
    ("HOME", "/home/user"),
    ("LANG", "C.UTF-8"),
    ("PATH", "/usr/bin:/bin"),
];

/// @brief The arguments of the samples. Each one takes one more than the one
/// before, so that the stack has every alignment.
const ARGUMENTS: [&str; 3] = ["one", "two words", ""];

/// @brief Fewest packed samples for a run to mean something.
const LEAST_PACKED: usize = 400;

/// @brief Fewest programs that run to their end.
const LEAST: usize = 400;

/// @brief The most differences that are printed.
const PRINTED: usize = 20;

/// @brief The original program as the tracer needs it: its entry point, its
/// lowest page and, if it is position independent, its size.
///
/// @param file The original file.
///
/// @return The three numbers.
///
/// @retval `Err(String)` It is not a program.
fn target(file: &[u8]) -> Result<[u64; 3], String> {
    let elf = parse(file).map_err(|error| error.to_string())?;
    let segments = elf.segments().iter();
    let loads: Vec<_> = segments
        .filter(|segment| segment.kind() == SegmentKind::Load)
        .collect();
    let low = loads.iter().map(|it| it.p_vaddr & !0xfff).min();
    let end = loads.iter().map(|it| it.p_vaddr + it.p_memsz).max();
    let (low, end) = low.zip(end).ok_or("it has no segments")?;
    let moves = elf.header().e_type == tailjump_elf::Header::ET_DYN;
    let span = if moves { end - low } else { 0 };
    Ok([elf.header().e_entry, low, span])
}

/// @brief Compiles the tracer.
///
/// @param directory Where the program goes.
///
/// @return Its path.
///
/// @retval `Err(String)` There is no compiler, or it fails.
fn build(directory: &Path) -> Result<PathBuf, String> {
    let source = directory.join("tracer.c");
    let program = directory.join("tracer");
    fs::write(&source, SOURCE).map_err(|error| format!("{}: {error}", source.display()))?;
    let output = Command::new("cc")
        .args(["-O1", "-Wall", "-Wextra", "-Werror", "-o"])
        .args([&program, &source])
        .output()
        .map_err(|error| format!("cannot run cc: {error}"))?;
    if !output.status.success() {
        let errors = String::from_utf8_lossy(&output.stderr);
        return Err(format!("cc failed on tracer.c:\n{errors}"));
    }
    Ok(program)
}

/// @brief Runs a program on the kernel.
///
/// @param tracer The tracer.
///
/// @param input The program.
///
/// @param target What [`target`] says about the original.
///
/// @return What it did.
///
/// @retval `Err(String)` It cannot be traced.
fn trace(tracer: &Path, input: &Input<'_>, target: [u64; 3]) -> Result<Native, String> {
    let output = Command::new(tracer)
        .arg(input.path)
        .args(target.map(|number| format!("{number:x}")))
        .args(input.arguments)
        .env_clear()
        .envs(input.environment.iter().copied())
        .output()
        .map_err(|error| format!("cannot run the tracer: {error}"))?;
    if !output.status.success() {
        let errors = String::from_utf8_lossy(&output.stderr);
        return Err(format!("the tracer failed ({}): {errors}", output.status));
    }
    Native::parse(&String::from_utf8_lossy(&output.stdout))
}

/// @brief Finds the programs of `samples/build.sh` that are only for comparing
/// what they do.
///
/// @param directory Where they are.
///
/// @return Them, by name.
///
/// @retval `Err(String)` The directory cannot be read.
fn conformance(directory: &Path) -> Result<Vec<Sample>, String> {
    let failed = |error| format!("{}: {error}", directory.display());
    let mut samples = Vec::new();
    for entry in fs::read_dir(directory).map_err(failed)? {
        let name = entry.map_err(failed)?.file_name();
        let name = name.to_str().ok_or("a sample whose name is not UTF-8")?;
        let line = match name.split_once(".upx-") {
            Some(_) => format!("conformance/{name} packed"),
            None => format!("conformance/{name} plain"),
        };
        samples.extend(without_interpreter(&line));
    }
    samples.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(samples)
}

impl Sample {
    /// @brief Tells whether the program uses x87, which the emulator does not
    /// have, so it stops at the first instruction.
    ///
    /// @return Whether it does. The ones that do print a floating-point number.
    fn stops(&self) -> bool {
        self.name.starts_with("conformance/float-")
    }

    /// @brief Names the program without what was done to it.
    ///
    /// @return The name.
    fn program(&self) -> String {
        let name = self.original.as_ref().unwrap_or(&self.name);
        let name = name.strip_prefix("conformance/").unwrap_or(name);
        let name = name.split('.').next().unwrap_or(name);
        let name = if name.starts_with("upx-") {
            "upx"
        } else {
            name
        };
        let name = name.strip_suffix("-pie").unwrap_or(name);
        name.strip_suffix("-static").unwrap_or(name).to_owned()
    }
}

/// @brief The counts of one kind of sample.
#[derive(Debug, Default)]
struct Row {
    /// @brief Samples.
    samples: usize,
    /// @brief Those that get to where they have to on the kernel: the original
    /// program, or their end.
    kernel: usize,
    /// @brief Those that get there in the emulator.
    emulator: usize,
    /// @brief Those without a difference.
    equal: usize,
    /// @brief System calls of the kernel.
    calls: usize,
}

/// @brief The results of a run.
#[derive(Debug, Default)]
struct Report {
    /// @brief By version, kind, and method or program.
    rows: BTreeMap<[String; 3], Row>,
    /// @brief The allowed differences that were found.
    allowed: BTreeSet<&'static str>,
    /// @brief The names of the system calls that were compared.
    names: BTreeSet<&'static str>,
    /// @brief The differences, with the name of the sample.
    failures: Vec<String>,
}

impl Report {
    /// @brief Adds a sample.
    ///
    /// @param sample The sample.
    ///
    /// @param group The third part of its row.
    ///
    /// @param native What it did on the kernel.
    ///
    /// @param emulated What it did in the emulator.
    ///
    /// @param findings The comparison.
    fn add(
        &mut self,
        sample: &Sample,
        group: String,
        native: &Native,
        emulated: &End,
        findings: Findings,
    ) {
        let calls = &native.trace.calls;
        let key = [sample.version.clone(), sample.kind.to_owned(), group];
        let arrives = |end: &End| matches!(end, End::Entry { .. } | End::Exit(_));
        let row = self.rows.entry(key).or_default();
        row.samples += 1;
        row.kernel += usize::from(arrives(&native.trace.end));
        row.emulator += usize::from(arrives(emulated));
        row.equal += usize::from(findings.differences.is_empty());
        row.calls += calls.len();
        self.names
            .extend(calls.iter().map(|call| emulate::name(call.number)));
        self.allowed.extend(findings.allowed);
        let differences = findings.differences.into_iter();
        self.failures
            .extend(differences.map(|text| format!("{}: {text}", sample.name)));
    }

    /// @brief Writes the table.
    ///
    /// @param group What the third column has.
    fn print(&self, group: &str) {
        println!("version  kind        {group:<18} samples  kernel  emulator  equal  calls");
        let mut total = Row::default();
        for ([version, kind, method], row) in &self.rows {
            println!(
                "{version:<8} {kind:<11} {method:<18} {:>7} {:>7} {:>9} {:>6} {:>6}",
                row.samples, row.kernel, row.emulator, row.equal, row.calls
            );
            total.samples += row.samples;
            total.kernel += row.kernel;
            total.emulator += row.emulator;
            total.equal += row.equal;
            total.calls += row.calls;
        }
        println!(
            "{:<39} {:>7} {:>7} {:>9} {:>6} {:>6}",
            "all", total.samples, total.kernel, total.emulator, total.equal, total.calls
        );
        let names: Vec<&str> = self.names.iter().copied().collect();
        println!("system calls: {}", names.join(" "));
        println!("allowed differences that were found:");
        for name in &self.allowed {
            println!("  {name}");
        }
        for failure in self.failures.iter().take(PRINTED) {
            println!("DIFFERENT {failure}");
        }
    }

    /// @brief Decides whether the run is a success.
    ///
    /// @param least Fewest samples for it to mean something.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(String)` There are differences, a sample does not get to where
    /// it has to, or there were too few samples.
    fn verdict(&self, least: usize) -> Result<(), String> {
        let sum = |count: fn(&Row) -> usize| self.rows.values().map(count).sum::<usize>();
        let samples = sum(|row| row.samples);
        if !self.failures.is_empty() {
            return Err(format!("{} differences", self.failures.len()));
        }
        if sum(|row| row.kernel) != samples {
            return Err("a sample does not get to where it has to on the kernel".to_owned());
        }
        if samples < least {
            return Err(format!("only {samples} samples, build them all"));
        }
        Ok(())
    }
}

/// @brief Runs the subcommand.
///
/// @param args The directory of the samples, `samples/out` if there is none.
///
/// @return Nothing.
///
/// @retval `Err(String)` The arguments are wrong, it is not allowed to run here,
/// or something is different.
pub fn run(args: &[String]) -> Result<(), String> {
    let directory = match args {
        [] => "samples/out",
        [directory] if !directory.starts_with('-') => directory,
        _ => return Err("syscall-diff takes a directory and nothing else".to_owned()),
    };
    let directory = Path::new(directory);
    let status = fs::read_to_string("/proc/self/status");
    let status = status.map_err(|error| format!("/proc/self/status: {error}"))?;
    let guard = std::env::var(GUARD).ok();
    permitted(guard.as_deref(), &status, "syscall-diff")?;

    let read = |name: &str| {
        let path = directory.join(name);
        fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))
    };
    let manifest = String::from_utf8_lossy(&read("MANIFEST")?).into_owned();
    let work = WorkDir::create()?;
    let tracer = build(work.path())?;
    let (mut unpacked, mut whole) = (Report::default(), Report::default());
    let others = conformance(&directory.join("conformance"))?;
    let samples = manifest
        .lines()
        .filter_map(without_interpreter)
        .chain(others);
    for (index, sample) in samples.enumerate() {
        let failed = |error| format!("{}: {error}", sample.name);
        let file = read(&sample.name)?;
        // Each one has a name of another length.
        let name = format!("program{}", "-".repeat(index % 17));
        work.write_executable(&name, &file)?;
        let path = work.path().join(&name);
        let input = Input {
            file: &file,
            path: path.to_str().ok_or("the directory is not UTF-8")?,
            arguments: ARGUMENTS.get(..index % 4).unwrap_or_default(),
            environment: &ENVIRONMENT,
        };
        let both = |target, stops| {
            let native = trace(&tracer, &input, target).map_err(failed)?;
            if native.randomized {
                return Err(
                    "the kernel randomizes the addresses, run it with TAILJUMP_SECCOMP=unconfined"
                        .to_owned(),
                );
            }
            let emulated = emulate(&input, &native).map_err(failed)?;
            let findings = compare(&native.trace, &emulated, stops);
            Ok((native, emulated.end, findings))
        };
        if sample.version != "none" {
            let target = match &sample.original {
                Some(original) => target(&read(original)?),
                None => match read(&format!("{}.unpacked", sample.name)) {
                    Ok(original) => target(&original),
                    Err(_) => find_entry(&input).map(|entry| [entry, 0, 0]),
                },
            };
            let (native, end, findings) = both(target.map_err(failed)?, false)?;
            unpacked.add(&sample, sample.method.clone(), &native, &end, findings);
        }
        // The others need what the emulator does not have, such as `rseq` in
        // glibc. samples/run.sh says what stops each one.
        if sample.toolchain() == "C, musl" {
            let (native, end, findings) = both([0; 3], sample.stops())?;
            whole.add(&sample, sample.program(), &native, &end, findings);
        }
        fs::remove_file(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    println!("packed programs, up to the original one");
    unpacked.print("method");
    println!("\nstatic programs, up to their end");
    whole.print("program");
    unpacked
        .verdict(LEAST_PACKED)
        .and_then(|()| whole.verdict(LEAST))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_programs_that_stop_are_recognized_by_their_name() {
        let programs = [
            ("hello-asm.upx-3.96-best packed", "hello-asm", false),
            ("table-static-pie.stripped plain", "table", false),
            ("upx-4.2.4 packed", "upx", false),
            ("upx-5.3.1.unpacked lookalike", "upx", false),
            ("conformance/float-static.upx-5.0.0 packed", "float", true),
            ("conformance/libc-static-pie plain", "libc", false),
        ];
        for (line, program, stops) in programs {
            let sample = without_interpreter(line).expect(line);
            assert_eq!((&*sample.program(), sample.stops()), (program, stops));
        }
    }

    #[test]
    fn a_run_without_enough_samples_fails() {
        let mut report = Report::default();
        assert!(report.verdict(LEAST).is_err());
        let key = ["5".to_owned(), "static".to_owned(), "default".to_owned()];
        let row = Row {
            samples: LEAST,
            kernel: LEAST,
            ..Row::default()
        };
        report.rows.insert(key.clone(), row);
        assert_eq!(report.verdict(LEAST), Ok(()));
        report.failures.push("a difference".to_owned());
        assert!(report.verdict(LEAST).is_err());
        report.failures.clear();
        report.rows.entry(key).or_default().kernel -= 1;
        assert!(report.verdict(LEAST).is_err());
    }

    #[test]
    fn the_target_is_read_from_the_headers() {
        use tailjump_elf::{Header, Segment};
        let file = |e_type| {
            let header = Header {
                e_type,
                e_entry: 0x1234,
                e_phnum: 1,
                ..Header::default()
            };
            let segment = Segment {
                p_type: 1,
                p_vaddr: 0x1010,
                p_memsz: 0x2000,
                ..Segment::default()
            };
            [&header.to_bytes()[..], &segment.to_bytes()].concat()
        };
        assert_eq!(target(&file(Header::ET_DYN)), Ok([0x1234, 0x1000, 0x2010]));
        assert_eq!(target(&file(Header::ET_EXEC)), Ok([0x1234, 0x1000, 0]));
        assert!(target(b"").is_err());
    }
}
