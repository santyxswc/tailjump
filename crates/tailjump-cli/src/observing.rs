/*
 * @file observing.rs
 * @brief The options and the files of a trace, of the coverage and of bare code.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The options and the files of a trace, of the coverage and of bare code.
//!
//! What is written here comes from a hostile program, so every file is a new one
//! that only its owner can read.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

use clap::{Args, ValueEnum};
use tailjump::{
    CoverageSummary, Detail, Observation, RawCode, TraceOptions, TraceSummary, escape_data,
};

use crate::args::address;
use crate::exit::Exit;
use crate::output;

/// @brief Default of `--max-trace`: 64 MiB.
const DEFAULT_MAX_TRACE: u64 = 64 << 20;

/// @brief The least that `--max-trace` can be. The first record and the last one
/// need some room.
const MIN_MAX_TRACE: u64 = 64 << 10;

/// @brief The options for a file that is bare code.
#[derive(Debug, Args)]
pub struct RawOptions {
    /// @brief Whether the file is code and nothing else.
    #[arg(
        long,
        help = "The file is bare x86-64 code for Linux, such as shellcode"
    )]
    pub raw: bool,
    /// @brief Address of the code.
    #[arg(
        long,
        requires = "raw",
        value_name = "ADDR",
        value_parser = address,
        help = "Address of the bare code, a multiple of 4096 [default: 0x400000]"
    )]
    pub base: Option<u64>,
    /// @brief Distance from there to the first instruction.
    #[arg(
        long = "entry",
        requires = "raw",
        value_name = "OFFSET",
        value_parser = address,
        help = "Start the bare code at this distance from its first byte [default: 0]"
    )]
    pub entry_offset: Option<u64>,
}

impl RawOptions {
    /// @brief Turns the options into those of the library.
    ///
    /// @return Where the code goes, or `None` if the file is an executable.
    pub fn place(&self) -> Option<RawCode> {
        let default = RawCode::default();
        self.raw.then(|| RawCode {
            base: self.base.unwrap_or(default.base),
            entry: self.entry_offset.unwrap_or(default.entry),
        })
    }
}

/// @brief The options to write down what a program does.
#[derive(Debug, Args)]
pub struct ObservationOptions {
    /// @brief Where the trace goes.
    #[arg(
        long,
        value_name = "TRACE",
        help = "New file for a trace of the run, in JSON Lines"
    )]
    pub trace: Option<PathBuf>,
    /// @brief How much it has.
    #[arg(
        long,
        requires = "trace",
        value_enum,
        default_value_t = TraceDetail::Blocks,
        help = "How much the trace has"
    )]
    pub trace_detail: TraceDetail,
    /// @brief The most bytes of the trace.
    #[arg(
        long,
        requires = "trace",
        value_name = "BYTES",
        default_value_t = DEFAULT_MAX_TRACE,
        value_parser = clap::value_parser!(u64).range(MIN_MAX_TRACE..),
        help = "Cut the trace at this size; the run goes on"
    )]
    pub max_trace: u64,
    /// @brief Where the coverage goes.
    #[arg(
        long = "cov",
        value_name = "COVERAGE",
        help = "New file for the code that was executed, in the format of drcov"
    )]
    pub coverage: Option<PathBuf>,
}

/// @brief How much a trace has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum TraceDetail {
    /// @brief The system calls.
    #[value(help = "System calls, changes of the memory map and the end")]
    Calls,
    /// @brief And the basic blocks.
    #[value(help = "Also each block of code, the first time that it runs")]
    Blocks,
    /// @brief And everything else.
    #[value(help = "Also every instruction, with the registers and the memory that it changes")]
    Instructions,
}

impl From<TraceDetail> for Detail {
    /// @brief Turns the option into that of the library.
    ///
    /// @param detail The option.
    ///
    /// @return The detail.
    fn from(detail: TraceDetail) -> Self {
        match detail {
            TraceDetail::Calls => Self::Calls,
            TraceDetail::Blocks => Self::Blocks,
            TraceDetail::Instructions => Self::Instructions,
        }
    }
}

/// @brief The files that are written during a run and after it.
pub struct Files<'a> {
    /// @brief The options.
    options: &'a ObservationOptions,
    /// @brief The trace and its path.
    trace: Option<(&'a Path, BufWriter<File>)>,
}

impl<'a> Files<'a> {
    /// @brief Creates the file of the trace, if there is one.
    ///
    /// @param options The options.
    ///
    /// @return The files.
    ///
    /// @retval `Err(Exit)` It was not created. The reason is already written.
    pub fn open(options: &'a ObservationOptions) -> Result<Self, Exit> {
        let trace = options.trace.as_deref().map(|path| {
            let file = create_new(path).map_err(|error| refuse(path, &error))?;
            Ok((path, BufWriter::new(file)))
        });
        Ok(Self {
            options,
            trace: trace.transpose()?,
        })
    }

    /// @brief Says what the library has to write down.
    ///
    /// @param rebuilt The path of the rebuilt program, if there is one. The
    /// tools look for its name in the coverage.
    ///
    /// @return What to write down.
    pub fn observation(&mut self, rebuilt: Option<&Path>) -> Observation<'_> {
        let options = self.options;
        let trace = self.trace.as_mut().map(|(_, file)| TraceOptions {
            output: file,
            detail: options.trace_detail.into(),
            max_bytes: options.max_trace,
        });
        let name = rebuilt.and_then(Path::file_name);
        Observation {
            trace,
            coverage: options.coverage.is_some(),
            rebuilt_name: name.map(|name| name.as_encoded_bytes().to_vec()),
        }
    }

    /// @brief Removes the trace of a program that did not start.
    pub fn discard(self) {
        if let Some((path, file)) = self.trace {
            drop(file);
            // It is empty, and there is a more important error to report.
            let _ = fs::remove_file(path);
        }
    }

    /// @brief Writes what is left.
    ///
    /// @param trace_error Why the trace is not complete, if it is not.
    ///
    /// @param coverage The code that was executed.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(Exit)` A file was not written, and nothing is left of it.
    /// The reason is already written.
    pub fn finish(
        self,
        trace_error: Option<&str>,
        coverage: Option<&CoverageSummary>,
    ) -> Result<(), Exit> {
        if let Some((path, file)) = self.trace {
            let written = match trace_error {
                Some(error) => Err(io::Error::other(error.to_owned())),
                None => file
                    .into_inner()
                    .map_err(io::IntoInnerError::into_error)
                    .and_then(|file| file.sync_all()),
            };
            if let Err(error) = written {
                let _ = fs::remove_file(path);
                return Err(refuse(path, &error));
            }
        }
        if let (Some(path), Some(coverage)) = (&self.options.coverage, coverage) {
            create(path, &coverage.contents).map_err(|error| refuse(path, &error))?;
        }
        Ok(())
    }
}

/// @brief Checks that there is nothing where the files go.
///
/// It is for the paths that are used after a run, which can take a minute. They
/// are checked again when the files are created.
///
/// @param paths The paths.
///
/// @return Nothing.
///
/// @retval `Err(Exit)` There is something. The reason is already written.
pub fn check_free<'a>(paths: impl IntoIterator<Item = &'a PathBuf>) -> Result<(), Exit> {
    for path in paths {
        if fs::symlink_metadata(path).is_ok() {
            return Err(refuse(path, &io::ErrorKind::AlreadyExists.into()));
        }
    }
    Ok(())
}

/// @brief Reports a file that was not written.
///
/// @param path The file.
///
/// @param error Why.
///
/// @return The exit code.
pub fn refuse(path: &Path, error: &io::Error) -> Exit {
    let name = escape_data(path.as_os_str().as_encoded_bytes());
    if error.kind() == io::ErrorKind::AlreadyExists {
        output::complain(&format!("{name} exists already, and it is not overwritten"));
    } else {
        output::complain(&format!("cannot write {name}: {error}"));
    }
    Exit::Failure
}

/// @brief Creates a file that only its owner can read and that nobody can
/// execute.
///
/// It never opens something that exists. That includes a symbolic link, also
/// one that leads nowhere: `create_new` is `O_CREAT | O_EXCL`, and POSIX says
/// that it does not follow them.
///
/// @param path Where.
///
/// @return The file, empty.
///
/// @retval `Err(io::Error)` It exists or cannot be created.
fn create_new(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// @brief Creates a file as `create_new` does, with its contents.
///
/// @param path Where.
///
/// @param contents Its contents.
///
/// @return Nothing.
///
/// @retval `Err(io::Error)` It exists or cannot be written. Nothing is left of
/// a file that was not written to the end.
pub fn create(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut file = create_new(path)?;
    let written = file.write_all(contents).and_then(|()| file.sync_all());
    if written.is_err() {
        // The first error is the one that matters.
        let _ = fs::remove_file(path);
    }
    written
}

/// @brief Writes what the files have.
///
/// @param out Destination.
///
/// @param options The options.
///
/// @param trace The trace.
///
/// @param coverage The code that was executed.
///
/// @return Nothing.
///
/// @retval `Err(io::Error)` The destination failed.
pub fn write_text(
    out: &mut dyn Write,
    options: &ObservationOptions,
    trace: Option<&TraceSummary>,
    coverage: Option<&CoverageSummary>,
) -> io::Result<()> {
    let name = |path: &Path| escape_data(path.as_os_str().as_encoded_bytes());
    if let (Some(path), Some(trace)) = (&options.trace, trace) {
        writeln!(out, "\ntrace        {}", name(path))?;
        writeln!(
            out,
            "  {} records of {}, {} bytes",
            trace.records, trace.detail, trace.bytes
        )?;
        if trace.cut {
            writeln!(out, "  it is not complete: it reached --max-trace")?;
        }
        writeln!(out, "  sha256 {}", trace.sha256)?;
    }
    if let (Some(path), Some(coverage)) = (&options.coverage, coverage) {
        writeln!(out, "\ncoverage     {}", name(path))?;
        writeln!(
            out,
            "  {} blocks in {} modules",
            coverage.blocks,
            coverage.modules.len()
        )?;
        if coverage.dropped > 0 {
            writeln!(out, "  {} blocks are not in it", coverage.dropped)?;
        }
    }
    Ok(())
}
