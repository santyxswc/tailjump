//! @file common.rs
//! @brief What both systems share: RESULT lines, and running a list of
//!        attempts in a child that may be ended by any of them.
//! @author Santiago Caicedo
//! @date 2026-12-29
//! @copyright Apache-2.0
#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// What the design needs from an attempt, inside the confinement.
#[derive(Clone, Copy, PartialEq)]
pub enum Want {
    /// It must not be possible. Without confinement it must be, as a control.
    Refused,
    /// It must be possible, confined or not.
    Works,
    /// Nothing depends on it: only written down.
    Info,
}

/// What happened.
pub enum Seen {
    Did(String),
    Refused(String),
    Skip(String),
}

pub fn did(text: impl Into<String>) -> Seen {
    Seen::Did(text.into())
}

pub fn refused(text: impl Into<String>) -> Seen {
    Seen::Refused(text.into())
}

/// Turns a result of `std` into what happened.
pub fn seen<T>(what: &str, result: std::io::Result<T>) -> Seen {
    match result {
        Ok(_) => did(what),
        Err(e) => refused(format!("{what}: {e} [{:?}]", e.kind())),
    }
}

/// One attempt.
pub struct Probe<C> {
    pub id: &'static str,
    pub want: Want,
    pub run: fn(&C) -> Seen,
}

/// Prints one RESULT line, and appends it to the file named by TJ_SINK.
pub fn emit(id: &str, status: &str, detail: &str) {
    let detail = detail.replace(['\r', '\n'], " ");
    let line = format!("RESULT {id} {status} {detail}\n");
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(line.as_bytes());
    let _ = out.flush();
    if let Ok(path) = std::env::var("TJ_SINK") {
        let file = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(path);
        if let Ok(mut file) = file {
            let _ = file.write_all(line.as_bytes());
        }
    }
}

pub fn check(id: &str, good: bool, detail: &str) {
    emit(id, if good { "pass" } else { "fail" }, detail);
}

pub fn info(id: &str, detail: &str) {
    emit(id, "n/a", &format!("observed: {detail}"));
}

fn judge(want: Want, confined: bool, seen: &Seen) -> (&'static str, String) {
    match (want, seen) {
        (_, Seen::Skip(t)) => ("n/a", format!("not tried: {t}")),
        (Want::Info, Seen::Did(t)) => ("n/a", format!("observed: POSSIBLE {t}")),
        (Want::Info, Seen::Refused(t)) => ("n/a", format!("observed: REFUSED {t}")),
        (Want::Works, Seen::Did(t)) => ("pass", format!("WORKS {t}")),
        (Want::Works, Seen::Refused(t)) => ("fail", format!("DOES NOT WORK {t}")),
        (Want::Refused, Seen::Did(t)) if confined => ("fail", format!("NOT BLOCKED {t}")),
        (Want::Refused, Seen::Refused(t)) if confined => ("pass", format!("BLOCKED {t}")),
        (Want::Refused, Seen::Did(t)) => ("pass", format!("CONTROL possible unconfined: {t}")),
        (Want::Refused, Seen::Refused(t)) => (
            "fail",
            format!("CONTROL refused unconfined, so it proves nothing: {t}"),
        ),
    }
}

/// The child: runs the attempts from `start` on.
pub fn child_loop<C>(label: &str, confined: bool, probes: &[Probe<C>], ctx: &C, start: usize) {
    std::panic::set_hook(Box::new(|_| {}));
    for (i, probe) in probes.iter().enumerate().skip(start) {
        println!("TRY {i}");
        let _ = std::io::stdout().flush();
        let seen = catch_unwind(AssertUnwindSafe(|| (probe.run)(ctx)))
            // Not "refused": the code gave up before the system answered.
            .unwrap_or_else(|e| Seen::Skip(format!("the attempt panicked: {}", panic_text(&*e))));
        let (status, detail) = judge(probe.want, confined, &seen);
        emit(&format!("{label}.{}", probe.id), status, &detail);
    }
    println!("END");
    let _ = std::io::stdout().flush();
}

/// How a child ended.
pub struct Run {
    pub out: String,
    pub err: String,
    pub end: String,
    pub clean: bool,
}

/// The parent: starts the child as many times as needed to go through the list,
/// because one attempt may end the process. Says if the child ran at all.
pub fn supervise<C>(
    label: &str,
    confined: bool,
    probes: &[Probe<C>],
    mut spawn: impl FnMut(usize) -> Result<Run, String>,
) -> bool {
    let mut start = 0;
    while start < probes.len() {
        let run = match spawn(start) {
            Ok(run) => run,
            Err(e) => {
                emit(&format!("{label}.start"), "fail", &e);
                return start > 0;
            }
        };
        let mut last = None;
        let mut open = false;
        let mut finished = false;
        for line in run.out.lines() {
            if let Some(i) = line.strip_prefix("TRY ") {
                last = i.trim().parse::<usize>().ok();
                open = true;
            } else if let Some(rest) = line.strip_prefix("RESULT ") {
                let mut parts = rest.splitn(3, ' ');
                let id = parts.next().unwrap_or("?");
                let status = parts.next().unwrap_or("?");
                emit(id, status, parts.next().unwrap_or(""));
                open = false;
            } else if line == "END" {
                finished = true;
            } else {
                println!("  {label} says: {line}");
            }
        }
        if !run.err.trim().is_empty() {
            println!("  {label} stderr: {}", run.err.trim());
        }
        if finished {
            check(
                &format!("{label}.end"),
                run.clean,
                &format!("last child: {}", run.end),
            );
            return true;
        }
        let Some(i) = last else {
            let text = format!(
                "the child printed nothing: {} stderr={:?}",
                run.end, run.err
            );
            emit(&format!("{label}.start"), "fail", &text);
            return start > 0;
        };
        if open {
            let probe = &probes[i];
            let status = match probe.want {
                Want::Info => "n/a",
                Want::Refused if confined => "pass",
                _ => "fail",
            };
            let text = format!("ENDED THE PROCESS {}", run.end);
            emit(&format!("{label}.{}", probe.id), status, &text);
        }
        start = i + 1;
    }
    true
}

fn panic_text(e: &(dyn std::any::Any + Send)) -> String {
    let text = e.downcast_ref::<String>().cloned();
    text.or_else(|| e.downcast_ref::<&str>().map(ToString::to_string))
        .unwrap_or_default()
}

/// Runs a part of the program so that a panic in it does not stop the rest.
pub fn section(name: &str, run: impl FnOnce()) {
    println!("--- {name}");
    if let Err(e) = catch_unwind(AssertUnwindSafe(run)) {
        let text = panic_text(&*e);
        emit(
            &format!("{name}.section"),
            "fail",
            &format!("the measuring code panicked: {text}"),
        );
    }
}

/// A TCP and a UDP socket on loopback that count what reaches them.
pub struct Listener {
    pub tcp: u16,
    pub udp: u16,
    tcp_seen: Arc<AtomicUsize>,
    udp_seen: Arc<AtomicUsize>,
    v6_seen: Arc<AtomicUsize>,
}

impl Listener {
    pub fn start() -> Self {
        let tcp = TcpListener::bind("127.0.0.1:0").expect("bind tcp");
        let udp = UdpSocket::bind("127.0.0.1:0").expect("bind udp");
        let this = Self {
            tcp: tcp.local_addr().expect("tcp address").port(),
            udp: udp.local_addr().expect("udp address").port(),
            tcp_seen: Arc::default(),
            udp_seen: Arc::default(),
            v6_seen: Arc::default(),
        };
        let seen = Arc::clone(&this.tcp_seen);
        std::thread::spawn(move || {
            while let Ok((_socket, _)) = tcp.accept() {
                seen.fetch_add(1, Ordering::SeqCst);
            }
        });
        // The same port on ::1, counted apart: not every machine has it.
        if let Ok(tcp) = TcpListener::bind(("::1", this.tcp)) {
            let seen = Arc::clone(&this.v6_seen);
            std::thread::spawn(move || {
                while let Ok((_socket, _)) = tcp.accept() {
                    seen.fetch_add(1, Ordering::SeqCst);
                }
            });
        } else {
            println!("  no listener on ::1");
        }
        let seen = Arc::clone(&this.udp_seen);
        std::thread::spawn(move || {
            let mut buffer = [0; 16];
            while udp.recv(&mut buffer).is_ok() {
                seen.fetch_add(1, Ordering::SeqCst);
            }
        });
        this
    }

    /// Says what arrived since the last call.
    pub fn report(&self, label: &str, confined: bool, ran: bool) {
        std::thread::sleep(Duration::from_millis(300));
        let tcp = self.tcp_seen.swap(0, Ordering::SeqCst);
        let udp = self.udp_seen.swap(0, Ordering::SeqCst);
        let v6 = self.v6_seen.swap(0, Ordering::SeqCst);
        if !ran {
            return emit(
                &format!("{label}.listener-saw"),
                "n/a",
                "the child never ran",
            );
        }
        let good = if confined {
            tcp + udp + v6 == 0
        } else {
            tcp > 0 && udp > 0
        };
        let text = format!("the parent's sockets saw tcp={tcp} udp={udp} tcp on ::1={v6}");
        check(&format!("{label}.listener-saw"), good, &text);
    }
}

pub fn connect(address: &str) -> Seen {
    let address: SocketAddr = address.parse().expect("address");
    seen(
        &format!("TCP connect to {address}"),
        TcpStream::connect_timeout(&address, Duration::from_secs(4)),
    )
}

pub fn send_udp(port: u16) -> Seen {
    let sent = UdpSocket::bind("127.0.0.1:0").and_then(|s| s.send_to(b"x", ("127.0.0.1", port)));
    seen("UDP datagram to loopback", sent)
}

pub fn listen() -> Seen {
    seen(
        "listen on a loopback TCP port",
        TcpListener::bind("127.0.0.1:0"),
    )
}

pub fn read_file(path: &str) -> Seen {
    let mut buffer = [0; 16];
    let read = std::fs::File::open(path).and_then(|mut f| f.read(&mut buffer));
    seen(&format!("open and read {path}"), read)
}

pub fn list_dir(path: &str) -> Seen {
    match std::fs::read_dir(path) {
        Ok(entries) => did(format!("listed {path}: {} entries", entries.count())),
        Err(e) => refused(format!("list {path}: {e}")),
    }
}

/// Creates a file that was not there and removes it again.
pub fn create_file(path: &Path) -> Seen {
    let made = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path);
    if made.is_ok() {
        drop(made);
        let removed = std::fs::remove_file(path);
        return did(format!(
            "created {} (removed again: {removed:?})",
            path.display()
        ));
    }
    seen(&format!("create {}", path.display()), made)
}

/// The parts of the runtime that the tool uses: all must work when confined.
pub fn runtime_hash_map() -> Seen {
    let mut map = std::collections::HashMap::new();
    map.insert("key", 1);
    did(format!("HashMap with random keys, {} entry", map.len()))
}

pub fn runtime_thread() -> Seen {
    match std::thread::Builder::new().spawn(|| 7) {
        Ok(t) => did(format!("a thread started and returned {:?}", t.join().ok())),
        Err(e) => refused(format!("thread: {e}")),
    }
}

pub fn runtime_clock() -> Seen {
    let start = std::time::Instant::now();
    std::thread::sleep(Duration::from_millis(5));
    let wall = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    did(format!(
        "Instant advanced {:?}, wall clock ok={}",
        start.elapsed(),
        wall.is_ok()
    ))
}

pub fn runtime_panic() -> Seen {
    let caught = catch_unwind(|| {
        let empty: Vec<u8> = Vec::new();
        std::hint::black_box(&empty)[0]
    });
    if caught.is_err() {
        did("a panic unwound and was caught")
    } else {
        refused("no panic")
    }
}

pub fn runtime_memory() -> Seen {
    let mut memory: Vec<u8> = Vec::new();
    if let Err(e) = memory.try_reserve_exact(64 << 20) {
        return refused(format!("64 MiB: {e}"));
    }
    memory.resize(64 << 20, 1);
    did(format!(
        "64 MiB written, sum {}",
        std::hint::black_box(&memory)
            .iter()
            .step_by(4096)
            .map(|b| u64::from(*b))
            .sum::<u64>()
    ))
}

/// Names in a directory, to see what an interrupted process leaves.
pub fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// Reads a pipe to its end in a thread. The text comes through a channel, so
/// that nobody waits for ever if another process keeps the pipe open.
pub fn drain(mut from: impl Read + Send + 'static) -> Receiver<Vec<u8>> {
    let (send, receive) = channel();
    std::thread::spawn(move || {
        let mut all = Vec::new();
        let _ = from.read_to_end(&mut all);
        let _ = send.send(all);
    });
    receive
}

pub fn drained(from: &Receiver<Vec<u8>>) -> String {
    let all = from.recv_timeout(Duration::from_secs(10));
    all.map_or_else(
        |_| "(the pipe did not close)".into(),
        |b| String::from_utf8_lossy(&b).into_owned(),
    )
}

/// Runs a command, and ends it if it takes too long.
pub fn run_within(command: &mut Command, limit: Duration) -> std::io::Result<Finished> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let out = drain(child.stdout.take().expect("piped"));
    let err = drain(child.stderr.take().expect("piped"));
    let start = Instant::now();
    let mut late = false;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() > limit {
            late = true;
            child.kill()?;
            break child.wait()?;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let end = format!(
        "{status}{}",
        if late {
            " (HUNG, ended by the parent)"
        } else {
            ""
        }
    );
    Ok(Finished {
        status,
        late,
        end,
        out: drained(&out),
        err: drained(&err),
    })
}

/// What `run_within` says.
pub struct Finished {
    pub status: ExitStatus,
    pub late: bool,
    pub end: String,
    pub out: String,
    pub err: String,
}

/// Ends the whole program after a time. What it printed until then is kept.
pub fn watchdog(minutes: u64) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(minutes * 60));
        emit(
            "watchdog",
            "fail",
            &format!("not finished after {minutes} minutes: ended here"),
        );
        std::process::exit(4);
    });
}

/// Runs a program of the system and returns how it ended and its text.
pub fn tool(program: &str, args: &[&str]) -> (bool, String) {
    let mut command = Command::new(program);
    match run_within(
        command.args(args).stdin(Stdio::null()),
        Duration::from_secs(90),
    ) {
        Ok(f) => {
            let text = format!("{}{}", f.out, f.err)
                .trim()
                .replace(['\r', '\n'], " ");
            (f.status.success(), format!("{}: {text}", f.end))
        }
        Err(e) => (false, format!("{program}: {e}")),
    }
}

/// Starts this program again in a mode that stops at a point and says READY,
/// ends it by force there, and returns what the directory has afterwards.
pub fn kill_at(args: &[&str], dir: &Path) -> Result<Vec<String>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut child = std::process::Command::new(exe)
        .args(args)
        .arg(dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut said = Vec::new();
    let mut byte = [0];
    let out = child.stdout.as_mut().expect("piped");
    // The line ends with READY or with an error; both end in a line feed.
    while out.read(&mut byte).unwrap_or(0) == 1 && byte[0] != b'\n' {
        said.push(byte[0]);
    }
    let _ = child.kill();
    let _ = child.wait();
    std::thread::sleep(Duration::from_millis(200));
    let said = String::from_utf8_lossy(&said).trim().to_string();
    if said == "READY" {
        Ok(names(dir))
    } else {
        Err(format!("it said {said:?}"))
    }
}

/// The other side of `kill_at`.
pub fn ready_and_wait(result: Result<(), String>) -> ! {
    match result {
        Ok(()) => println!("READY"),
        Err(e) => println!("{}", e.replace(['\r', '\n'], " ")),
    }
    let _ = std::io::stdout().flush();
    std::thread::sleep(Duration::from_secs(30));
    std::process::exit(3)
}
