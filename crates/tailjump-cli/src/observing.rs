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
use tailjump_sandbox::UnnamedFile;

use crate::args::address;
use crate::exit::Exit;
use crate::output;
use crate::sandbox::Sandbox;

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
    /// @brief The trace.
    trace: Option<(&'a Path, BufWriter<NewFile>)>,
    /// @brief The coverage.
    coverage: Option<Reserved<'a>>,
}

impl<'a> Files<'a> {
    /// @brief Makes the file of the trace and reserves that of the coverage, if
    /// they were asked for.
    ///
    /// @param options The options.
    ///
    /// @param sandbox Whether the process will be confined.
    ///
    /// @return The files.
    ///
    /// @retval `Err(Exit)` One was not made. The reason is already written.
    pub fn open(options: &'a ObservationOptions, sandbox: Sandbox) -> Result<Self, Exit> {
        let trace = options.trace.as_deref().map(|path| {
            let file = Reserved::new(path, sandbox)?.create();
            let file = file.map_err(|error| refuse(path, &error))?;
            Ok((path, BufWriter::new(file)))
        });
        let trace = trace.transpose()?;
        let coverage = options.coverage.as_deref();
        let coverage = coverage.map(|path| Reserved::new(path, sandbox));
        Ok(Self {
            options,
            trace,
            coverage: coverage.transpose()?,
        })
    }

    /// @brief Gives the files that a confined process can still write.
    ///
    /// @return The files.
    pub fn unnamed(&self) -> impl Iterator<Item = &UnnamedFile> {
        let trace = self.trace.as_ref();
        let trace = trace.and_then(|(_, file)| file.get_ref().unnamed());
        let coverage = self.coverage.as_ref().and_then(Reserved::unnamed);
        trace.into_iter().chain(coverage)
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
        if let Some((_, file)) = self.trace {
            // It is empty, and there is a more important error to report.
            let (file, _) = file.into_parts();
            file.discard();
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
        if let Some((path, mut file)) = self.trace {
            let written = match trace_error {
                Some(error) => Err(io::Error::other(error.to_owned())),
                None => file.flush(),
            };
            let (file, _) = file.into_parts();
            file.keep(written).map_err(|error| refuse(path, &error))?;
        }
        if let (Some(file), Some(coverage)) = (self.coverage, coverage) {
            file.write(&coverage.contents)?;
        }
        Ok(())
    }
}

/// @brief A new file that only its owner can read and that nobody can execute.
#[derive(Debug)]
enum NewFile {
    /// @brief One that gets its name when it is complete.
    Unnamed(UnnamedFile),
    /// @brief One that has it from the start, for a process that is not
    /// confined.
    Named(File, PathBuf),
}

impl NewFile {
    /// @brief Gives the file if it has no name.
    ///
    /// @return The file.
    const fn unnamed(&self) -> Option<&UnnamedFile> {
        match self {
            Self::Unnamed(file) => Some(file),
            Self::Named(..) => None,
        }
    }

    /// @brief Finishes the file.
    ///
    /// @param written Whether everything was written.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(io::Error)` It was not, or there is something in its place.
    /// Nothing is left of the file.
    fn keep(self, written: io::Result<()>) -> io::Result<()> {
        match self {
            Self::Unnamed(file) => written.and_then(|()| file.publish()),
            Self::Named(file, path) => {
                let written = written.and_then(|()| file.sync_all());
                if written.is_err() {
                    // The first error is the one that matters.
                    let _ = fs::remove_file(path);
                }
                written
            }
        }
    }

    /// @brief Leaves nothing of the file.
    fn discard(self) {
        if let Self::Named(file, path) = self {
            drop(file);
            let _ = fs::remove_file(path);
        }
    }
}

impl Write for NewFile {
    /// @brief Writes some bytes.
    ///
    /// @param buf The bytes.
    ///
    /// @return How many were written.
    ///
    /// @retval `Err(io::Error)` The disk failed or is full.
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Unnamed(file) => file.write(buf),
            Self::Named(file, _) => file.write(buf),
        }
    }

    /// @brief Does nothing, because there is no buffer.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(io::Error)` Never.
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Unnamed(file) => file.flush(),
            Self::Named(file, _) => file.flush(),
        }
    }
}

/// @brief The place of a file that is written only if there is a result.
///
/// A confined process cannot open anything, so its files are made before, and
/// without a name: nobody sees one until it is complete. The others are created
/// when they are written.
#[derive(Debug)]
pub struct Reserved<'a> {
    /// @brief Where the file goes.
    path: &'a Path,
    /// @brief The file, if it was made already.
    file: Option<UnnamedFile>,
}

impl<'a> Reserved<'a> {
    /// @brief Reserves the place.
    ///
    /// @param path Where the file goes.
    ///
    /// @param sandbox Whether the process will be confined.
    ///
    /// @return The place.
    ///
    /// @retval `Err(Exit)` The file cannot be made there. The reason is already
    /// written.
    pub fn new(path: &'a Path, sandbox: Sandbox) -> Result<Self, Exit> {
        let make = || match UnnamedFile::create(path) {
            // This system has no confinement, and saying that comes next.
            Err(error)
                if error.kind() == io::ErrorKind::Unsupported && !cfg!(target_os = "linux") =>
            {
                Ok(None)
            }
            file => file.map(Some),
        };
        let file = if sandbox.is_wanted() {
            make()
        } else {
            Ok(None)
        };
        let file = file.map_err(|error| {
            if error.kind() == io::ErrorKind::Unsupported {
                let name = escape_data(path.as_os_str().as_encoded_bytes());
                output::complain(&format!(
                    "cannot write {name} from a confined process, because its file system has no \
                     files without a name. Write to another one, such as /tmp, or see --no-sandbox"
                ));
                return Exit::Failure;
            }
            refuse(path, &error)
        })?;
        Ok(Self { path, file })
    }

    /// @brief Gives the file, if a confined process can still write it.
    ///
    /// @return The file.
    pub const fn unnamed(&self) -> Option<&UnnamedFile> {
        self.file.as_ref()
    }

    /// @brief Gives the file to write to it.
    ///
    /// @return The file, empty.
    ///
    /// @retval `Err(io::Error)` It exists or cannot be created.
    fn create(self) -> io::Result<NewFile> {
        match self.file {
            Some(file) => Ok(NewFile::Unnamed(file)),
            None => Ok(NewFile::Named(create_new(self.path)?, self.path.to_owned())),
        }
    }

    /// @brief Writes the whole file.
    ///
    /// @param contents Its contents.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(Exit)` It exists or cannot be written, and nothing is left
    /// of it. The reason is already written.
    pub fn write(self, contents: &[u8]) -> Result<(), Exit> {
        let path = self.path;
        let written = self.create().and_then(|mut file| {
            let written = file.write_all(contents);
            file.keep(written)
        });
        written.map_err(|error| refuse(path, &error))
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
fn refuse(path: &Path, error: &io::Error) -> Exit {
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
