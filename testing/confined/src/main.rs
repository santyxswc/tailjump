/*
 * @file main.rs
 * @brief Confines itself and then tries something that is forbidden.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 0.7.0
 * @copyright Apache-2.0
 */

//! @brief Confines itself and then tries something that is forbidden.
//!
//! A sample that takes control of the emulator would make these calls. The
//! program uses the same functions as `tailjump`, one or both, and says what the
//! kernel answered. The tests are in `tests/kernel.rs`.
//!
//! `confined LAYER ATTEMPT DIRECTORY`: the layer is `none`, `landlock`,
//! `seccomp` or `both`. The directory has a file called `secret`, and it is
//! where the program is allowed to write its result.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::Path;
use std::process::{Child, Command, ExitCode, Stdio};

use tailjump_sandbox::{UnnamedFile, confine, restrict_calls, restrict_files};

/// @brief The exit code if the kernel refused the attempt.
const REFUSED: u8 = 10;

/// @brief The exit code if something else went wrong.
const BROKEN: u8 = 11;

/// @brief What the program has before it is confined.
struct Prepared {
    /// @brief The result, without a name.
    result: UnnamedFile,
    /// @brief Somebody to connect to.
    listener: TcpListener,
    /// @brief Another process, that only waits.
    child: Child,
}

/// @brief Makes what the attempts need.
///
/// @param directory Where the result goes.
///
/// @return It.
///
/// @retval `Err(io::Error)` Something could not be made.
fn prepare(directory: &Path) -> io::Result<Prepared> {
    let mut wait = Command::new("cat");
    wait.stdin(Stdio::piped()).stdout(Stdio::null());
    Ok(Prepared {
        result: UnnamedFile::create(&directory.join("result"))?,
        listener: TcpListener::bind("127.0.0.1:0")?,
        child: wait.spawn()?,
    })
}

/// @brief Uses up the stack.
///
/// @param depth How many calls there are.
///
/// @return Never.
#[expect(unconditional_recursion, reason = "it is what it is for")]
fn deeper(depth: u64) -> u64 {
    let room = std::hint::black_box([depth; 64]);
    deeper(room[1].wrapping_add(1)).wrapping_add(room[2])
}

/// @brief Tries something.
///
/// @param what What.
///
/// @param directory The directory with the secret.
///
/// @param prepared What was made before.
///
/// @return Nothing, if the kernel let it.
///
/// @retval `Err(io::Error)` What the kernel answered.
fn attempt(what: &str, directory: &Path, prepared: Prepared) -> io::Result<()> {
    let secret = directory.join("secret");
    let new = directory.join("new");
    let Prepared {
        mut result,
        listener,
        mut child,
    } = prepared;
    match what {
        "nothing" => Ok(()),
        "publish" => {
            result.write_all(b"the result")?;
            result.publish()
        }
        "read" => File::open(secret).map(drop),
        "read-passwd" => File::open("/etc/passwd").map(drop),
        "change" => OpenOptions::new().write(true).open(secret).map(drop),
        "create" => File::create(new).map(drop),
        "remove" => fs::remove_file(secret),
        "rename" => fs::rename(secret, new),
        "directory" => fs::create_dir(new),
        "list" => fs::read_dir(directory).map(drop),
        "tcp" => TcpStream::connect(listener.local_addr()?).map(drop),
        "udp" => UdpSocket::bind("127.0.0.1:0").map(drop),
        "execute" => Command::new("/bin/true").status().map(drop),
        "thread" => std::thread::Builder::new().spawn(|| ()).map(drop),
        "signal" => child.kill(),
        "panic" => panic!("on purpose"),
        "abort" => std::process::abort(),
        "overflow" => Err(io::Error::other(deeper(1).to_string())),
        "standard-input" => io::stdin().read(&mut [0]).map(drop),
        _ => Err(io::Error::other("there is no such attempt")),
    }
}

/// @brief Confines the process, makes the attempt and says how it went.
///
/// @return 0 if the kernel let it, 10 if it refused, and 11 if the test is
/// broken. Seccomp gives no answer: it ends the process with `SIGSYS`.
fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [layer, what, directory] = &arguments[..] else {
        eprintln!("usage: confined LAYER ATTEMPT DIRECTORY");
        return ExitCode::from(BROKEN);
    };
    let directory = Path::new(directory);
    let prepared = match prepare(directory) {
        Ok(prepared) => prepared,
        Err(error) => {
            eprintln!("cannot prepare: {error}");
            return ExitCode::from(BROKEN);
        }
    };
    let files = [&prepared.result];
    let confined = match &layer[..] {
        "none" => Ok(None),
        "landlock" => restrict_files(files).map(Some),
        "seccomp" => restrict_calls(true).map(|()| None),
        "both" => confine(files).map(Some),
        _ => {
            eprintln!("there is no layer {layer}");
            return ExitCode::from(BROKEN);
        }
    };
    match confined {
        Ok(landlock) => println!("abi {}", landlock.map_or(0, |landlock| landlock.applied)),
        Err(error) => {
            eprintln!("cannot confine: {error}");
            return ExitCode::from(BROKEN);
        }
    }
    // Whatever ends the process after this line was the attempt.
    println!("trying");
    match attempt(what, directory, prepared) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => ExitCode::from(REFUSED),
        Err(error) => {
            println!("{what}: {error}");
            ExitCode::from(BROKEN)
        }
    }
}
