/*
 * @file runner.rs
 * @brief Working directory, compilation of the C runner and parsing of its
 *        output.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Executes the generated files through `runner.c`, which traces them.

use std::fs;
use std::io::{BufRead, BufReader, Lines, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

/// @brief Source of the runner.
const SOURCE: &str = include_str!("runner.c");
/// @brief Exit status of the runner when it cannot trace.
const CANNOT_TRACE: i32 = 3;
/// @brief Files given to one runner process.
const BATCH: usize = 256;

/// @brief What the kernel did with one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measurement {
    /// @brief `execve` returned this error number.
    Errno(i32),
    /// @brief The process was ended by a signal.
    Signal {
        /// @brief Whether the exec had completed.
        exec: bool,
        /// @brief Number of the signal.
        signal: i32,
    },
    /// @brief The process exited.
    Exit {
        /// @brief Whether the exec had completed.
        exec: bool,
        /// @brief Exit status.
        status: i32,
    },
}

/// @brief How far the runner lets a file go.
#[derive(Debug, Clone, Copy)]
pub enum Mode {
    /// @brief Until the process ends, with an alarm after one second.
    Complete,
    /// @brief The process is killed as soon as the exec completes.
    StopAtExec,
}

impl Mode {
    /// @brief The argument of the runner for this mode.
    ///
    /// @return The word.
    fn argument(self) -> &'static str {
        match self {
            Self::Complete => "run",
            Self::StopAtExec => "stop",
        }
    }
}

/// @brief Parses one line of the runner: name, `exec=0|1` and `kind:number`,
/// separated by tabs.
///
/// @param line The line.
///
/// @return The name and what happened.
///
/// @retval `None` The line does not have that form.
fn parse_line(line: &str) -> Option<(&str, Measurement)> {
    let mut fields = line.split('\t');
    let name = fields.next()?;
    let exec = match fields.next()? {
        "exec=0" => false,
        "exec=1" => true,
        _ => return None,
    };
    let (kind, number) = fields.next()?.split_once(':')?;
    let number = number.parse().ok()?;
    let measured = match kind {
        "errno" if !exec => Measurement::Errno(number),
        "sig" => Measurement::Signal {
            exec,
            signal: number,
        },
        "exit" => Measurement::Exit {
            exec,
            status: number,
        },
        _ => return None,
    };
    fields.next().is_none().then_some((name, measured))
}

/// @brief A process that has completed its exec and has not run an instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Held {
    /// @brief Process id. It is valid until the inspection ends.
    pub pid: u32,
    /// @brief Address of the first instruction.
    pub rip: u64,
}

/// @brief Parses the line about a held process: name, `pid:N` and `rip:N`,
/// separated by tabs.
///
/// @param line The line.
///
/// @return The name and the process.
///
/// @retval `None` The line does not have that form.
fn parse_held(line: &str) -> Option<(&str, Held)> {
    let mut fields = line.split('\t');
    let name = fields.next()?;
    let pid = fields.next()?.strip_prefix("pid:")?.parse().ok()?;
    let rip = fields.next()?.strip_prefix("rip:")?.parse().ok()?;
    fields.next().is_none().then_some((name, Held { pid, rip }))
}

/// @brief What [`Runner::hold`] found.
pub struct Holding<T> {
    /// @brief Whether the kernel chose addresses at random, because it was not
    /// allowed to disable that.
    pub randomized: bool,
    /// @brief What happened to each file, with the result of the inspection if
    /// its exec completed.
    pub files: Vec<(Measurement, Option<T>)>,
}

/// @brief Reads one line of the runner.
///
/// @param lines Its standard output.
///
/// @return The line.
///
/// @retval `Err` There are no more lines, or it cannot be read.
fn next_line(lines: &mut Lines<BufReader<ChildStdout>>) -> Result<String, String> {
    lines
        .next()
        .ok_or("the runner ended early: ptrace denied?")?
        .map_err(|e| format!("cannot read from the runner: {e}"))
}

/// @brief Parses the output of a batch and checks that no file is missing.
///
/// @param output Standard output of the runner.
///
/// @param names The files of the batch, in order.
///
/// @return One measurement per file.
///
/// @retval `Err` A line is malformed, or the lines do not match the files.
fn parse_output(output: &str, names: &[&str]) -> Result<Vec<Measurement>, String> {
    let lines: Vec<&str> = output.lines().collect();
    if lines.len() != names.len() {
        return Err(format!(
            "the runner reported {} of {} files",
            lines.len(),
            names.len()
        ));
    }
    lines
        .iter()
        .zip(names)
        .map(|(line, name)| match parse_line(line) {
            Some((found, measured)) if found == *name => Ok(measured),
            _ => Err(format!("unexpected line from the runner: {line:?}")),
        })
        .collect()
}

/// @brief Creates a directory that only the owner can enter.
///
/// @param path The directory, which must not exist.
///
/// @return Nothing.
///
/// @retval `Err` It exists or cannot be created.
fn create_private(path: &Path) -> std::io::Result<()> {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

/// @brief A private temporary directory, removed when dropped.
pub struct WorkDir(PathBuf);

impl WorkDir {
    /// @brief Creates the directory under the temporary directory of the system.
    ///
    /// The length of its name does not change from run to run, because the
    /// interpreter paths inside the generated files contain it.
    ///
    /// @return The directory.
    ///
    /// @retval `Err` It cannot be created.
    pub fn create() -> Result<Self, String> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |time| time.as_nanos() & u128::from(u64::MAX));
        let path = std::env::temp_dir().join(format!(
            "tailjump-kd-{:010}-{nanos:016x}",
            std::process::id()
        ));
        create_private(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Self(path))
    }

    /// @brief Where the directory is.
    ///
    /// @return The path.
    pub fn path(&self) -> &Path {
        &self.0
    }

    /// @brief Writes a file that can be executed.
    ///
    /// @param name File name.
    ///
    /// @param data Contents.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err` The file cannot be written.
    pub fn write_executable(&self, name: &str, data: &[u8]) -> Result<(), String> {
        let path = self.0.join(name);
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o700);
        options
            .open(&path)
            .and_then(|mut file| file.write_all(data))
            .map_err(|e| format!("{}: {e}", path.display()))
    }
}

impl Drop for WorkDir {
    /// @brief Removes the directory and its files.
    fn drop(&mut self) {
        // It is in a temporary directory: a failure leaves nothing that matters.
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// @brief Talks to a runner in `hold` mode about one batch.
///
/// @param runner The runner, with its input and output connected.
///
/// @param batch The files.
///
/// @param holding Receives the results.
///
/// @param inspect Inspects a process, as in [`Runner::hold`].
///
/// @return Nothing.
///
/// @retval `Err` A line is unexpected or missing, or an inspection fails.
fn hold_batch<T>(
    runner: &mut Child,
    batch: &[&str],
    holding: &mut Holding<T>,
    inspect: &mut impl FnMut(usize, bool, Held) -> Result<T, String>,
) -> Result<(), String> {
    let mut input = runner.stdin.take().ok_or("the runner has no input")?;
    let output = runner.stdout.take().ok_or("the runner has no output")?;
    let mut lines = BufReader::new(output).lines();
    holding.randomized = match next_line(&mut lines)?.as_str() {
        "randomize=0" => false,
        "randomize=1" => true,
        line => return Err(format!("unexpected line from the runner: {line:?}")),
    };
    for name in batch {
        let mut line = next_line(&mut lines)?;
        let mut inspected = None;
        if let Some((found, held)) = parse_held(&line)
            && found == *name
        {
            inspected = Some(inspect(holding.files.len(), holding.randomized, held)?);
            input
                .write_all(b"\n")
                .map_err(|e| format!("cannot write to the runner: {e}"))?;
            line = next_line(&mut lines)?;
        }
        match parse_line(&line) {
            Some((found, measured)) if found == *name => {
                holding.files.push((measured, inspected));
            }
            _ => return Err(format!("unexpected line from the runner: {line:?}")),
        }
    }
    Ok(())
}

/// @brief The compiled runner.
pub struct Runner {
    /// @brief Directory of the runner and of the files it executes.
    directory: PathBuf,
    /// @brief The program.
    program: PathBuf,
}

impl Runner {
    /// @brief Compiles the runner into a directory, statically if the system can.
    ///
    /// @param directory Where the source and the program go.
    ///
    /// @return The runner.
    ///
    /// @retval `Err` The source cannot be written or `cc` fails.
    pub fn build(directory: &Path) -> Result<Self, String> {
        let source = directory.join("runner.c");
        let program = directory.join("runner");
        fs::write(&source, SOURCE).map_err(|e| format!("{}: {e}", source.display()))?;
        let compile = |extra: &[&str]| {
            Command::new("cc")
                .args(["-O1", "-Wall", "-Werror"])
                .args(extra)
                .arg("-o")
                .arg(&program)
                .arg(&source)
                .output()
                .map_err(|e| format!("cannot run cc: {e}"))
        };
        let mut output = compile(&["-static"])?;
        if !output.status.success() {
            output = compile(&[])?;
        }
        if !output.status.success() {
            return Err(format!(
                "cc failed on runner.c:\n{}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        Ok(Self {
            directory: directory.to_owned(),
            program,
        })
    }

    /// @brief Executes files of the directory and reports what happened.
    ///
    /// @param mode How far each file goes.
    ///
    /// @param names The files.
    ///
    /// @return One measurement per file, in order.
    ///
    /// @retval `Err` The runner cannot trace, fails or does not report a file.
    pub fn run(&self, mode: Mode, names: &[&str]) -> Result<Vec<Measurement>, String> {
        let mut measured = Vec::with_capacity(names.len());
        for batch in names.chunks(BATCH) {
            let output = Command::new(&self.program)
                .arg(mode.argument())
                .args(batch)
                .current_dir(&self.directory)
                .output()
                .map_err(|e| format!("cannot run the runner: {e}"))?;
            let stderr = String::from_utf8_lossy(&output.stderr);
            if output.status.code() == Some(CANNOT_TRACE) {
                return Err(format!("the runner cannot trace: ptrace denied? {stderr}"));
            }
            if !output.status.success() {
                return Err(format!("the runner failed ({}): {stderr}", output.status));
            }
            measured.extend(parse_output(
                &String::from_utf8_lossy(&output.stdout),
                batch,
            )?);
        }
        Ok(measured)
    }

    /// @brief Executes files up to the end of their exec, and inspects each
    /// process there. None of their instructions is executed.
    ///
    /// @param names The files.
    ///
    /// @param inspect Receives the position of the file, whether addresses are
    /// random, and the process, which is killed when it returns.
    ///
    /// @return What happened to each file, in order.
    ///
    /// @retval `Err` The runner fails, or an inspection does.
    pub fn hold<T>(
        &self,
        names: &[&str],
        mut inspect: impl FnMut(usize, bool, Held) -> Result<T, String>,
    ) -> Result<Holding<T>, String> {
        let mut holding = Holding {
            randomized: false,
            files: Vec::with_capacity(names.len()),
        };
        for batch in names.chunks(BATCH) {
            let mut runner = Command::new(&self.program)
                .arg("hold")
                .args(batch)
                .current_dir(&self.directory)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .map_err(|e| format!("cannot run the runner: {e}"))?;
            let result = hold_batch(&mut runner, batch, &mut holding, &mut inspect);
            if result.is_err() {
                // The tracer takes the stopped process with it.
                let _ = runner.kill();
            }
            let status = runner
                .wait()
                .map_err(|e| format!("cannot wait for the runner: {e}"))?;
            result?;
            if !status.success() {
                return Err(format!("the runner failed ({status})"));
            }
        }
        Ok(holding)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// @brief The three forms of a line are read.
    #[test]
    fn lines_are_parsed() {
        assert_eq!(
            parse_line("a\texec=0\terrno:8"),
            Some(("a", Measurement::Errno(8)))
        );
        assert_eq!(
            parse_line("b\texec=0\tsig:11"),
            Some((
                "b",
                Measurement::Signal {
                    exec: false,
                    signal: 11
                }
            ))
        );
        assert_eq!(
            parse_line("c\texec=1\texit:7"),
            Some((
                "c",
                Measurement::Exit {
                    exec: true,
                    status: 7
                }
            ))
        );
    }

    /// @brief Anything else is rejected.
    #[test]
    fn malformed_lines_are_rejected() {
        for line in [
            "",
            "a",
            "a\texec=2\texit:0",
            "a\texec=1\terrno:8",
            "a\texec=1\texit:x",
            "a\texec=1\tstop:1",
            "a\texec=1\texit:0\tmore",
        ] {
            assert_eq!(parse_line(line), None, "{line:?}");
        }
    }

    /// @brief The line about a held process is read, and nothing else is.
    #[test]
    fn held_lines_are_parsed() {
        let held = Held { pid: 12, rip: 99 };
        assert_eq!(parse_held("a\tpid:12\trip:99"), Some(("a", held)));
        for line in [
            "a\texec=1\tsig:9",
            "a\tpid:1",
            "a\tpid:1\trip:2\t3",
            "a\tpid:-1\trip:2",
        ] {
            assert_eq!(parse_held(line), None, "{line:?}");
        }
    }

    /// @brief A missing or reordered file is an error.
    #[test]
    fn output_must_match_the_files() {
        let output = "a\texec=1\texit:0\n";
        assert!(parse_output(output, &["a"]).is_ok());
        assert!(parse_output(output, &["a", "b"]).is_err());
        assert!(parse_output(output, &["b"]).is_err());
    }
}
