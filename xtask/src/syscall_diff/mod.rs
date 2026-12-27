/*
 * @file mod.rs
 * @brief The `syscall-diff` subcommand: differential test of the simulated kernel against the running one.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Runs packed samples on the kernel, under `ptrace`, and in the emulator,
//! up to the entry point of the original program, and fails if they are not the
//! same.
//!
//! What is compared is the initial stack, every system call with its arguments,
//! what they point at and its result, and at the end the registers, the stack
//! and all the memory.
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

/// @brief Fewest samples for a run to mean something.
const LEAST: usize = 200;

/// @brief The most differences that are printed.
const PRINTED: usize = 20;

/// @brief A packed sample.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Sample {
    /// @brief Its file name.
    name: String,
    /// @brief File name of the program before it was packed. `None` for UPX
    /// itself, which is distributed packed.
    original: Option<String>,
    /// @brief Version of UPX.
    version: String,
    /// @brief `static` or `static-pie`.
    kind: &'static str,
    /// @brief The method of compression in the name, or `default`. It is
    /// `itself` for UPX.
    method: String,
}

/// @brief Recognizes a sample that this tool compares.
///
/// @param line A line of the manifest: name, state and explanation.
///
/// @return The sample, or `None` if it is not packed, or is a library or a
/// dynamic program, which start in an interpreter.
fn sample(line: &str) -> Option<Sample> {
    let mut fields = line.split_whitespace();
    let (name, state) = (fields.next()?, fields.next()?);
    if !matches!(state, "packed" | "tampered" | "evasive") {
        return None;
    }
    if let Some(version) = name.strip_prefix("upx-") {
        return Some(Sample {
            name: name.to_owned(),
            original: None,
            version: version.to_owned(),
            kind: "static",
            method: "itself".to_owned(),
        });
    }
    let (original, packer) = name.split_once(".upx-")?;
    if original.starts_with("library") || original.contains("-dynamic") {
        return None;
    }
    let version: String = packer
        .chars()
        .take_while(|letter| letter.is_ascii_digit() || *letter == '.')
        .collect();
    let method = packer.get(version.len()..)?.strip_prefix('-');
    let method = method.and_then(|method| method.split('.').next());
    Some(Sample {
        name: name.to_owned(),
        original: Some(original.to_owned()),
        version: version.trim_end_matches('.').to_owned(),
        kind: if original.contains("-pie") {
            "static-pie"
        } else {
            "static"
        },
        method: method.unwrap_or("default").to_owned(),
    })
}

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

/// @brief The counts of one kind of sample.
#[derive(Debug, Default)]
struct Row {
    /// @brief Samples.
    samples: usize,
    /// @brief Those that reach the original program on the kernel.
    kernel: usize,
    /// @brief Those that reach it in the emulator.
    emulator: usize,
    /// @brief Those without a difference.
    equal: usize,
    /// @brief System calls of the kernel.
    calls: usize,
}

/// @brief The results of a run.
#[derive(Debug, Default)]
struct Report {
    /// @brief By version, kind and method.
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
    /// @param native What it did on the kernel.
    ///
    /// @param reached Whether it reached the original program in the emulator.
    ///
    /// @param findings The comparison.
    fn add(&mut self, sample: &Sample, native: &Native, reached: bool, findings: Findings) {
        let calls = &native.trace.calls;
        let key = [
            sample.version.clone(),
            sample.kind.to_owned(),
            sample.method.clone(),
        ];
        let row = self.rows.entry(key).or_default();
        row.samples += 1;
        row.kernel += usize::from(matches!(native.trace.end, End::Entry { .. }));
        row.emulator += usize::from(reached);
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
    fn print(&self) {
        println!("version  kind        method   samples  kernel  emulator  equal  calls");
        let mut total = Row::default();
        for ([version, kind, method], row) in &self.rows {
            println!(
                "{version:<8} {kind:<11} {method:<8} {:>7} {:>7} {:>9} {:>6} {:>6}",
                row.samples, row.kernel, row.emulator, row.equal, row.calls
            );
            total.samples += row.samples;
            total.kernel += row.kernel;
            total.emulator += row.emulator;
            total.equal += row.equal;
            total.calls += row.calls;
        }
        println!(
            "{:<29} {:>7} {:>7} {:>9} {:>6} {:>6}",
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
    /// @return Nothing.
    ///
    /// @retval `Err(String)` There are differences, a sample does not reach the
    /// original program, or there were too few samples.
    fn verdict(&self) -> Result<(), String> {
        let sum = |count: fn(&Row) -> usize| self.rows.values().map(count).sum::<usize>();
        let samples = sum(|row| row.samples);
        if !self.failures.is_empty() {
            return Err(format!("{} differences", self.failures.len()));
        }
        if sum(|row| row.kernel) != samples {
            return Err("a sample does not reach its original program on the kernel".to_owned());
        }
        if samples < LEAST {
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
    let mut report = Report::default();
    for (index, sample) in manifest.lines().filter_map(sample).enumerate() {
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
        let target = match &sample.original {
            Some(original) => target(&read(original)?),
            None => match read(&format!("{}.unpacked", sample.name)) {
                Ok(original) => target(&original),
                Err(_) => find_entry(&input).map(|entry| [entry, 0, 0]),
            },
        };
        let native = trace(&tracer, &input, target.map_err(failed)?).map_err(failed)?;
        fs::remove_file(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        if native.randomized {
            return Err(
                "the kernel randomizes the addresses, run it with TAILJUMP_SECCOMP=unconfined"
                    .to_owned(),
            );
        }
        let emulated = emulate(&input, &native).map_err(failed)?;
        let reached = matches!(emulated.end, End::Entry { .. });
        let findings = compare(&native.trace, &emulated);
        report.add(&sample, &native, reached, findings);
    }
    report.print();
    report.verdict()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_are_recognized_by_their_name() {
        let found = |line| {
            let sample = sample(line)?;
            Some([
                sample.original.unwrap_or_default(),
                sample.version,
                sample.method,
                sample.kind.to_owned(),
            ])
        };
        let owned = |texts: [&str; 4]| Some(texts.map(str::to_owned));
        assert_eq!(
            found("hello-asm.upx-3.96-best   packed    upx 3.96 best"),
            owned(["hello-asm", "3.96", "best", "static"])
        );
        assert_eq!(
            found("hello-static-pie.upx-4.2.4.mark-all tampered mark-all"),
            owned(["hello-static-pie", "4.2.4", "default", "static-pie"])
        );
        assert_eq!(
            found("upx-4.2.4 packed the program of upx"),
            owned(["", "4.2.4", "itself", "static"])
        );
        for line in [
            "hello-asm plain nasm",
            "hello-asm.upx-3.96-nrv2b same equal",
            "hello-dynamic.upx-3.96 packed upx",
            "library.so.upx-3.96 packed upx",
            "hello-dynamic-pie.upx-5.0.0 packed upx",
            "",
        ] {
            assert_eq!(found(line), None, "{line}");
        }
    }

    #[test]
    fn a_run_without_enough_samples_fails() {
        let mut report = Report::default();
        assert!(report.verdict().is_err());
        let key = ["5".to_owned(), "static".to_owned(), "default".to_owned()];
        let row = Row {
            samples: LEAST,
            kernel: LEAST,
            ..Row::default()
        };
        report.rows.insert(key.clone(), row);
        assert_eq!(report.verdict(), Ok(()));
        report.failures.push("a difference".to_owned());
        assert!(report.verdict().is_err());
        report.failures.clear();
        report.rows.entry(key).or_default().kernel -= 1;
        assert!(report.verdict().is_err());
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
