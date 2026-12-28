/*
 * @file mod.rs
 * @brief The `matrix` subcommand: unpacks every packed sample and compares the
 *        result with the original.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Unpacks every packed sample, compares the result with the original, runs
//! it, and fails if it is worse than what is recorded.
//!
//! `samples/build.sh` makes the samples and `samples/upx.sh` writes down what
//! UPX itself does with each one. The rebuilt programs are executed, so this
//! belongs in a container.

mod evidence;
mod own;
mod table;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use tailjump::{UnpackOptions, UnpackVerdict, Unpacking, unpack};
use tailjump_elf::{Header, Segment, SegmentKind, parse};

use self::evidence::Worth;
use crate::kernel_diff::runner::WorkDir;
use crate::kernel_diff::{GUARD, permitted};
use crate::samples::{Sample, packed};

pub use table::replace;

/// @brief Fewest static samples for a run to mean something. There were 370.
const LEAST: usize = 300;

/// @brief What the last recorded run gave, in thousandths of the static samples
/// that were right in everything: those that nobody edited, and those that were
/// edited and still run. A change that makes it worse fails, and one that
/// changes what is measured has to say so in `docs/unpacking.md`.
const RECORDED: [(bool, usize); 2] = [(false, 1000), (true, 1000)];

/// @brief The document with the results.
const DOCUMENT: &str = "docs/unpacking.md";

/// @brief What UPX did with a sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Upx {
    /// @brief It gave the original back, byte by byte.
    Identical,
    /// @brief It gave a file, and there is no original to compare it with.
    Unpacked,
    /// @brief It gave another file.
    Different,
    /// @brief It gave nothing.
    Refused,
}

/// @brief The results of one sample.
#[derive(Debug)]
struct Cell {
    /// @brief The sample.
    sample: Sample,
    /// @brief The entry point is the one of the original.
    start: bool,
    /// @brief The `PT_LOAD` segments are those of the original: their headers
    /// and their contents.
    segments: bool,
    /// @brief The rebuilt file does the same as the original on this processor.
    runs: bool,
    /// @brief What UPX did.
    upx: Upx,
    /// @brief What was found.
    found: Unpacking,
    /// @brief How long it took.
    elapsed: Duration,
}

impl Cell {
    /// @brief Tells whether the verdict is confirmed.
    ///
    /// @return `true` if it is.
    fn is_confirmed(&self) -> bool {
        matches!(self.found.verdict, UnpackVerdict::Confirmed { .. })
    }

    /// @brief Tells whether everything is right.
    ///
    /// @return `true` if it is.
    fn is_right(&self) -> bool {
        self.is_confirmed() && self.start && self.segments && self.runs
    }

    /// @brief Explains what is not right.
    ///
    /// @return One line.
    fn problem(&self) -> String {
        let facts = [
            ("confirmed", self.is_confirmed()),
            ("start", self.start),
            ("segments", self.segments),
            ("runs", self.runs),
        ];
        let wrong: Vec<&str> = facts
            .iter()
            .filter(|(_, right)| !right)
            .map(|(name, _)| *name)
            .collect();
        format!(
            "{}: not right: {}. {:?}, {:?}, {}",
            self.sample.name,
            wrong.join(" "),
            self.found.verdict,
            self.found.outcome,
            self.found.no_file.as_deref().unwrap_or("there is a file")
        )
    }
}

/// @brief The loadable segments of a file, with their contents.
type Loaded<'a> = Vec<(Segment, &'a [u8])>;

/// @brief Finds the loadable segments of a file.
///
/// @param file The file.
///
/// @return Its header and the segments.
///
/// @retval `Err(String)` It is not a program, or a segment is not in the file.
fn loaded(file: &[u8]) -> Result<(Header, Loaded<'_>), String> {
    let elf = parse(file).map_err(|error| error.to_string())?;
    let mut segments = Vec::new();
    for segment in elf.segments() {
        if segment.kind() != SegmentKind::Load {
            continue;
        }
        let start = usize::try_from(segment.p_offset).map_err(|error| error.to_string())?;
        let size = usize::try_from(segment.p_filesz).map_err(|error| error.to_string())?;
        let contents = start.checked_add(size).and_then(|end| file.get(start..end));
        segments.push((*segment, contents.ok_or("a segment is not in the file")?));
    }
    Ok((*elf.header(), segments))
}

/// @brief Compares a rebuilt program with the original.
///
/// @param found What was found.
///
/// @param original The original file.
///
/// @return Whether it starts where it has to, and whether the segments are the
/// same.
///
/// @retval `Err(String)` The original is not a program.
fn compare(found: &Unpacking, original: &[u8]) -> Result<(bool, bool), String> {
    let (header, segments) = loaded(original)?;
    let (UnpackVerdict::Confirmed { address, .. }, Some(file)) = (&found.verdict, &found.file)
    else {
        return Ok((false, false));
    };
    // A program that is position independent is wherever the stub put it, which
    // is a whole number of pages away.
    let start = if header.e_type == Header::ET_DYN {
        file.entry.0 == header.e_entry && address.0 & 0xfff == header.e_entry & 0xfff
    } else {
        address.0 == header.e_entry
    };
    let same = loaded(&file.contents)
        .is_ok_and(|(rebuilt, found)| rebuilt.e_type == header.e_type && found == segments);
    Ok((start, same))
}

/// @brief Runs a program on this processor.
///
/// @param work Where it is written.
///
/// @param file The program.
///
/// @return Its exit code, `None` if a signal ended it, and its output.
///
/// @retval `Err(String)` It cannot be executed.
fn execute(work: &WorkDir, file: &[u8]) -> Result<(Option<i32>, Vec<u8>), String> {
    // Both have the same name, because a program can print it.
    let path = work.path().join("program");
    work.write_executable("program", file)?;
    // Only the programs of UPX take the argument into account.
    let output = Command::new(&path).arg("--version").env_clear().output();
    fs::remove_file(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let output = output.map_err(|error| error.to_string())?;
    Ok((output.status.code(), output.stdout))
}

/// @brief Unpacks a sample and looks at the result.
///
/// @param sample The sample.
///
/// @param file Its contents.
///
/// @param original The original file.
///
/// @param upx What UPX did with it.
///
/// @param work Where the programs are executed.
///
/// @return The results.
///
/// @retval `Err(String)` The original cannot be read or executed, or the sample
/// does not start.
fn measure(
    sample: Sample,
    file: &[u8],
    original: &[u8],
    upx: Upx,
    work: &WorkDir,
) -> Result<Cell, String> {
    let begin = Instant::now();
    let found = unpack(file, &UnpackOptions::default()).map_err(|error| error.to_string())?;
    let elapsed = begin.elapsed();
    let (start, segments) = compare(&found, original)?;
    let runs = match &found.file {
        Some(rebuilt) if sample.is_static() => {
            let expected = execute(work, original)?;
            expected.0 == Some(0)
                && execute(work, &rebuilt.contents).is_ok_and(|result| result == expected)
        }
        _ => false,
    };
    Ok(Cell {
        sample,
        start,
        segments,
        runs,
        upx,
        found,
        elapsed,
    })
}

/// @brief Reads the results of UPX.
///
/// @param text The file that `samples/upx.sh` writes.
///
/// @return What it did with each sample.
///
/// @retval `Err(String)` A line has a result that is not known.
fn upx_results(text: &str) -> Result<BTreeMap<String, Upx>, String> {
    let mut results = BTreeMap::new();
    for line in text.lines() {
        let mut fields = line.split_whitespace();
        let result = match (fields.next(), fields.next()) {
            (Some(name), Some("identical")) => (name, Upx::Identical),
            (Some(name), Some("unpacked")) => (name, Upx::Unpacked),
            (Some(name), Some("different")) => (name, Upx::Different),
            (Some(name), Some("refused")) => (name, Upx::Refused),
            _ => return Err(format!("not a result of samples/upx.sh: {line}")),
        };
        results.insert(result.0.to_owned(), result.1);
    }
    Ok(results)
}

/// @brief Decides whether a run is as good as the recorded one.
///
/// @param cells The results.
///
/// @return Nothing.
///
/// @retval `Err(String)` There are too few samples, or a result is worse.
fn verdict(cells: &[Cell]) -> Result<(), String> {
    let cells: Vec<&Cell> = cells
        .iter()
        .filter(|cell| cell.sample.is_static())
        .collect();
    if cells.len() < LEAST {
        return Err(format!("only {} samples, build them all", cells.len()));
    }
    for (edited, recorded) in RECORDED {
        let group = cells
            .iter()
            .filter(|cell| cell.sample.edit.is_some() == edited);
        let (mut right, mut all) = (0, 0);
        for cell in group {
            all += 1;
            right += usize::from(cell.is_right());
        }
        let name = if edited { "edited" } else { "untouched" };
        println!("{name} samples that are right: {right} of {all}");
        if right * 1000 < recorded * all || all == 0 {
            return Err(format!(
                "{right} of {all} {name} samples are right, and {recorded} of 1000 were"
            ));
        }
    }
    Ok(())
}

/// @brief Reads the arguments.
///
/// @param args The arguments.
///
/// @return The directory of the samples, and whether the document is written.
///
/// @retval `Err(String)` They are wrong.
fn options(args: &[String]) -> Result<(String, bool), String> {
    let mut directory = "samples/out".to_owned();
    let mut write = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--write-doc" => write = true,
            "--samples" => directory.clone_from(args.next().ok_or("--samples needs a directory")?),
            _ => return Err(format!("matrix does not take {arg}")),
        }
    }
    Ok((directory, write))
}

/// @brief Runs the subcommand.
///
/// @param args The arguments after its name.
///
/// @return Nothing.
///
/// @retval `Err(String)` The arguments are wrong, it is not allowed to run here,
/// or the results are worse than the recorded ones.
pub fn run(args: &[String]) -> Result<(), String> {
    let (directory, write) = options(args)?;
    let directory = Path::new(&directory);
    let status = fs::read_to_string("/proc/self/status");
    let status = status.map_err(|error| format!("/proc/self/status: {error}"))?;
    let guard = std::env::var(GUARD).ok();
    permitted(guard.as_deref(), &status, "matrix")?;

    let read = |name: &str| {
        let path = directory.join(name);
        fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))
    };
    let manifest = String::from_utf8_lossy(&read("MANIFEST")?).into_owned();
    let results = read("upx-d/RESULTS")
        .map_err(|error| format!("{error}: run ./dev.sh samples sh samples/upx.sh before"))?;
    let results = upx_results(&String::from_utf8_lossy(&results))?;
    let work = WorkDir::create()?;
    let mut cells = Vec::new();
    for sample in manifest.lines().filter_map(packed) {
        let name = sample.name.clone();
        let file = read(&name)?;
        // UPX unpacks its own releases, and nobody else has the original.
        let original = sample.original.clone();
        let original = read(&original.unwrap_or_else(|| format!("upx-d/{name}")))?;
        let upx = results.get(&name).copied();
        let upx = upx.ok_or_else(|| format!("{name} is not in upx-d/RESULTS"))?;
        let cell = measure(sample, &file, &original, upx, &work);
        cells.push(cell.map_err(|error| format!("{name}: {error}"))?);
    }
    let (honest, lying) = own::measure(directory, &work)?;
    let text = table::document(&cells, &manifest);
    let text = format!("{text}\n{}", own::document(&honest, &lying));
    println!("{text}");
    println!("{}", table::speed(&cells));
    let wrong = cells
        .iter()
        .filter(|cell| cell.sample.is_static() && !cell.is_right());
    for cell in wrong {
        println!("WRONG {}", cell.problem());
    }
    let lost = honest.iter().filter(|cell| !cell.is_right());
    let deceived = lying.iter().filter(|cell| cell.worth == Worth::Wrong);
    for cell in lost.chain(deceived) {
        println!("WRONG {}", cell.text());
    }
    if write {
        let old = fs::read_to_string(DOCUMENT).map_err(|error| format!("{DOCUMENT}: {error}"))?;
        let new = table::replace("matrix", &old, &text)?;
        fs::write(DOCUMENT, new).map_err(|error| format!("{DOCUMENT}: {error}"))?;
    }
    verdict(&cells)?;
    own::check(&honest, &lying)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_and_results_are_read() {
        let arguments = |list: &[&str]| {
            let list: Vec<String> = list.iter().map(|&text| text.to_owned()).collect();
            options(&list)
        };
        assert_eq!(arguments(&[]), Ok(("samples/out".to_owned(), false)));
        let both = arguments(&["--write-doc", "--samples", "x"]);
        assert_eq!(both, Ok(("x".to_owned(), true)));
        assert!(arguments(&["--samples"]).is_err());
        assert!(arguments(&["x"]).is_err());

        let results = upx_results("a identical\nb refused NotPackedException: no\n");
        let results = results.expect("both are known");
        assert_eq!(results["a"], Upx::Identical);
        assert_eq!(results["b"], Upx::Refused);
        assert!(upx_results("a maybe").is_err());
    }

    #[test]
    fn a_run_without_samples_fails() {
        assert!(verdict(&[]).is_err());
    }

    /// @brief A program of one segment.
    fn program(e_type: u16, e_entry: u64, contents: &[u8]) -> Vec<u8> {
        let header = Header {
            e_type,
            e_entry,
            e_phnum: 1,
            ..Header::default()
        };
        let segment = Segment {
            p_type: 1,
            p_flags: 5,
            p_vaddr: 0x40_0000,
            p_filesz: 120 + contents.len() as u64,
            p_memsz: 120 + contents.len() as u64,
            ..Segment::default()
        };
        [&header.to_bytes()[..], &segment.to_bytes(), contents].concat()
    }

    /// @brief A packed program: it writes `exit(0)` over the bytes at 0x4000c0
    /// and jumps there.
    fn sample() -> Vec<u8> {
        let mut code = b"\x48\xb8\x6a\x3c\x58\x31\xff\x0f\x05\x90\x48\x89\x04\x25\xc0\0\x40\0\
            \xb9\xc0\0\x40\0\xff\xe1"
            .to_vec();
        code.resize(128, 0);
        let mut file = program(Header::ET_EXEC, 0x40_0078, &code);
        // The segment can be written.
        file[68] = 7;
        file
    }

    #[test]
    fn a_difference_with_the_original_is_seen() {
        let found = unpack(&sample(), &UnpackOptions::default()).expect("it starts");
        let rebuilt = found.file.as_ref().expect("a file").contents.clone();
        assert_eq!(compare(&found, &rebuilt), Ok((true, true)));
        // Another byte, and another entry point.
        let mut other = rebuilt.clone();
        *other.last_mut().expect("not empty") ^= 1;
        assert_eq!(compare(&found, &other), Ok((true, false)));
        let elsewhere = program(Header::ET_EXEC, 0x40_0079, b"");
        assert_eq!(compare(&found, &elsewhere), Ok((false, false)));
        assert!(compare(&found, b"").is_err());
        // A program without a file is never right.
        let plain = program(Header::ET_EXEC, 0x40_0078, b"\x6a\x3c\x58\x31\xff\x0f\x05");
        let nothing = unpack(&plain, &UnpackOptions::default()).expect("it starts");
        assert_eq!(compare(&nothing, &plain), Ok((false, false)));
    }
}
