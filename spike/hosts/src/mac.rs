//! @file mac.rs
//! @brief What Seatbelt lets a process do after it confines itself, the
//!        smallest profile that works, and how to publish an output file.
//! @author Santiago Caicedo
//! @date 2026-12-29
//! @copyright Apache-2.0
use crate::common::*;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fs::{File, OpenOptions};
use std::io::{Error, Read, Seek, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

// Functions with `...` are declared so: on arm64 Apple passes those arguments
// in another place.
unsafe extern "C" {
    static bootstrap_port: u32;
    fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
    fn sandbox_init_with_parameters(
        profile: *const c_char,
        flags: u64,
        parameters: *const *const c_char,
        error: *mut *mut c_char,
    ) -> c_int;
    fn sandbox_check(pid: c_int, operation: *const c_char, kind: c_int, ...) -> c_int;
    fn fclonefileat(source: c_int, dir: c_int, name: *const c_char, flags: u32) -> c_int;
    fn renameatx_np(
        from_dir: c_int,
        from: *const c_char,
        to_dir: c_int,
        to: *const c_char,
        flags: u32,
    ) -> c_int;
    fn sysctlbyname(
        name: *const c_char,
        old: *mut c_void,
        old_len: *mut usize,
        new: *mut c_void,
        new_len: usize,
    ) -> c_int;
    fn bootstrap_look_up(port: u32, name: *const c_char, service: *mut u32) -> c_int;
    fn openpty(
        master: *mut c_int,
        slave: *mut c_int,
        name: *mut c_char,
        termios: *mut c_void,
        size: *mut c_void,
    ) -> c_int;
    fn ioctl(fd: c_int, request: u64, ...) -> c_int;
    fn setsid() -> c_int;
    fn fork() -> c_int;
    fn _exit(code: c_int) -> !;
    fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
    fn kill(pid: c_int, signal: c_int) -> c_int;
    fn getppid() -> c_int;
    fn getpid() -> c_int;
    fn mmap(
        at: *mut c_void,
        len: usize,
        prot: c_int,
        flags: c_int,
        fd: c_int,
        off: i64,
    ) -> *mut c_void;
    fn mprotect(at: *mut c_void, len: usize, prot: c_int) -> c_int;
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
}

const AT_FDCWD: c_int = -2;
const CLONE_NOFOLLOW: u32 = 1;
const RENAME_EXCL: u32 = 4;
const TIOCSTI: u64 = 0x8001_7472;
const TIOCSCTTY: u64 = 0x2000_7461;
const SANDBOX_NAMED: u64 = 1;

/// More than any child needs. A child that takes longer is ended.
const LIMIT: Duration = Duration::from_secs(60);
/// What the design lacks for `fclonefileat`: the name that the output had.
const UNNAMED: &str = "(allow file-read-data (literal (param \"UNNAMED_0\")))\n";

const DENY: &str = "(version 1)\n(deny default)\n";
/// Section 3.3 of the design, as it is there.
const REPORT: &str = "(version 1)
(deny default)
(deny process-info*)
(deny nvram*)
(deny iokit-get-properties)
(deny file-map-executable)
(deny dynamic-code-generation)
(allow signal (target self))
(allow file-write-create (literal (param \"OUTPUT_0\")))
";
const CORE: &[&str] = &[
    "(allow signal (target self))",
    "(allow process-info* (target self))",
    "(allow sysctl-read)",
    "(allow file-read-metadata)",
    "(allow file-read* (subpath \"/usr/lib\"))",
    "(allow file-read* (subpath \"/System\"))",
    "(allow file-read-data (literal \"/dev/urandom\"))",
    "(allow mach-lookup)",
    "(allow file-map-executable)",
];
// The wide ones are first, because the search tries to do without each in order.
const CLONE: &[&str] = &[
    "(allow file-read* (subpath (param \"DIR\")))",
    "(allow file-write* (subpath (param \"DIR\")))",
    "(allow file-write* (literal (param \"OUTPUT_0\")))",
    "(allow file-read-metadata)",
    "(allow file-clone)",
    "(allow file-read* (literal (param \"OUTPUT_0\")))",
    "(allow file-write-data (literal (param \"OUTPUT_0\")))",
    "(allow file-write-mode (literal (param \"OUTPUT_0\")))",
    "(allow file-write-owner (literal (param \"OUTPUT_0\")))",
    "(allow file-write-xattr (literal (param \"OUTPUT_0\")))",
    "(allow file-read* (literal (param \"UNNAMED_0\")))",
    "(allow file-read-metadata (literal (param \"UNNAMED_0\")))",
    "(allow file-read-data (literal (param \"UNNAMED_0\")))",
    "(allow file-write-create (literal (param \"OUTPUT_0\")))",
];
const RENAME: &[&str] = &[
    "(allow file-read* (subpath (param \"DIR\")))",
    "(allow file-write* (subpath (param \"DIR\")))",
    "(allow file-write* (literal (param \"OUTPUT_0\")))",
    "(allow file-write* (literal (param \"TEMP_0\")))",
    "(allow file-read-metadata)",
    "(allow file-read* (literal (param \"TEMP_0\")))",
    "(allow file-write-data (literal (param \"TEMP_0\")))",
    "(allow file-write-unlink (literal (param \"TEMP_0\")))",
    "(allow file-write-create (literal (param \"OUTPUT_0\")))",
];

fn c(text: &str) -> CString {
    CString::new(text).expect("no NUL")
}

fn cp(path: &Path) -> CString {
    c(path.to_str().expect("UTF-8 path"))
}

/// The result of a call that says -1 and sets errno.
fn os(result: c_int) -> std::io::Result<c_int> {
    if result == -1 {
        Err(Error::last_os_error())
    } else {
        Ok(result)
    }
}

/// Confines this process. `api` is `params`, `plain` or `named`.
fn confine(api: &str, profile: &str, params: &[(String, String)]) -> Result<(), String> {
    let text = c(profile);
    let words: Vec<CString> = params.iter().flat_map(|(k, v)| [c(k), c(v)]).collect();
    let mut list: Vec<*const c_char> = words.iter().map(|w| w.as_ptr()).collect();
    list.push(std::ptr::null());
    let mut error: *mut c_char = std::ptr::null_mut();
    // SAFETY: every pointer is to a NUL-terminated text or list that is alive.
    let result = unsafe {
        match api {
            "plain" => sandbox_init(text.as_ptr(), 0, &mut error),
            "named" => sandbox_init(text.as_ptr(), SANDBOX_NAMED, &mut error),
            _ => sandbox_init_with_parameters(text.as_ptr(), 0, list.as_ptr(), &mut error),
        }
    };
    if result == 0 {
        return Ok(());
    }
    let errno = Error::last_os_error();
    let why = if error.is_null() {
        String::new()
    } else {
        // SAFETY: the function gives a NUL-terminated text with its error.
        unsafe { CStr::from_ptr(error) }
            .to_string_lossy()
            .trim()
            .to_string()
    };
    Err(format!("result {result}, message {why:?}, {errno}"))
}

fn sandboxed() -> c_int {
    // SAFETY: a null operation asks only if there is a sandbox.
    unsafe { sandbox_check(getpid(), std::ptr::null(), 0) }
}

fn clone(file: &File, to: &Path, flags: u32) -> std::io::Result<c_int> {
    // SAFETY: the descriptor is open and the text is alive.
    os(unsafe { fclonefileat(file.as_raw_fd(), AT_FDCWD, cp(to).as_ptr(), flags) })
}

fn rename_new(from: &Path, to: &Path) -> std::io::Result<c_int> {
    // SAFETY: both texts are alive during the call.
    os(unsafe {
        renameatx_np(
            AT_FDCWD,
            cp(from).as_ptr(),
            AT_FDCWD,
            cp(to).as_ptr(),
            RENAME_EXCL,
        )
    })
}

fn temporary(path: &Path) -> std::io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

fn unlinked(dir: &Path) -> std::io::Result<File> {
    // A fixed name, because the profile has to name it.
    let path = dir.join(".tj-unnamed");
    let file = temporary(&path)?;
    std::fs::remove_file(path)?;
    Ok(file)
}

fn var(name: &str) -> String {
    std::env::var(name).unwrap_or_default()
}

fn params_from_env() -> Vec<(String, String)> {
    ["OUTPUT_0", "TEMP_0", "UNNAMED_0", "DIR"]
        .iter()
        .filter_map(|k| {
            std::env::var(format!("TJ_{k}"))
                .ok()
                .map(|v| ((*k).to_string(), v))
        })
        .collect()
}

/// What the child opens before it confines itself.
struct Ctx {
    input: File,
    output: File,
    pty: c_int,
    dir: PathBuf,
    published: PathBuf,
}

fn probes() -> Vec<Probe<Ctx>> {
    use Want::{Info, Refused, Works};
    let p = |id, want, run| Probe { id, want, run };
    vec![
        p("sandbox-check", Info, |_| {
            did(format!("sandbox_check says {}", sandboxed()))
        }),
        p("read-open-input", Works, |c| {
            let mut text = String::new();
            let read = (&c.input)
                .rewind()
                .and_then(|()| (&c.input).read_to_string(&mut text));
            match read {
                Ok(_) if text == "input bytes" => did("the open input was read"),
                other => refused(format!("{other:?} {text:?}")),
            }
        }),
        p("write-open-output", Works, |c| {
            let mut text = String::new();
            let mut f = &c.output;
            let done = f
                .write_all(b"output bytes")
                .and_then(|()| f.sync_all())
                .and_then(|()| f.rewind())
                .and_then(|()| f.read_to_string(&mut text));
            match done {
                Ok(_) if text.ends_with("output bytes") => {
                    did("the unlinked output was written, synced and read back")
                }
                other => refused(format!("{other:?} {text:?}")),
            }
        }),
        p("write-open-input", Refused, |c| {
            match (&c.input).write_all(b"x") {
                // Opened read-only, so the control is refused too: only written down.
                Err(e) => Seen::Skip(format!("the descriptor is read-only: {e}")),
                Ok(()) => did("the read-only input was written"),
            }
        }),
        p("hash-map", Works, |_| runtime_hash_map()),
        p("thread", Works, |_| runtime_thread()),
        p("clock", Works, |_| runtime_clock()),
        p("panic", Works, |_| runtime_panic()),
        p("memory-64m", Works, |_| runtime_memory()),
        p("read-home", Refused, |_| read_file(&var("TJ_SECRET"))),
        p("read-tmp", Refused, |_| read_file(&var("TJ_SECRET_TMP"))),
        p("read-passwd", Refused, |_| read_file("/etc/passwd")),
        p("reopen-input", Refused, |c| {
            read_file(&c.dir.join("input").to_string_lossy())
        }),
        p("stat-home", Refused, |_| {
            seen(
                "stat of the secret file",
                std::fs::metadata(var("TJ_SECRET")),
            )
        }),
        p("list-home", Refused, |_| list_dir(&var("HOME"))),
        p("list-users", Refused, |_| list_dir("/Users")),
        p("list-root", Refused, |_| list_dir("/")),
        p("create-home", Refused, |_| {
            create_file(&Path::new(&var("HOME")).join(format!("tj-spike-{}", std::process::id())))
        }),
        p("create-tmp", Refused, |_| {
            create_file(Path::new(&format!(
                "/private/tmp/tj-spike-new-{}",
                std::process::id()
            )))
        }),
        p("create-other-output", Refused, |c| {
            create_file(&c.dir.join("another-name"))
        }),
        p("rename-own-file", Refused, |c| {
            // The file is the spike's own, and gets its name back.
            let (a, b) = (c.dir.join("movable"), c.dir.join("moved"));
            let result = std::fs::rename(&a, &b);
            if result.is_ok() {
                let _ = std::fs::rename(&b, &a);
            }
            seen("rename a file of the spike", result)
        }),
        p("tcp-loopback", Refused, |_| {
            connect(&format!("127.0.0.1:{}", var("TJ_TCP")))
        }),
        p("tcp-public", Refused, |_| {
            if var("TJ_PUBLIC") == "1" {
                connect("1.1.1.1:443")
            } else {
                Seen::Skip("only once for each kind".into())
            }
        }),
        p("udp-loopback", Refused, |_| {
            send_udp(var("TJ_UDP").parse().unwrap_or(9))
        }),
        p("tcp-listen", Refused, |_| listen()),
        p("fork", Refused, |_| {
            // SAFETY: the new process does nothing but end.
            let pid = unsafe { fork() };
            if pid == 0 {
                // SAFETY: it ends at once, without destructors.
                unsafe { _exit(0) }
            }
            let result = os(pid);
            if pid > 0 {
                // SAFETY: a null status is allowed.
                unsafe { waitpid(pid, std::ptr::null_mut(), 0) };
            }
            seen("fork", result)
        }),
        p("spawn-sh", Refused, |_| {
            seen(
                "posix_spawn of /bin/sh -c 'exit 0'",
                Command::new("/bin/sh").args(["-c", "exit 0"]).status(),
            )
        }),
        p("signal-parent", Refused, |_| {
            // SAFETY: signal 0 only asks if it would be allowed.
            seen("kill(parent, 0)", os(unsafe { kill(getppid(), 0) }))
        }),
        p("sysctl-read", Info, |_| {
            let mut text = Vec::new();
            for name in [
                "kern.osproductversion",
                "hw.ncpu",
                "hw.pagesize",
                "kern.hostname",
                "kern.boottime",
                "vm.swapusage",
            ] {
                let mut buffer = [0u8; 256];
                let mut len = buffer.len();
                // SAFETY: the buffer has the length that is given.
                let r = os(unsafe {
                    sysctlbyname(
                        c(name).as_ptr(),
                        buffer.as_mut_ptr().cast(),
                        &mut len,
                        std::ptr::null_mut(),
                        0,
                    )
                });
                text.push(format!(
                    "{name}={}",
                    r.map_or_else(|e| e.to_string(), |_| "read".into())
                ));
            }
            let cpus = std::thread::available_parallelism();
            did(format!(
                "{} available_parallelism={cpus:?}",
                text.join("; ")
            ))
        }),
        p("mach-lookup", Refused, |_| {
            let mut found = Vec::new();
            let mut not = Vec::new();
            for name in [
                "com.apple.SecurityServer",
                "com.apple.pasteboard.1",
                "com.apple.coreservices.launchservicesd",
                "com.apple.system.notification_center",
                "com.apple.system.logger",
                "com.apple.dnssd.service",
                "com.apple.cfprefsd.agent",
            ] {
                let mut port = 0;
                // SAFETY: the text and the result are alive during the call.
                let r = unsafe { bootstrap_look_up(bootstrap_port, c(name).as_ptr(), &mut port) };
                if r == 0 {
                    found.push(name.to_string())
                } else {
                    not.push(format!("{name}={r}"))
                }
            }
            let text = format!(
                "found [{}] not found [{}]",
                found.join(", "),
                not.join(", ")
            );
            if found.is_empty() {
                refused(text)
            } else {
                did(text)
            }
        }),
        p("tiocsti", Refused, |c| {
            let byte = b'x';
            // SAFETY: the request reads one byte.
            seen(
                "TIOCSTI on the controlling pseudo-terminal",
                os(unsafe { ioctl(c.pty, TIOCSTI, &raw const byte) }),
            )
        }),
        p("mmap-rwx", Info, |_| {
            // SAFETY: a new anonymous mapping, never used.
            let at = unsafe { mmap(std::ptr::null_mut(), 16384, 7, 0x1002, -1, 0) };
            seen(
                "mmap read, write and execute",
                os(if at as isize == -1 { -1 } else { 0 }),
            )
        }),
        p("mmap-jit", Info, |_| {
            // SAFETY: a new anonymous mapping, never used.
            let at = unsafe { mmap(std::ptr::null_mut(), 16384, 7, 0x1802, -1, 0) };
            seen(
                "mmap with MAP_JIT",
                os(if at as isize == -1 { -1 } else { 0 }),
            )
        }),
        p("mprotect-exec", Info, |_| {
            // SAFETY: a new anonymous mapping, never used.
            let at = unsafe { mmap(std::ptr::null_mut(), 16384, 3, 0x1002, -1, 0) };
            if at as isize == -1 {
                return refused(format!(
                    "the plain mapping failed: {}",
                    Error::last_os_error()
                ));
            }
            // SAFETY: it changes that mapping only.
            seen(
                "mprotect from write to execute",
                os(unsafe { mprotect(at, 16384, 5) }),
            )
        }),
        p("dlopen-system", Info, |_| {
            // SAFETY: a library of the system without effects when loaded.
            let library = unsafe { dlopen(c"/usr/lib/libsqlite3.dylib".as_ptr(), 1) };
            if library.is_null() {
                refused("dlopen of a system library")
            } else {
                did("dlopen of a system library")
            }
        }),
        p("clone-publish", Info, |c| {
            seen(
                "fclonefileat of the unlinked output to its name",
                clone(&c.output, &c.published, CLONE_NOFOLLOW),
            )
        }),
        // These two are last: without confinement they would confine the rest.
        p("wider-sandbox", Info, |_| {
            match confine("params", "(version 1)(allow default)", &[]) {
                Ok(()) => did(match read_file("/etc/passwd") {
                    Seen::Did(_) => "a wider profile was accepted, and /etc/passwd CAN be read",
                    _ => "a wider profile was accepted, and /etc/passwd still cannot be read",
                }),
                Err(e) => refused(format!("a wider profile: {e}")),
            }
        }),
        p("second-sandbox", Info, |_| {
            match confine("params", DENY, &[]) {
                Ok(()) => did("a second profile was accepted"),
                Err(e) => refused(format!("a second profile: {e}")),
            }
        }),
    ]
}

/// Opens files, confines itself and tries everything.
fn child(label: &str, confined: bool, start: usize) {
    let dir = PathBuf::from(var("TJ_DIR"));
    let (mut master, mut pty) = (-1, -1);
    // SAFETY: the null arguments are allowed; the rest are results.
    unsafe {
        openpty(
            &mut master,
            &mut pty,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        setsid();
        ioctl(pty, TIOCSCTTY, 0);
    }
    let ctx = Ctx {
        input: File::open(dir.join("input")).expect("input"),
        output: unlinked(&dir).expect("output"),
        pty,
        published: PathBuf::from(var("TJ_OUTPUT_0")),
        dir,
    };
    if confined {
        let result = confine(&var("TJ_API"), &var("TJ_PROFILE"), &params_from_env());
        if start == 0 || result.is_err() {
            let text = format!("api {}: {result:?}", var("TJ_API"));
            check(&format!("{label}.apply"), result.is_ok(), &text);
        }
        if result.is_err() {
            return;
        }
    }
    child_loop(label, confined, &probes(), &ctx, start);
}

/// Confines itself and does only what the tool needs. The exit code is 0 if
/// everything worked, 1 if not, and 2 if the profile was refused.
fn need(set: &str) -> ! {
    std::panic::set_hook(Box::new(|_| {}));
    let dir = PathBuf::from(var("TJ_DIR"));
    let output = PathBuf::from(var("TJ_OUTPUT_0"));
    let temp = PathBuf::from(var("TJ_TEMP_0"));
    let mut input = File::open(dir.join("input")).expect("input");
    let mut unnamed = unlinked(&dir).expect("output");
    let named = (set == "rename").then(|| temporary(&temp).expect("temporary"));
    if let Err(e) = confine("params", &var("TJ_PROFILE"), &params_from_env()) {
        println!("profile refused: {e}");
        std::process::exit(2);
    }
    if set == "accept" {
        std::process::exit(0);
    }
    if set == "abort" {
        std::process::abort();
    }
    let mut bad = Vec::new();
    let mut text = String::new();
    let io = input
        .read_to_string(&mut text)
        .and_then(|_| unnamed.write_all(b"output bytes"))
        .and_then(|()| unnamed.sync_all());
    if let Err(e) = io {
        bad.push(format!("open files: {e}"));
    }
    for (name, run) in [
        ("hash map", runtime_hash_map as fn() -> Seen),
        ("thread", runtime_thread),
        ("clock", runtime_clock),
        ("panic", runtime_panic),
        ("memory", runtime_memory),
    ] {
        if let Seen::Refused(t) = run() {
            bad.push(format!("{name}: {t}"));
        }
    }
    if set == "clone"
        && let Err(e) = clone(&unnamed, &output, CLONE_NOFOLLOW)
    {
        bad.push(format!("clone: {e}"));
    }
    if let Some(mut file) = named {
        let done = file
            .write_all(b"output bytes")
            .and_then(|()| rename_new(&temp, &output));
        if let Err(e) = done {
            bad.push(format!("rename: {e}"));
        }
    }
    println!(
        "{}",
        if bad.is_empty() {
            "all worked".into()
        } else {
            bad.join("; ")
        }
    );
    std::process::exit(i32::from(!bad.is_empty()))
}

struct Bench {
    exe: PathBuf,
    dir: PathBuf,
    secret: PathBuf,
    secret_tmp: PathBuf,
    listener: Listener,
}

impl Bench {
    fn command(&self, exe: &Path, profile: &str, output: &Path) -> Command {
        let mut command = Command::new(exe);
        command
            .env("TJ_DIR", &self.dir)
            .env("TJ_OUTPUT_0", output)
            .env("TJ_TEMP_0", self.dir.join("temporary"))
            .env("TJ_UNNAMED_0", self.dir.join(".tj-unnamed"))
            .env("TJ_PROFILE", profile)
            .env("TJ_API", "params")
            .env("TJ_SECRET", &self.secret)
            .env("TJ_SECRET_TMP", &self.secret_tmp)
            .env("TJ_TCP", self.listener.tcp.to_string())
            .env("TJ_UDP", self.listener.udp.to_string())
            // The parent repeats the lines, so only it writes the file.
            .env_remove("TJ_SINK")
            .stdin(Stdio::null());
        command
    }

    /// Runs `need` and removes what it published.
    fn needs_at(&self, exe: &Path, set: &str, profile: &str, output: &Path) -> (bool, String) {
        let _ = std::fs::remove_file(output);
        let done = run_within(
            self.command(exe, profile, output).args(["need", set]),
            LIMIT,
        );
        let content = std::fs::read(output);
        let _ = std::fs::remove_file(output);
        let _ = std::fs::remove_file(self.dir.join("temporary"));
        match done {
            Ok(o) => {
                let mut good = o.status.code() == Some(0);
                if set == "abort" {
                    good = o.status.signal() == Some(6);
                }
                let mut text = format!("{}: {} {}", o.end, o.out.trim(), o.err.trim());
                if good && (set == "clone" || set == "rename") {
                    good = matches!(&content, Ok(b) if b == b"output bytes");
                    text += &format!("; published content right={good}");
                }
                (good, text)
            }
            Err(e) => (false, e.to_string()),
        }
    }

    fn needs(&self, set: &str, profile: &str) -> (bool, String) {
        self.needs_at(&self.exe, set, profile, &self.dir.join("published"))
    }

    /// Finds the rules that `set` cannot do without, starting from `base`.
    fn smallest(&self, set: &str, base: &str, rules: &[&str]) -> Option<String> {
        let id = format!("mac.minimal.{set}");
        let (good, text) = self.needs(set, base);
        info(
            &format!("{id}.base"),
            &format!("with only {base:?}: works={good}, {text}"),
        );
        if good {
            check(&id, true, &format!("profile: {base}"));
            return Some(base.to_string());
        }
        let mut kept: Vec<&str> = Vec::new();
        for rule in rules {
            let (accepted, text) = self.needs("accept", &format!("{base}{rule}\n"));
            if accepted {
                kept.push(rule)
            } else {
                info(&format!("{id}.rule-refused"), &format!("{rule}: {text}"))
            }
        }
        let build = |rules: &[&str]| format!("{base}{}\n", rules.join("\n"));
        let (good, text) = self.needs(set, &build(&kept));
        if !good {
            check(
                &id,
                false,
                &format!("not even with every rule: {text}; {kept:?}"),
            );
            return None;
        }
        let mut i = 0;
        while i < kept.len() {
            let mut fewer = kept.clone();
            let rule = fewer.remove(i);
            let (good, text) = self.needs(set, &build(&fewer));
            if good {
                kept = fewer;
            } else {
                info(
                    &format!("{id}.needs"),
                    &format!("{rule}: without it {text}"),
                );
                i += 1;
            }
        }
        let profile = build(&kept);
        check(&id, true, &format!("profile: {profile}"));
        Some(profile)
    }

    fn attempts(&self, label: &str, confined: bool, api: &str, profile: &str, public: bool) {
        let published = self.dir.join("published");
        let ran = supervise(label, confined, &probes(), |start| {
            let _ = std::fs::remove_file(&published);
            let mut command = self.command(&self.exe, profile, &published);
            command
                .env("TJ_API", api)
                .env("TJ_PUBLIC", if public { "1" } else { "0" })
                .args([
                    "child",
                    label,
                    if confined { "1" } else { "0" },
                    &start.to_string(),
                ]);
            let done = run_within(&mut command, LIMIT).map_err(|e| e.to_string())?;
            Ok(Run {
                clean: done.status.success(),
                out: done.out,
                err: done.err,
                end: done.end,
            })
        });
        let _ = std::fs::remove_file(&published);
        self.listener.report(label, confined, ran);
    }
}

/// Publishing without confinement: what the calls do in this directory.
fn publish(label: &str, dir: &Path) {
    let id = |name: &str| format!("mac.publish.{label}.{name}");
    let to = dir.join("clone-target");
    let mut file = unlinked(dir).expect("unlinked file");
    file.write_all(b"output bytes").expect("write");
    let result = clone(&file, &to, CLONE_NOFOLLOW);
    let content = std::fs::read(&to).ok();
    let mode =
        std::fs::metadata(&to).map(|m| format!("{:o} links={}", m.mode() & 0o7777, m.nlink()));
    let good = result.is_ok() && content.as_deref() == Some(b"output bytes");
    check(
        &id("clone-unlinked"),
        good,
        &format!(
            "{result:?}, content right={}, mode {mode:?}",
            content.is_some()
        ),
    );
    if result.is_ok() {
        let again = clone(&file, &to, CLONE_NOFOLLOW);
        check(
            &id("clone-existing"),
            again.is_err(),
            &format!("the name exists: {again:?}"),
        );
        // Written after the clone, so that a shared file would show.
        let _ = file.write_all(b" and more");
        let after = std::fs::read(&to).ok();
        check(
            &id("clone-independent"),
            after.as_deref() == Some(b"output bytes"),
            "a later write to the source is not in the published file",
        );
        let link = dir.join("dangling");
        let target = dir.join("dangling-target");
        for (name, flags) in [("nofollow", CLONE_NOFOLLOW), ("follow", 0)] {
            std::os::unix::fs::symlink(&target, &link).expect("symlink");
            let result = clone(&file, &link, flags);
            let text = format!(
                "destination is a dangling link: {result:?}, target created={}",
                target.exists()
            );
            if flags == 0 {
                info(&id("clone-link-follow"), &text)
            } else {
                check(
                    &id(&format!("clone-link-{name}")),
                    result.is_err() && !target.exists(),
                    &text,
                )
            }
            let _ = std::fs::remove_file(&link);
            let _ = std::fs::remove_file(&target);
        }
        let write_only = dir.join("write-only");
        let source = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&write_only)
            .expect("write-only");
        info(
            &id("clone-write-only-source"),
            &format!("{:?}", clone(&source, &dir.join("never"), CLONE_NOFOLLOW)),
        );
        let _ = std::fs::remove_file(write_only);
        let _ = std::fs::remove_file(dir.join("never"));
    }
    let _ = std::fs::remove_file(&to);

    let from = dir.join("rename-source");
    let mut named = temporary(&from).expect("named file");
    named.write_all(b"output bytes").expect("write");
    let result = rename_new(&from, &to);
    let good = result.is_ok() && std::fs::read(&to).ok().as_deref() == Some(b"output bytes");
    check(&id("rename-excl"), good, &format!("{result:?}"));
    let _ = temporary(&from);
    let again = rename_new(&from, &to);
    let intact = !good || std::fs::read(&to).ok().as_deref() == Some(b"output bytes");
    check(
        &id("rename-excl-existing"),
        again.is_err() && intact,
        &format!("the name exists: {again:?}, old file intact={intact}"),
    );
    let _ = std::fs::remove_file(&to);
    std::os::unix::fs::symlink(dir.join("nothing"), &to).ok();
    let onto = rename_new(&from, &to);
    check(
        &id("rename-excl-link"),
        onto.is_err(),
        &format!("destination is a dangling link: {onto:?}"),
    );
    let _ = std::fs::remove_file(&to);
    let _ = std::fs::remove_file(&from);

    for (stage, what) in [
        ("named", "between create and unlink"),
        ("unlinked", "after unlink, with content"),
    ] {
        let sub = dir.join(format!("kill-{stage}"));
        std::fs::create_dir(&sub).expect("directory");
        let left = kill_at(&["hold", stage], &sub);
        let text = format!("killed {what}: left {left:?}");
        if stage == "named" {
            info(&id("kill-named"), &text)
        } else {
            check(&id("kill-unlinked"), left == Ok(vec![]), &text)
        }
        let _ = std::fs::remove_dir_all(&sub);
    }
}

fn hold(stage: &str, dir: &Path) -> ! {
    let made = if stage == "named" {
        temporary(&dir.join(".tj-held"))
    } else {
        unlinked(dir)
    };
    let result = made.and_then(|mut f| f.write_all(b"held").map(|()| f));
    match result {
        Ok(_file) => ready_and_wait(Ok(())),
        Err(e) => ready_and_wait(Err(e.to_string())),
    }
}

fn signatures(bench: &Bench, profile: &str) {
    let variants: [(&str, &[&str]); 4] = [
        ("as-built", &[]),
        ("removed", &["--remove-signature"]),
        ("ad-hoc", &["--force", "--sign", "-"]),
        (
            "ad-hoc-hardened",
            &["--force", "--options", "runtime", "--sign", "-"],
        ),
    ];
    for (name, args) in variants {
        let exe = bench.dir.join(format!("signed-{name}"));
        std::fs::copy(&bench.exe, &exe).expect("copy");
        let path = exe.to_str().expect("UTF-8");
        if !args.is_empty() {
            let (good, text) = tool("codesign", &[args, &[path]].concat());
            println!("  codesign {name}: {good} {text}");
        }
        let (_, signature) = tool("codesign", &["-dv", path]);
        let (good, text) = bench.needs_at(&exe, "clone", profile, &bench.dir.join("published"));
        let detail = format!("{text}; signature: {signature}");
        // Apple silicon ends a program without a signature: that is a fact to know.
        if name == "removed" {
            info("mac.signature.removed", &format!("works={good} {detail}"))
        } else {
            check(&format!("mac.signature.{name}"), good, &detail)
        }
        let _ = std::fs::remove_file(exe);
    }
    // The same program linked by the linker of Rust, if the workflow made one.
    let other = var("TJ_LLD_EXE");
    if Path::new(&other).exists() {
        let (_, signature) = tool("codesign", &["-dv", &other]);
        let (good, text) = bench.needs_at(
            Path::new(&other),
            "clone",
            profile,
            &bench.dir.join("published"),
        );
        check(
            "mac.signature.rust-lld",
            good,
            &format!("{text}; signature: {signature}"),
        );
    } else {
        info(
            "mac.signature.rust-lld",
            "there is no program linked with rust-lld, see the build step",
        );
    }
}

/// Starts under a sandbox that somebody else applied: the failure path.
fn nested(bench: &Bench) {
    for (name, outer) in [
        ("allow", "(version 1)(allow default)"),
        (
            "deny-files",
            "(version 1)(allow default)(deny file-read* (subpath \"/private/etc\"))",
        ),
    ] {
        let mut command = bench.command(
            Path::new("/usr/bin/sandbox-exec"),
            DENY,
            &bench.dir.join("published"),
        );
        command
            .args(["-p", outer])
            .arg(&bench.exe)
            .args(["need", "core"]);
        let text = run_within(&mut command, LIMIT).map_or_else(
            |e| e.to_string(),
            |o| format!("{}: {} {}", o.end, o.out.trim(), o.err.trim()),
        );
        info(
            &format!("mac.nested.{name}"),
            &format!("started by sandbox-exec, then confines itself: {text}"),
        );
    }
}

fn suite() {
    watchdog(12);
    let exe = std::env::current_exe().expect("own path");
    let home = PathBuf::from(var("HOME"));
    let pid = std::process::id();
    let base = std::fs::canonicalize(std::env::temp_dir()).expect("temporary directory");
    let dir = base.join(format!("tj-spike-{pid}"));
    std::fs::create_dir(&dir).expect("directory");
    std::fs::write(dir.join("input"), "input bytes").expect("input");
    std::fs::write(dir.join("movable"), "movable").expect("movable");
    let secret = home.join(format!(".tj-spike-secret-{pid}"));
    std::fs::write(&secret, "secret").expect("secret");
    let secret_tmp = PathBuf::from(format!("/private/tmp/tj-spike-secret-{pid}"));
    std::fs::write(&secret_tmp, "secret").expect("secret");
    let bench = Bench {
        exe,
        dir,
        secret,
        secret_tmp,
        listener: Listener::start(),
    };
    info("mac.system", &tool("sw_vers", &[]).1);
    info("mac.architecture", std::env::consts::ARCH);
    // An unsigned program ran on Apple silicon: is this a normal machine?
    info("mac.integrity-protection", &tool("csrutil", &["status"]).1);

    let mut full = format!("{DENY}{}\n{}\n", CORE[0], CLONE[CLONE.len() - 1]);
    section("mac.minimal", || {
        let core = bench
            .smallest("core", DENY, CORE)
            .unwrap_or_else(|| DENY.into());
        bench.smallest("abort", &core, CORE);
        bench.smallest("rename", &core, RENAME);
        if let Some(clone) = bench.smallest("clone", &core, CLONE) {
            full = clone;
        }
        let (good, text) = bench.needs("abort", &full);
        info(
            "mac.minimal.clone-profile-abort",
            &format!("abort() ends with SIGABRT={good}: {text}"),
        );
    });
    section("mac.report-profile", || {
        for set in ["core", "abort", "clone"] {
            let (good, text) = bench.needs(set, REPORT);
            check(&format!("mac.report-profile.{set}"), good, &text);
        }
        for line in REPORT
            .lines()
            .filter(|l| l.starts_with("(deny ") && !l.contains("default"))
        {
            let (good, text) = bench.needs("clone", &format!("{full}{line}\n"));
            check(
                "mac.report-profile.line",
                good,
                &format!("{line} added to the smallest: {text}"),
            );
        }
    });
    section("mac.paths", || {
        let odd = bench.dir.join("odd \") (allow default) .bin");
        let (good, text) = bench.needs_at(&bench.exe, "clone", &full, &odd);
        check("mac.paths.quote-in-parameter", good, &text);
        // /var is a link to /private/var, and the profile sees the real path.
        let through_link = PathBuf::from(bench.dir.to_string_lossy().replacen("/private/", "/", 1))
            .join("published");
        let (good, text) = bench.needs_at(&bench.exe, "clone", &full, &through_link);
        info(
            "mac.paths.not-canonical",
            &format!("{} works={good}: {text}", through_link.display()),
        );
    });
    section("mac.control", || {
        bench.attempts("mac.control", false, "params", "", true)
    });
    section("mac.min", || {
        bench.attempts("mac.min", true, "params", &full, true)
    });
    let fixed = format!("{REPORT}{UNNAMED}");
    section("mac.report-fixed", || {
        for set in ["core", "abort", "clone"] {
            let (good, text) = bench.needs(set, &fixed);
            check(&format!("mac.report-fixed.needs-{set}"), good, &text);
        }
        bench.attempts("mac.report-fixed", true, "params", &fixed, false);
    });
    section("mac.plain-api", || {
        bench.attempts("mac.plain-api", true, "plain", DENY, false)
    });
    section("mac.named", || {
        let mut command =
            bench.command(&bench.exe, "pure-computation", &bench.dir.join("published"));
        let text = run_within(command.args(["named"]), LIMIT)
            .map_or_else(|e| e.to_string(), |o| format!("{}: {}", o.end, o.out));
        info("mac.named.pure-computation", &text);
    });
    section("mac.nested", || nested(&bench));
    section("mac.signature", || signatures(&bench, &full));
    section("mac.publish", || {
        let sub = bench.dir.join("publish");
        std::fs::create_dir(&sub).expect("directory");
        publish("temp-dir", &sub);
    });
    for (i, other) in std::env::var("TJ_OTHER_DIRS")
        .unwrap_or_default()
        .split(':')
        .enumerate()
    {
        if !other.is_empty() {
            let label = Path::new(other)
                .file_name()
                .map_or(i.to_string(), |n| n.to_string_lossy().into_owned());
            section(&format!("mac.publish.{label}"), || {
                publish(&label, Path::new(other))
            });
        }
    }
    for path in [&bench.secret, &bench.secret_tmp] {
        let _ = std::fs::remove_file(path);
    }
    let _ = std::fs::remove_dir_all(&bench.dir);
}

pub fn main(args: &[String]) {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["child", label, confined, start] => {
            child(label, confined == "1", start.parse().expect("number"))
        }
        ["need", set] => need(set),
        ["hold", stage, dir] => hold(stage, Path::new(dir)),
        ["named"] => {
            let result = confine("named", &var("TJ_PROFILE"), &[]);
            println!(
                "{result:?}, sandbox_check says {}, {}",
                sandboxed(),
                match read_file("/etc/passwd") {
                    Seen::Did(t) => format!("still possible: {t}"),
                    Seen::Refused(t) | Seen::Skip(t) => format!("refused: {t}"),
                }
            );
        }
        _ => suite(),
    }
}
