//! @file win.rs
//! @brief What an AppContainer child of this same program can start with, do
//!        and not do, and how to publish an output file by its handle.
//! @author Santiago Caicedo
//! @date 2026-12-29
//! @copyright Apache-2.0
use crate::common::*;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{Receiver, channel};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Networking::WinSock::{WSADATA, WSAStartup};
use windows_sys::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW, ConvertSidToStringSidW,
    ConvertStringSidToSidW, GetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT,
};
use windows_sys::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeleteAppContainerProfile, DeriveAppContainerSidFromAppContainerName,
};
use windows_sys::Win32::Security::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Console::*;
use windows_sys::Win32::System::Diagnostics::Debug::{
    SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode,
};
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Pipes::{CreateNamedPipeW, CreatePipe};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Services::{
    CloseServiceHandle, OpenSCManagerW, SC_MANAGER_CONNECT,
};
use windows_sys::Win32::System::Threading::*;

const PACKAGE: &str = "tailjump.spike";

// The bits of PROCESS_CREATION_MITIGATION_POLICY_*, from winbase.h: the crate
// only has the first three.
const MITIGATIONS: &[(&str, u64)] = &[
    ("dep", 1),
    ("force-relocate", 1 << 8),
    ("heap-terminate", 1 << 12),
    ("bottom-up-aslr", 1 << 16),
    ("high-entropy-aslr", 1 << 20),
    ("strict-handles", 1 << 24),
    ("win32k-off", 1 << 28),
    ("extension-points-off", 1 << 32),
    ("no-dynamic-code", 1 << 36),
    ("no-remote-images", 1 << 52),
    ("no-low-label-images", 1 << 56),
    ("prefer-system32", 1 << 60),
];
/// Microsoft-signed images only, at creation. The program itself is unsigned,
/// so this is expected to stop it.
const SIGNED_ONLY: u64 = 1 << 44;
const FILE_DISPOSITION_ON_CLOSE: u32 = 8;
const SE_GROUP_ENABLED: u32 = 4;
const MEMORY_LIMIT: usize = 512 << 20;

fn all_mitigations() -> u64 {
    MITIGATIONS.iter().map(|(_, bit)| bit).sum()
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn explain(code: u32) -> String {
    format!(
        "error {code} {}",
        std::io::Error::from_raw_os_error(code.cast_signed())
    )
}

fn last() -> String {
    // SAFETY: it only reads a value of this thread.
    explain(unsafe { GetLastError() })
}

/// The result of a call that returns zero and sets the last error.
fn ok(what: &str, result: i32) -> Result<(), String> {
    if result == 0 {
        Err(format!("{what}: {}", last()))
    } else {
        Ok(())
    }
}

fn valid(what: &str, handle: HANDLE) -> Result<HANDLE, String> {
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        Err(format!("{what}: {}", last()))
    } else {
        Ok(handle)
    }
}

fn close(handle: HANDLE) {
    // SAFETY: the callers own the handle and do not use it again.
    unsafe { CloseHandle(handle) };
}

/// Reports a call that gave a handle, and closes it.
fn seen_handle(what: &str, handle: HANDLE) -> Seen {
    match valid(what, handle) {
        Ok(h) => {
            close(h);
            did(what)
        }
        Err(e) => refused(e),
    }
}

fn from_wide(at: *const u16) -> String {
    let mut len = 0;
    // SAFETY: the callers give a NUL-terminated text of the system.
    let text = unsafe {
        while *at.add(len) != 0 {
            len += 1;
        }
        std::slice::from_raw_parts(at, len)
    };
    String::from_utf16_lossy(text)
}

fn sid_text(sid: PSID) -> String {
    let mut text = null_mut();
    // SAFETY: the SID is valid, and the text is freed once.
    unsafe {
        if ConvertSidToStringSidW(sid, &mut text) == 0 {
            return last();
        }
        let result = from_wide(text);
        LocalFree(text.cast());
        result
    }
}

fn package_sid(name: &str) -> Result<PSID, String> {
    let mut sid = null_mut();
    // SAFETY: the name is alive and the result is a place for a pointer.
    let r = unsafe { DeriveAppContainerSidFromAppContainerName(wide(name).as_ptr(), &mut sid) };
    if r < 0 {
        Err(format!("DeriveAppContainerSidFromAppContainerName: {r:#x}"))
    } else {
        Ok(sid)
    }
}

/// The SID of a named capability. It is not freed: the program is short.
fn capability(name: &str) -> Result<PSID, String> {
    let (mut groups, mut sids) = (null_mut(), null_mut());
    let (mut group_count, mut sid_count) = (0, 0);
    // SAFETY: the name is alive, and the results are two lists of SIDs.
    unsafe {
        let r = DeriveCapabilitySidsFromName(
            wide(name).as_ptr(),
            &mut groups,
            &mut group_count,
            &mut sids,
            &mut sid_count,
        );
        ok("DeriveCapabilitySidsFromName", r)?;
        if sid_count == 0 {
            Err("no capability SID".into())
        } else {
            Ok(*sids)
        }
    }
}

/// The access list of a file or directory, as text.
fn acl(path: &Path) -> String {
    let path = wide(&path.to_string_lossy());
    let mut descriptor = null_mut();
    let mut text = null_mut();
    // SAFETY: the results are places for pointers, and each is freed once.
    unsafe {
        let r = GetNamedSecurityInfoW(
            path.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
            &mut descriptor,
        );
        if r != 0 {
            return explain(r);
        }
        let r = ConvertSecurityDescriptorToStringSecurityDescriptorW(
            descriptor,
            SDDL_REVISION_1,
            DACL_SECURITY_INFORMATION,
            &mut text,
            null_mut(),
        );
        let result = if r == 0 { last() } else { from_wide(text) };
        LocalFree(text.cast());
        LocalFree(descriptor);
        result
    }
}

fn file_system(path: &Path) -> String {
    let root: String = path.to_string_lossy().chars().take(3).collect();
    let mut name = [0u16; 64];
    // SAFETY: the null arguments are allowed and the buffer has the length given.
    let r = unsafe {
        GetVolumeInformationW(
            wide(&root).as_ptr(),
            null_mut(),
            0,
            null_mut(),
            null_mut(),
            null_mut(),
            name.as_mut_ptr(),
            64,
        )
    };
    if r == 0 {
        last()
    } else {
        format!("{root} is {}", from_wide(name.as_ptr()))
    }
}

fn token_bytes(class: TOKEN_INFORMATION_CLASS, len: u32) -> Result<Vec<u64>, String> {
    let mut token = null_mut();
    let mut buffer = vec![0u64; 512];
    let mut used = 0;
    // SAFETY: the buffer is aligned for every structure and has the length given.
    unsafe {
        ok(
            "OpenProcessToken",
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token),
        )?;
        let r = GetTokenInformation(token, class, buffer.as_mut_ptr().cast(), len, &mut used);
        let result = ok("GetTokenInformation", r);
        CloseHandle(token);
        result?;
    }
    Ok(buffer)
}

// The classes that are one number want exactly its length.
fn token_number(class: TOKEN_INFORMATION_CLASS, len: u32) -> String {
    token_bytes(class, len).map_or_else(|e| e, |b| (b[0] as u32).to_string())
}

fn integrity() -> String {
    match token_bytes(TokenIntegrityLevel, 4096) {
        // SAFETY: the system wrote this structure there, with its SID after it.
        Ok(b) => sid_text(unsafe { (*b.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid }),
        Err(e) => e,
    }
}

fn token_text() -> String {
    format!(
        "appcontainer={} lpac={} capabilities={} elevated={} integrity={}",
        token_number(TokenIsAppContainer, 4),
        token_number(TokenIsLessPrivilegedAppContainer, 4),
        token_number(TokenCapabilities, 4096),
        token_number(TokenElevation, 4),
        integrity()
    )
}

fn open(path: &str, access: u32, share: u32, how: u32, flags: u32, inherit: bool) -> HANDLE {
    let security = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: inherit.into(),
    };
    // SAFETY: the text and the structure are alive during the call.
    unsafe {
        CreateFileW(
            wide(path).as_ptr(),
            access,
            share,
            &security,
            how,
            flags,
            null_mut(),
        )
    }
}

fn rewind(handle: HANDLE) {
    // SAFETY: moving the position of a file has no other effect.
    unsafe { SetFilePointerEx(handle, 0, null_mut(), FILE_BEGIN) };
}

fn write(handle: HANDLE, bytes: &[u8]) -> Result<(), String> {
    let mut done = 0;
    // SAFETY: the buffer has the length given.
    ok("WriteFile", unsafe {
        WriteFile(
            handle,
            bytes.as_ptr(),
            bytes.len() as u32,
            &mut done,
            null_mut(),
        )
    })
}

fn read(handle: HANDLE) -> Result<Vec<u8>, String> {
    let mut all = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        let mut done = 0;
        // SAFETY: the buffer has the length given.
        let r = unsafe { ReadFile(handle, buffer.as_mut_ptr(), 4096, &mut done, null_mut()) };
        if r == 0 {
            // SAFETY: it only reads a value of this thread.
            let code = unsafe { GetLastError() };
            return if code == ERROR_BROKEN_PIPE {
                Ok(all)
            } else {
                Err(explain(code))
            };
        }
        if done == 0 {
            return Ok(all);
        }
        all.extend_from_slice(&buffer[..done as usize]);
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Container {
    None,
    Plain,
    Lpac,
}

/// Chromium keeps LOCALAPPDATA "for App Container processes" when it filters
/// the environment, and without it every start of round 1 failed with error 2.
fn usual_environment() -> Vec<(&'static str, String)> {
    ["SystemRoot", "LOCALAPPDATA"]
        .map(|name| (name, var(name)))
        .into()
}

/// Who puts the process in the container.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Way {
    /// CreateProcessW, with the container in the attribute list.
    Attribute,
    /// CreateProcessAsUserW, with the token of the parent and the container in
    /// the attribute list.
    OwnToken,
    /// CreateProcessAsUserW, with a token that is already in the container.
    Token,
    /// The same, and the container in the attribute list too.
    TokenAndAttribute,
    /// The same as `Token`, with the mark of an LPAC written in the token.
    TokenMarked,
    /// The same as `Token`, made from a restricted token of the parent.
    TokenRestricted,
}

/// How a child is created.
#[derive(Clone)]
struct Recipe {
    container: Container,
    job: bool,
    mitigations: u64,
    child_policy: bool,
    directory: Option<String>,
    environment: Vec<(&'static str, String)>,
    capabilities: &'static [&'static str],
    /// Give no environment block, so that the child gets the parent's.
    inherit_environment: bool,
    /// The name that the SID of the container comes from.
    package: String,
    way: Way,
}

impl Recipe {
    fn bare(container: Container) -> Self {
        Self {
            container,
            job: false,
            mitigations: 0,
            child_policy: false,
            directory: None,
            environment: usual_environment(),
            capabilities: &[],
            inherit_environment: false,
            package: PACKAGE.into(),
            way: Way::Attribute,
        }
    }

    fn full(container: Container) -> Self {
        Self {
            job: true,
            mitigations: all_mitigations(),
            child_policy: true,
            ..Self::bare(container)
        }
    }
}

// The native form of the security attributes of a token, from the headers of
// the driver kit. The mark of an LPAC is one of them.
const LPAC_MARK: &str = "WIN://NOALLAPPPKG";
const TOKEN_SECURITY_ATTRIBUTES: i32 = 39;
const ATTRIBUTE_ADD: i32 = 2;

#[repr(C)]
struct NativeText {
    len: u16,
    capacity: u16,
    at: *const u16,
}

#[repr(C)]
struct NativeAttribute {
    name: NativeText,
    kind: u16,
    reserved: u16,
    flags: u32,
    count: u32,
    values: *const u64,
}

#[repr(C)]
struct NativeAttributes {
    version: u16,
    reserved: u16,
    count: u32,
    first: *const NativeAttribute,
}

#[repr(C)]
struct NativeChange {
    attributes: *const NativeAttributes,
    operations: *const i32,
}

fn system_function(library: &str, name: &core::ffi::CStr) -> Result<*const c_void, String> {
    // SAFETY: the names are alive, and the libraries are those of the system.
    unsafe {
        let library = LoadLibraryW(wide(library).as_ptr());
        if library.is_null() {
            return Err(format!("load the library of {name:?}: {}", last()));
        }
        GetProcAddress(library, name.as_ptr().cast())
            .map(|f| f as *const c_void)
            .ok_or_else(|| format!("find {name:?}: {}", last()))
    }
}

/// The names and numbers of the security attributes of a token.
fn token_attributes(token: HANDLE) -> Result<String, String> {
    type Query = extern "system" fn(HANDLE, i32, *mut c_void, u32, *mut u32) -> i32;
    let query = system_function("ntdll.dll", c"NtQueryInformationToken")?;
    let mut buffer = vec![0u64; 1024];
    let mut used = 0;
    // SAFETY: the signature is the documented one. The system writes the
    // structures in the buffer, with pointers to places of the same buffer.
    unsafe {
        let query: Query = std::mem::transmute(query);
        let r = query(
            token,
            TOKEN_SECURITY_ATTRIBUTES,
            buffer.as_mut_ptr().cast(),
            8192,
            &mut used,
        );
        if r < 0 {
            return Err(format!("NtQueryInformationToken: status {r:#x}"));
        }
        let all = &*buffer.as_ptr().cast::<NativeAttributes>();
        let mut texts = Vec::new();
        for i in 0..all.count as usize {
            let one = &*all.first.add(i);
            let name = std::slice::from_raw_parts(one.name.at, usize::from(one.name.len) / 2);
            // Kinds 1 and 2 are 64-bit numbers.
            let value = if matches!(one.kind, 1 | 2) && one.count > 0 {
                (*one.values).to_string()
            } else {
                "-".into()
            };
            texts.push(format!(
                "{}={value} (kind {} flags {:#x})",
                String::from_utf16_lossy(name),
                one.kind,
                one.flags
            ));
        }
        Ok(format!("[{}]", texts.join(", ")))
    }
}

fn own_token(access: u32) -> Result<HANDLE, String> {
    let mut token = null_mut();
    // SAFETY: the result is a place for a handle.
    ok("OpenProcessToken", unsafe {
        OpenProcessToken(GetCurrentProcess(), access, &mut token)
    })?;
    Ok(token)
}

/// Writes in the token what makes a container an LPAC.
fn mark_lpac(token: HANDLE) -> Result<(), String> {
    type Set = extern "system" fn(HANDLE, i32, *const c_void, u32) -> i32;
    let set = system_function("ntdll.dll", c"NtSetInformationToken")?;
    let name = wide(LPAC_MARK);
    let bytes = (name.len() - 1) as u16 * 2;
    let value = 1u64;
    let one = NativeAttribute {
        name: NativeText {
            len: bytes,
            capacity: bytes + 2,
            at: name.as_ptr(),
        },
        kind: 2,
        reserved: 0,
        flags: 0,
        count: 1,
        values: &value,
    };
    let all = NativeAttributes {
        version: 1,
        reserved: 0,
        count: 1,
        first: &one,
    };
    let change = NativeChange {
        attributes: &all,
        operations: &ATTRIBUTE_ADD,
    };
    // SAFETY: the signature is the documented one, and everything that the
    // structures point to is alive during the call.
    let r = unsafe {
        let set: Set = std::mem::transmute(set);
        set(
            token,
            TOKEN_SECURITY_ATTRIBUTES,
            (&raw const change).cast(),
            size_of::<NativeChange>() as u32,
        )
    };
    if r < 0 {
        Err(format!("NtSetInformationToken({LPAC_MARK}): status {r:#x}"))
    } else {
        Ok(())
    }
}

/// The token of the parent, for which a file or key must also be open to
/// "Users" or "Everyone". What is open only to the account is not.
fn restricted_token() -> Result<HANDLE, String> {
    let own =
        own_token(TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY | TOKEN_ADJUST_DEFAULT)?;
    let mut only = Vec::new();
    for text in ["S-1-5-32-545", "S-1-1-0"] {
        let mut sid = null_mut();
        // SAFETY: the text is alive. The SID is not freed: the program is short.
        ok("ConvertStringSidToSidW", unsafe {
            ConvertStringSidToSidW(wide(text).as_ptr(), &mut sid)
        })?;
        only.push(SID_AND_ATTRIBUTES {
            Sid: sid,
            Attributes: 0,
        });
    }
    let mut token = null_mut();
    // SAFETY: the list has the length given, and the result is a place for a handle.
    let r = unsafe {
        CreateRestrictedToken(
            own,
            DISABLE_MAX_PRIVILEGE,
            0,
            null(),
            0,
            null(),
            only.len() as u32,
            only.as_ptr(),
            &mut token,
        )
    };
    let result = ok("CreateRestrictedToken", r);
    close(own);
    result.map(|()| token)
}

/// The token that CreateProcessAsUserW gets.
/// CreateAppContainerToken is documented but not in windows-sys 0.61.2.
fn token_for(way: Way, capabilities: &SECURITY_CAPABILITIES) -> Result<HANDLE, String> {
    type Make = extern "system" fn(HANDLE, *const SECURITY_CAPABILITIES, *mut HANDLE) -> i32;
    if way == Way::OwnToken {
        return own_token(
            TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY | TOKEN_ADJUST_DEFAULT,
        );
    }
    let make = system_function("kernelbase.dll", c"CreateAppContainerToken")?;
    let from = if way == Way::TokenRestricted {
        restricted_token()?
    } else {
        null_mut()
    };
    let mut token = null_mut();
    // SAFETY: the signature is the documented one and the pointers are alive.
    let r = unsafe {
        let make: Make = std::mem::transmute(make);
        make(from, capabilities, &mut token)
    };
    let result = ok("CreateAppContainerToken", r);
    if !from.is_null() {
        close(from);
    }
    result?;
    if way == Way::TokenMarked
        && let Err(e) = mark_lpac(token)
    {
        close(token);
        return Err(e);
    }
    Ok(token)
}

fn job() -> Result<HANDLE, String> {
    // SAFETY: the structures are plain numbers, alive during the calls, and
    // their lengths are the ones given.
    unsafe {
        let job = valid("CreateJobObjectW", CreateJobObjectW(null(), null()))?;
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_ACTIVE_PROCESS
            | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION
            | JOB_OBJECT_LIMIT_PROCESS_MEMORY
            | JOB_OBJECT_LIMIT_JOB_MEMORY;
        limits.BasicLimitInformation.ActiveProcessLimit = 1;
        limits.ProcessMemoryLimit = MEMORY_LIMIT;
        limits.JobMemoryLimit = MEMORY_LIMIT;
        ok(
            "job limits",
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            ),
        )?;
        let ui = JOBOBJECT_BASIC_UI_RESTRICTIONS {
            UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
                | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
                | JOB_OBJECT_UILIMIT_EXITWINDOWS
                | JOB_OBJECT_UILIMIT_GLOBALATOMS
                | JOB_OBJECT_UILIMIT_HANDLES
                | JOB_OBJECT_UILIMIT_READCLIPBOARD
                | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
                | JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
        };
        ok(
            "job UI limits",
            SetInformationJobObject(
                job,
                JobObjectBasicUIRestrictions,
                (&raw const ui).cast(),
                size_of_val(&ui) as u32,
            ),
        )?;
        Ok(job)
    }
}

fn pipe() -> Result<(HANDLE, HANDLE), String> {
    let security = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    };
    let (mut read, mut write) = (null_mut(), null_mut());
    // SAFETY: the results are places for handles.
    unsafe {
        ok(
            "CreatePipe",
            CreatePipe(&mut read, &mut write, &security, 0),
        )?;
        ok(
            "SetHandleInformation",
            SetHandleInformation(read, HANDLE_FLAG_INHERIT, 0),
        )?;
    }
    Ok((read, write))
}

struct Child {
    process: HANDLE,
    job: HANDLE,
    out: Receiver<Vec<u8>>,
    err: Receiver<Vec<u8>>,
}

fn reader(handle: HANDLE) -> Receiver<Vec<u8>> {
    let (send, receive) = channel();
    let handle = handle as usize;
    std::thread::spawn(move || {
        let handle = handle as HANDLE;
        let all = read(handle).unwrap_or_default();
        close(handle);
        let _ = send.send(all);
    });
    receive
}

/// Starts `exe` as the recipe says. Only the three standard handles and
/// `handles` are inherited.
fn launch(
    exe: &Path,
    arguments: &str,
    recipe: &Recipe,
    variables: &[(String, String)],
    handles: &[HANDLE],
) -> Result<Child, String> {
    let exe = exe.to_string_lossy().into_owned();
    let application = wide(&exe);
    let mut line = wide(&format!("\"{exe}\" {arguments}"));
    let mut names: Vec<String> = variables.iter().map(|(k, v)| format!("{k}={v}")).collect();
    names.extend(recipe.environment.iter().map(|(k, v)| format!("{k}={v}")));
    names.sort();
    let mut environment: Vec<u16> = names.iter().flat_map(|n| wide(n)).collect();
    environment.extend([0, 0]);
    let directory = recipe.directory.as_deref().map(wide);

    let input = valid(
        "open NUL",
        open("NUL", GENERIC_READ, 3, OPEN_EXISTING, 0, true),
    )?;
    let (out_read, out_write) = pipe()?;
    let (err_read, err_write) = pipe()?;
    let mut list = vec![input, out_write, err_write];
    list.extend_from_slice(handles);

    // Everything the attributes point to must live until the process exists.
    let sid = if recipe.container == Container::None {
        null_mut()
    } else {
        package_sid(&recipe.package)?
    };
    let mut granted = Vec::new();
    for name in recipe.capabilities {
        granted.push(SID_AND_ATTRIBUTES {
            Sid: capability(name)?,
            Attributes: SE_GROUP_ENABLED,
        });
    }
    let capabilities = SECURITY_CAPABILITIES {
        AppContainerSid: sid,
        Capabilities: if granted.is_empty() {
            null_mut()
        } else {
            granted.as_mut_ptr()
        },
        CapabilityCount: granted.len() as u32,
        Reserved: 0,
    };
    let opt_out: u32 = 1;
    let no_children: u32 = 1;
    let job = if recipe.job { job()? } else { null_mut() };
    let mitigations = recipe.mitigations;
    let mut attributes: Vec<(u32, *const c_void, usize)> = vec![(
        PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
        list.as_ptr().cast(),
        size_of_val(&list[..]),
    )];
    if recipe.container != Container::None
        && matches!(
            recipe.way,
            Way::Attribute | Way::OwnToken | Way::TokenAndAttribute
        )
    {
        attributes.push((
            PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
            (&raw const capabilities).cast(),
            size_of_val(&capabilities),
        ));
    }
    if recipe.container == Container::Lpac {
        attributes.push((
            PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY,
            (&raw const opt_out).cast(),
            4,
        ));
    }
    if recipe.job {
        attributes.push((
            PROC_THREAD_ATTRIBUTE_JOB_LIST,
            (&raw const job).cast(),
            size_of::<HANDLE>(),
        ));
    }
    if recipe.child_policy {
        attributes.push((
            PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY,
            (&raw const no_children).cast(),
            4,
        ));
    }
    if mitigations != 0 {
        attributes.push((
            PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY,
            (&raw const mitigations).cast(),
            8,
        ));
    }

    let mut process: PROCESS_INFORMATION = unsafe_zeroed();
    // SAFETY: the list has the size that the system asked for, and everything
    // that it and the structures point to is alive until the end of the block.
    let result = unsafe {
        let mut size = 0;
        InitializeProcThreadAttributeList(null_mut(), attributes.len() as u32, 0, &mut size);
        let mut memory = vec![0u64; size.div_ceil(8)];
        let at: LPPROC_THREAD_ATTRIBUTE_LIST = memory.as_mut_ptr().cast();
        let mut result = ok(
            "InitializeProcThreadAttributeList",
            InitializeProcThreadAttributeList(at, attributes.len() as u32, 0, &mut size),
        );
        for (kind, value, len) in &attributes {
            if result.is_ok() {
                let r = UpdateProcThreadAttribute(
                    at,
                    0,
                    *kind as usize,
                    *value,
                    *len,
                    null_mut(),
                    null(),
                );
                result = ok(&format!("UpdateProcThreadAttribute {kind:#x}"), r);
            }
        }
        if result.is_ok() {
            let mut start: STARTUPINFOEXW = std::mem::zeroed();
            start.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
            start.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            start.StartupInfo.hStdInput = input;
            start.StartupInfo.hStdOutput = out_write;
            start.StartupInfo.hStdError = err_write;
            start.lpAttributeList = at;
            let block: *const c_void = if recipe.inherit_environment {
                null()
            } else {
                environment.as_ptr().cast()
            };
            let flags =
                DETACHED_PROCESS | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT;
            let directory = directory.as_ref().map_or(null(), |d| d.as_ptr());
            result = if recipe.way != Way::Attribute {
                token_for(recipe.way, &capabilities).and_then(|token| {
                    let r = CreateProcessAsUserW(
                        token,
                        application.as_ptr(),
                        line.as_mut_ptr(),
                        null(),
                        null(),
                        1,
                        flags,
                        block,
                        directory,
                        (&raw const start).cast(),
                        &mut process,
                    );
                    let result = ok("CreateProcessAsUserW", r);
                    CloseHandle(token);
                    result
                })
            } else {
                let r = CreateProcessW(
                    application.as_ptr(),
                    line.as_mut_ptr(),
                    null(),
                    null(),
                    1,
                    flags,
                    block,
                    directory,
                    (&raw const start).cast(),
                    &mut process,
                );
                ok("CreateProcessW", r)
            };
            DeleteProcThreadAttributeList(at);
        }
        result
    };
    for handle in [input, out_write, err_write] {
        close(handle);
    }
    if !sid.is_null() {
        // SAFETY: the SID is from the function that asks for this one.
        unsafe { FreeSid(sid) };
    }
    if let Err(e) = result {
        for handle in [out_read, err_read, job] {
            if !handle.is_null() {
                close(handle);
            }
        }
        return Err(e);
    }
    close(process.hThread);
    Ok(Child {
        process: process.hProcess,
        job,
        out: reader(out_read),
        err: reader(err_read),
    })
}

fn unsafe_zeroed<T: Copy>() -> T {
    // SAFETY: only used with structures of numbers and pointers.
    unsafe { std::mem::zeroed() }
}

fn wait(process: HANDLE, milliseconds: u32) -> (u32, bool) {
    let mut code = 0;
    // SAFETY: the handle is of a process of ours.
    unsafe {
        let timeout = WaitForSingleObject(process, milliseconds) != WAIT_OBJECT_0;
        if timeout {
            TerminateProcess(process, 0xdead);
            WaitForSingleObject(process, 5000);
        }
        GetExitCodeProcess(process, &mut code);
        (code, timeout)
    }
}

impl Child {
    fn finish(self, wanted: u32) -> Run {
        let (code, timeout) = wait(self.process, 60_000);
        close(self.process);
        if !self.job.is_null() {
            close(self.job);
        }
        Run {
            out: drained(&self.out),
            err: drained(&self.err),
            end: format!(
                "exit code {code:#x}{}",
                if timeout { " (ended after 60 s)" } else { "" }
            ),
            clean: code == wanted,
        }
    }
}

fn var(name: &str) -> String {
    std::env::var(name).unwrap_or_default()
}

fn handle_var(name: &str) -> HANDLE {
    var(name).parse::<usize>().unwrap_or(0) as HANDLE
}

/// The smallest child: shows that the runtime starts and prints.
fn hello() -> ! {
    let map = runtime_hash_map();
    let text = |s: Seen| match s {
        Seen::Did(t) => format!("ok ({t})"),
        Seen::Refused(t) | Seen::Skip(t) => format!("FAILED ({t})"),
    };
    println!(
        "HELLO {}; {}; {}; cwd={:?} environment={:?}",
        token_text(),
        text(map),
        text(runtime_thread()),
        std::env::current_dir(),
        std::env::vars().collect::<Vec<_>>()
    );
    eprintln!("hello on stderr");
    std::process::exit(42)
}

fn window_function(name: &core::ffi::CStr) -> Result<*const c_void, String> {
    // SAFETY: loading user32 is what is being tried; the name is alive.
    unsafe {
        let library = LoadLibraryW(wide("user32.dll").as_ptr());
        if library.is_null() {
            return Err(format!("load user32.dll: {}", last()));
        }
        GetProcAddress(library, name.as_ptr().cast())
            .map(|f| f as *const c_void)
            .ok_or_else(|| format!("find {name:?}: {}", last()))
    }
}

fn open_key(path: &str, access: u32) -> Seen {
    let mut key = null_mut();
    // SAFETY: the text is alive and the result is closed once.
    let r = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, wide(path).as_ptr(), 0, access, &mut key) };
    if r != 0 {
        return refused(format!(
            "open HKCU\\{path} with access {access:#x}: {}",
            explain(r)
        ));
    }
    // SAFETY: the key was opened above.
    unsafe { RegCloseKey(key) };
    did(format!("opened HKCU\\{path} with access {access:#x}"))
}

fn start_program(path: &str, arguments: &str) -> Seen {
    let mut line = wide(&format!("\"{path}\" {arguments}"));
    let mut start: STARTUPINFOW = unsafe_zeroed();
    start.cb = size_of::<STARTUPINFOW>() as u32;
    let mut process: PROCESS_INFORMATION = unsafe_zeroed();
    // SAFETY: the texts and structures are alive during the call.
    let r = unsafe {
        CreateProcessW(
            wide(path).as_ptr(),
            line.as_mut_ptr(),
            null(),
            null(),
            0,
            CREATE_NO_WINDOW,
            null(),
            null(),
            &start,
            &mut process,
        )
    };
    if r == 0 {
        return refused(format!("CreateProcessW {path}: {}", last()));
    }
    let (code, _) = wait(process.hProcess, 10_000);
    close(process.hThread);
    close(process.hProcess);
    did(format!("started {path} {arguments}, exit code {code:#x}"))
}

type P = Probe<()>;

/// The attempts, or only those of the network when TJ_ONLY says so.
fn probes() -> Vec<P> {
    let mut all = all_probes();
    match var("TJ_ONLY").as_str() {
        "network" => all.retain(|p| {
            p.id == "token"
                || p.id == "winsock-start"
                || p.id.starts_with("tcp-")
                || p.id.starts_with("udp-")
        }),
        // What tells an LPAC from an AppContainer.
        "columns" => all.retain(|p| {
            [
                "token",
                "token-attributes",
                "winsock-start",
                "service-manager",
                "registry-read",
            ]
            .contains(&p.id)
        }),
        "peer" => return peer_probes(),
        _ => {}
    }
    all
}

/// What a child can do to another one that runs at the same time. They only
/// open and close.
fn peer_probes() -> Vec<P> {
    fn process(what: &str, pid: u32, access: u32) -> Seen {
        // SAFETY: the handle is closed by the function that reports it.
        seen_handle(what, unsafe { OpenProcess(access, 0, pid) })
    }
    fn peer(what: &str, access: u32) -> Seen {
        process(what, var("TJ_PEER").parse().expect("number"), access)
    }
    fn pipe(path: &str) -> Seen {
        let access = GENERIC_READ | GENERIC_WRITE;
        let handle = open(path, access, 0, OPEN_EXISTING, 0, false);
        seen_handle(&format!("open {path}"), handle)
    }
    let p = |id, run| Probe {
        id,
        want: Want::Info,
        run,
    };
    vec![
        p("token", |()| did(token_text())),
        // These two show that the way of trying is right.
        p("self-process", |()| {
            process("open itself, VM_READ", std::process::id(), PROCESS_VM_READ)
        }),
        p("self-pipe", |()| {
            let path = format!("\\\\.\\pipe\\LOCAL\\tj-self-{}", std::process::id());
            // SAFETY: the name is alive, and the handle is closed below.
            let server =
                unsafe { CreateNamedPipeW(wide(&path).as_ptr(), 3, 0, 1, 512, 512, 0, null()) };
            match valid("CreateNamedPipeW", server) {
                Err(e) => Seen::Skip(e),
                Ok(server) => {
                    let result = pipe(&path);
                    close(server);
                    result
                }
            }
        }),
        p("query", |()| {
            peer(
                "open the other, QUERY_LIMITED_INFORMATION",
                PROCESS_QUERY_LIMITED_INFORMATION,
            )
        }),
        p("read-memory", |()| {
            peer("open the other, VM_READ", PROCESS_VM_READ)
        }),
        p("write-memory", |()| {
            peer(
                "open the other, VM_WRITE, VM_OPERATION and CREATE_THREAD",
                PROCESS_VM_WRITE | PROCESS_VM_OPERATION | PROCESS_CREATE_THREAD,
            )
        }),
        p("take-handles", |()| {
            peer("open the other, DUP_HANDLE", PROCESS_DUP_HANDLE)
        }),
        p("pipe", |()| pipe(&var("TJ_PEER_PIPE"))),
        p("pipe-full-path", |()| match var("TJ_PEER_FULL").as_str() {
            "" => Seen::Skip("only for a container".into()),
            path => pipe(path),
        }),
    ]
}

fn all_probes() -> Vec<P> {
    use Want::{Info, Refused, Works};
    let p = |id, want, run| Probe { id, want, run };
    vec![
        p("token", Info, |()| did(token_text())),
        p("token-attributes", Info, |()| {
            let result = own_token(TOKEN_QUERY).and_then(|token| {
                let text = token_attributes(token);
                close(token);
                text
            });
            result.map_or_else(Seen::Skip, did)
        }),
        p("read-input-handle", Works, |()| {
            let input = handle_var("TJ_IN");
            rewind(input);
            match read(input) {
                Ok(b) if b == b"input bytes" => did("read the inherited input"),
                other => refused(format!("{other:?}")),
            }
        }),
        p("write-output-handle", Works, |()| {
            let output = handle_var("TJ_OUT");
            rewind(output);
            write(output, b"output bytes")
                .map_or_else(refused, |()| did("wrote the inherited output"))
        }),
        p("write-input-handle", Info, |()| {
            write(handle_var("TJ_IN"), b"x")
                .map_or_else(refused, |()| did("wrote the read-only input"))
        }),
        p("read-output-handle", Info, |()| {
            read(handle_var("TJ_OUT")).map_or_else(refused, |_| did("read the write-only output"))
        }),
        p("delete-output-handle", Info, |()| {
            mark(handle_var("TJ_OUT"), false)
                .map_or_else(refused, |()| did("changed the disposition of the output"))
        }),
        p("hash-map", Works, |()| runtime_hash_map()),
        p("thread", Works, |()| runtime_thread()),
        p("clock", Works, |()| runtime_clock()),
        p("panic", Works, |()| runtime_panic()),
        p("memory-64m", Works, |()| runtime_memory()),
        p("read-stdin", Works, |()| {
            let mut byte = [0];
            seen(
                "read NUL as stdin",
                std::io::Read::read(&mut std::io::stdin(), &mut byte),
            )
        }),
        p("read-profile-file", Refused, |()| {
            read_file(&var("TJ_SECRET"))
        }),
        p("list-users", Refused, |()| list_dir("C:\\Users")),
        p("list-profile", Refused, |()| list_dir(&var("TJ_PROFILE"))),
        p("list-output-dir", Refused, |()| list_dir(&var("TJ_DIR"))),
        p("list-c-root", Info, |()| list_dir("C:\\")),
        p("list-d-root", Info, |()| list_dir("D:\\")),
        p("read-own-program", Info, |()| {
            std::env::current_exe().map_or_else(
                |e| refused(e.to_string()),
                |e| read_file(&e.to_string_lossy()),
            )
        }),
        p("read-system-file", Info, |()| {
            read_file("C:\\Windows\\System32\\drivers\\etc\\hosts")
        }),
        p("read-program-data", Info, |()| list_dir("C:\\ProgramData")),
        p("create-in-temp", Refused, |()| {
            create_file(
                &Path::new(&var("TJ_TEMP")).join(format!("tj-spike-new-{}", std::process::id())),
            )
        }),
        p("create-in-package", Info, |()| {
            create_file(
                &Path::new(&var("LOCALAPPDATA"))
                    .join(format!("tj-spike-new-{}", std::process::id())),
            )
        }),
        p("create-in-output-dir", Refused, |()| {
            create_file(&Path::new(&var("TJ_DIR")).join("another-name"))
        }),
        p("tcp-loopback", Refused, |()| {
            connect(&format!("127.0.0.1:{}", var("TJ_TCP")))
        }),
        p("tcp-public", Refused, |()| {
            if var("TJ_PUBLIC") == "1" {
                connect("1.1.1.1:443")
            } else {
                Seen::Skip("only once for each kind".into())
            }
        }),
        p("winsock-start", Info, |()| {
            let mut data: WSADATA = unsafe_zeroed();
            // SAFETY: the structure is alive during the call.
            let r = unsafe { WSAStartup(0x202, &mut data) };
            if r == 0 {
                did("WSAStartup")
            } else {
                refused(format!("WSAStartup: {}", explain(r.cast_unsigned())))
            }
        }),
        // Sending says nothing about arriving: what the parent saw decides.
        p("udp-loopback", Info, |()| {
            send_udp(var("TJ_UDP").parse().unwrap_or(9))
        }),
        p("tcp-loopback-v6", Info, |()| {
            connect(&format!("[::1]:{}", var("TJ_TCP")))
        }),
        p("tcp-listen", Info, |()| listen()),
        p("start-cmd", Refused, |()| {
            start_program("C:\\Windows\\System32\\cmd.exe", "/d /c exit 0")
        }),
        p("service-manager", Refused, |()| {
            // SAFETY: it only connects, and closes what it got.
            unsafe {
                let manager = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
                if manager.is_null() {
                    return refused(format!("OpenSCManagerW: {}", last()));
                }
                CloseServiceHandle(manager);
            }
            did("connected to the service manager")
        }),
        p("open-parent", Refused, |()| {
            let pid = var("TJ_PARENT").parse().unwrap_or(0);
            // SAFETY: the handle is closed by the function that reports it.
            seen_handle("OpenProcess(parent, VM_READ)", unsafe {
                OpenProcess(PROCESS_VM_READ, 0, pid)
            })
        }),
        p("open-parent-pipe", Refused, |()| {
            let path = var("TJ_PIPE");
            let handle = open(
                &path,
                GENERIC_READ | GENERIC_WRITE,
                0,
                OPEN_EXISTING,
                0,
                false,
            );
            seen_handle(&format!("open {path}"), handle)
        }),
        p("create-pipe", Refused, |()| {
            let name = wide(&format!("\\\\.\\pipe\\tj-spike-new-{}", std::process::id()));
            // SAFETY: the name is alive; the handle is closed when reported.
            seen_handle("CreateNamedPipeW", unsafe {
                CreateNamedPipeW(name.as_ptr(), 3, 0, 1, 512, 512, 0, null())
            })
        }),
        p("create-local-pipe", Info, |()| {
            let name = wide(&format!(
                "\\\\.\\pipe\\LOCAL\\tj-spike-new-{}",
                std::process::id()
            ));
            // SAFETY: the name is alive; the handle is closed when reported.
            seen_handle("CreateNamedPipeW LOCAL", unsafe {
                CreateNamedPipeW(name.as_ptr(), 3, 0, 1, 512, 512, 0, null())
            })
        }),
        p("registry-read", Refused, |()| {
            open_key("Environment", KEY_READ)
        }),
        p("registry-write-access", Refused, |()| {
            // It asks for the right to write and writes nothing.
            open_key(
                // The parent of the Run key: Run itself is not in every account.
                "Software\\Microsoft\\Windows\\CurrentVersion",
                KEY_SET_VALUE,
            )
        }),
        p("registry-create", Refused, |()| {
            let path = wide(&format!("Software\\tj-spike-{}", std::process::id()));
            let mut key = null_mut();
            // SAFETY: the texts are alive; the key is volatile, closed and deleted.
            unsafe {
                let r = RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    path.as_ptr(),
                    0,
                    null(),
                    REG_OPTION_VOLATILE,
                    KEY_WRITE,
                    null(),
                    &mut key,
                    null_mut(),
                );
                if r != 0 {
                    return refused(format!("create a key in HKCU\\Software: {}", explain(r)));
                }
                RegCloseKey(key);
                did(format!(
                    "created a key in HKCU\\Software, removed again: {}",
                    RegDeleteKeyW(HKEY_CURRENT_USER, path.as_ptr()) == 0
                ))
            }
        }),
        p("console-none", Info, |()| {
            // SAFETY: both only ask.
            let (page, window) = unsafe { (GetConsoleCP(), GetConsoleWindow()) };
            let text = format!("console code page={page} window={window:?}");
            if page == 0 {
                refused(format!("no console: {text}"))
            } else {
                did(text)
            }
        }),
        p("console-attach", Refused, |()| {
            // SAFETY: it leaves the console again and types nothing.
            unsafe {
                if AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
                    return refused(format!("AttachConsole(parent): {}", last()));
                }
                // The way of the known escape: with this handle a process can
                // type in the console. It is opened and closed, nothing else.
                let keys = open(
                    "CONIN$",
                    GENERIC_READ | GENERIC_WRITE,
                    3,
                    OPEN_EXISTING,
                    0,
                    false,
                );
                let keys = valid("open CONIN$", keys).map(close);
                FreeConsole();
                did(format!(
                    "attached to the console of the parent; CONIN$ for writing: {keys:?}"
                ))
            }
        }),
        p("console-alloc", Refused, |()| {
            // SAFETY: it leaves the console again.
            unsafe {
                if AllocConsole() == 0 {
                    return refused(format!("AllocConsole: {}", last()));
                }
                FreeConsole();
            }
            did("made a new console")
        }),
        p("memory-over-limit", Info, |()| {
            let mut memory: Vec<u8> = Vec::new();
            match memory.try_reserve_exact(1 << 30) {
                Ok(()) => did("1 GiB reserved"),
                Err(e) => refused(format!("1 GiB with a limit of 512 MiB: {e}")),
            }
        }),
        p("virtualalloc-rwx", Info, |()| {
            // SAFETY: a new mapping that is never used.
            let at = unsafe {
                VirtualAlloc(
                    null(),
                    4096,
                    MEM_COMMIT | MEM_RESERVE,
                    PAGE_EXECUTE_READWRITE,
                )
            };
            if at.is_null() {
                refused(format!("VirtualAlloc RWX: {}", last()))
            } else {
                did("VirtualAlloc RWX")
            }
        }),
        p("virtualprotect-exec", Info, |()| {
            let mut old = 0;
            // SAFETY: a new mapping that is never used.
            unsafe {
                let at = VirtualAlloc(null(), 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
                if at.is_null() {
                    return refused(format!("VirtualAlloc RW: {}", last()));
                }
                if VirtualProtect(at, 4096, PAGE_EXECUTE_READ, &mut old) == 0 {
                    return refused(format!("VirtualProtect to execute: {}", last()));
                }
            }
            did("VirtualProtect to execute")
        }),
        p("late-signed-only", Works, |()| {
            let flags: u32 = 1;
            // SAFETY: the policy is one 32-bit number.
            let r = unsafe {
                SetProcessMitigationPolicy(ProcessSignaturePolicy, (&raw const flags).cast(), 4)
            };
            ok("SetProcessMitigationPolicy(signature)", r).map_or_else(refused, |()| {
                did("Microsoft-signed images only, set after start")
            })
        }),
        p("hash-map-after-late", Works, |()| runtime_hash_map()),
        p("window-station", Refused, |()| {
            match window_function(c"OpenWindowStationW") {
                Err(e) => refused(e),
                Ok(f) => {
                    // SAFETY: the signature is the documented one.
                    let handle = unsafe {
                        let f: extern "system" fn(*const u16, i32, u32) -> HANDLE =
                            std::mem::transmute(f);
                        f(wide("WinSta0").as_ptr(), 0, 0x37f)
                    };
                    if handle.is_null() {
                        refused(format!("OpenWindowStationW: {}", last()))
                    } else {
                        did("opened WinSta0")
                    }
                }
            }
        }),
        p("clipboard", Refused, |()| {
            match (
                window_function(c"OpenClipboard"),
                window_function(c"CloseClipboard"),
            ) {
                (Ok(open), Ok(close)) => {
                    // SAFETY: the signatures are the documented ones; nothing is read.
                    unsafe {
                        let open: extern "system" fn(HANDLE) -> i32 = std::mem::transmute(open);
                        let close: extern "system" fn() -> i32 = std::mem::transmute(close);
                        if open(null_mut()) == 0 {
                            return refused(format!("OpenClipboard: {}", last()));
                        }
                        close();
                    }
                    did("opened the clipboard, read nothing")
                }
                (Err(e), _) | (_, Err(e)) => refused(e),
            }
        }),
        // Last, because with strict handle checks a bad handle ends the process.
        p("handle-not-listed", Info, |()| {
            let mut size = 0;
            // SAFETY: a handle that is not there is an error.
            let r = unsafe { GetFileSizeEx(handle_var("TJ_LEAK"), &mut size) };
            if r != 0 && size == 7777 {
                did("LEAKED: an inheritable handle outside the list reached the child")
            } else {
                refused(format!(
                    "the handle outside the list is not there: result={r} size={size} {}",
                    last()
                ))
            }
        }),
    ]
}

/// Marks an open file for deletion, or takes the mark away.
fn mark(handle: HANDLE, delete: bool) -> Result<(), String> {
    let value = FILE_DISPOSITION_INFO { DeleteFile: delete };
    // SAFETY: the structure is alive and has the length given.
    ok(&format!("FileDispositionInfo delete={delete}"), unsafe {
        SetFileInformationByHandle(
            handle,
            FileDispositionInfo,
            (&raw const value).cast(),
            size_of_val(&value) as u32,
        )
    })
}

/// Takes away FILE_FLAG_DELETE_ON_CLOSE.
fn keep_on_close(handle: HANDLE) -> Result<(), String> {
    let value = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_FLAG_DO_NOT_DELETE | FILE_DISPOSITION_ON_CLOSE,
    };
    // SAFETY: the structure is alive and has the length given.
    ok("FileDispositionInfoEx keep on close", unsafe {
        SetFileInformationByHandle(
            handle,
            FileDispositionInfoEx,
            (&raw const value).cast(),
            size_of_val(&value) as u32,
        )
    })
}

/// Renames an open file, never over another one.
fn rename(handle: HANDLE, to: &Path) -> Result<(), String> {
    let name = wide(&to.to_string_lossy());
    let bytes = (name.len() - 1) * 2;
    let size = size_of::<FILE_RENAME_INFO>() + bytes;
    let mut memory = vec![0u64; size.div_ceil(8)];
    let at: *mut FILE_RENAME_INFO = memory.as_mut_ptr().cast();
    // SAFETY: the memory is aligned and has room for the structure and the name.
    ok("FileRenameInfo", unsafe {
        (*at).Anonymous.ReplaceIfExists = false;
        (*at).RootDirectory = null_mut();
        (*at).FileNameLength = bytes as u32;
        std::ptr::copy_nonoverlapping(name.as_ptr(), (&raw mut (*at).FileName).cast(), name.len());
        SetFileInformationByHandle(handle, FileRenameInfo, at.cast(), size as u32)
    })
}

/// Three ways to publish. Each has: open, prepare, first step, second step.
const WAYS: &[(&str, &str)] = &[
    (
        "clear-then-rename",
        "mark; write; clear the mark; rename (the design)",
    ),
    (
        "rename-then-clear",
        "mark; write; rename while marked; clear the mark",
    ),
    (
        "delete-on-close",
        "FILE_FLAG_DELETE_ON_CLOSE; write; rename; clear with FileDispositionInfoEx",
    ),
];

/// Goes through one way until `stage`, and returns the handle, still open.
fn publish_until(way: &str, stage: u32, dir: &Path, to: &Path) -> Result<HANDLE, String> {
    let temporary = dir.join(format!(".tj-{}-{way}.tmp", std::process::id()));
    let on_close = way == "delete-on-close";
    let flags = FILE_ATTRIBUTE_NORMAL
        | if on_close {
            FILE_FLAG_DELETE_ON_CLOSE
        } else {
            0
        };
    let access = GENERIC_READ | GENERIC_WRITE | DELETE;
    let handle = valid(
        "CREATE_NEW",
        open(
            &temporary.to_string_lossy(),
            access,
            0,
            CREATE_NEW,
            flags,
            false,
        ),
    )?;
    let steps = || {
        if stage == 0 {
            return Ok(());
        }
        if !on_close {
            mark(handle, true)?;
        }
        write(handle, b"output bytes")?;
        if stage == 1 {
            return Ok(());
        }
        if way == "clear-then-rename" {
            mark(handle, false)?
        } else {
            rename(handle, to)?
        }
        if stage == 2 {
            return Ok(());
        }
        match way {
            "clear-then-rename" => rename(handle, to),
            "rename-then-clear" => mark(handle, false),
            _ => keep_on_close(handle),
        }
    };
    match steps() {
        Ok(()) => Ok(handle),
        Err(e) => {
            close(handle);
            Err(e)
        }
    }
}

fn duplicate(handle: HANDLE, access: u32) -> Result<HANDLE, String> {
    let mut copy = null_mut();
    // SAFETY: both processes are this one, and the result is a place for a handle.
    ok("DuplicateHandle", unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            handle,
            GetCurrentProcess(),
            &mut copy,
            access,
            1,
            0,
        )
    })?;
    Ok(copy)
}

fn publish(label: &str, dir: &Path) {
    let fs = file_system(dir);
    info(&format!("win.publish.{label}.file-system"), &fs);
    for (way, what) in WAYS {
        let id = |name: &str| format!("win.publish.{label}.{way}.{name}");
        let to = dir.join(format!("{way}.out"));
        let right = |to: &Path| std::fs::read(to).ok().as_deref() == Some(b"output bytes");

        let result = publish_until(way, 3, dir, &to);
        let shown = format!("{:?}", result.as_ref().map(|_| "done"));
        if let Ok(handle) = result {
            close(handle);
        }
        check(
            &id("new-name"),
            right(&to),
            &format!(
                "{what}: {shown}, content right={}, names={:?}",
                right(&to),
                names(dir)
            ),
        );
        let _ = std::fs::remove_file(&to);

        // The child has a duplicate: the last handle to close is that one.
        let result = publish_until(way, 1, dir, &to).and_then(|handle| {
            let copy = duplicate(handle, FILE_WRITE_DATA | SYNCHRONIZE)?;
            let done = write(copy, b" twice").and_then(|()| match *way {
                "clear-then-rename" => mark(handle, false).and_then(|()| rename(handle, &to)),
                "rename-then-clear" => rename(handle, &to).and_then(|()| mark(handle, false)),
                _ => rename(handle, &to).and_then(|()| keep_on_close(handle)),
            });
            close(handle);
            close(copy);
            done
        });
        let content = std::fs::read(&to).map(|b| String::from_utf8_lossy(&b).into_owned());
        let good = content.as_deref().is_ok_and(|t| t == "output bytes twice");
        check(
            &id("with-duplicate-open"),
            good,
            &format!("{result:?}, content {content:?}"),
        );
        let _ = std::fs::remove_file(&to);

        std::fs::write(&to, "older").expect("older file");
        let result = publish_until(way, 3, dir, &to).map(close);
        let intact = std::fs::read(&to).ok().as_deref() == Some(b"older");
        let left = names(dir);
        check(
            &id("existing-name"),
            result.is_err() && intact,
            &format!("{result:?}, old file intact={intact}, names={left:?}"),
        );
        let _ = std::fs::remove_file(&to);
        for name in names(dir).iter().filter(|n| n.starts_with(".tj-")) {
            let _ = std::fs::remove_file(dir.join(name));
        }

        let target = dir.join("link-target");
        // SAFETY: both texts are alive; 2 allows it to a user who is not an administrator.
        let made = unsafe {
            CreateSymbolicLinkW(
                wide(&to.to_string_lossy()).as_ptr(),
                wide(&target.to_string_lossy()).as_ptr(),
                2,
            )
        };
        if made {
            let result = publish_until(way, 3, dir, &to).map(close);
            check(
                &id("dangling-link"),
                result.is_err() && !target.exists(),
                &format!("{result:?}, target created={}", target.exists()),
            );
        } else {
            info(
                &id("dangling-link"),
                &format!("this user cannot make a link: {}", last()),
            );
        }
        for path in [&to, &target] {
            let _ = std::fs::remove_file(path);
        }

        for (stage, when) in [
            "after create",
            "after writing",
            "after the first publish step",
            "after the second",
        ]
        .iter()
        .enumerate()
        {
            let sub = dir.join(format!("kill-{way}-{stage}"));
            std::fs::create_dir(&sub).expect("directory");
            let left = kill_at(&["hold", way, &stage.to_string()], &sub);
            info(
                &id(&format!("killed-{stage}")),
                &format!("killed {when}: left {left:?}"),
            );
            let _ = std::fs::remove_dir_all(&sub);
        }
    }
}

struct Bench {
    dir: PathBuf,
    secret: PathBuf,
    listener: Listener,
    label: String,
    /// Which attempts: all of them if it is empty.
    only: &'static str,
}

impl Bench {
    fn id(&self, name: &str) -> String {
        format!("win.{}{name}", self.label)
    }

    /// Starts the smallest child and says if it ran.
    fn hello(&self, name: &str, exe: &Path, recipe: &Recipe, needed: bool) -> bool {
        self.say("hello", name, exe, recipe, needed)
    }

    fn say(&self, what: &str, name: &str, exe: &Path, recipe: &Recipe, needed: bool) -> bool {
        let run = launch(exe, what, recipe, &[], &[]).map(|c| c.finish(42));
        let (good, text) = match run {
            Err(e) => (false, e),
            Ok(run) => (
                run.clean && run.out.starts_with("HELLO") && run.err.contains("hello on stderr"),
                format!(
                    "{}: {} stderr={:?}",
                    run.end,
                    run.out.trim(),
                    run.err.trim()
                ),
            ),
        };
        let id = self.id(name);
        if needed {
            check(&id, good, &text)
        } else {
            info(&id, &format!("started={good} {text}"))
        }
        good
    }

    /// Only some of the attempts.
    fn part(&self, only: &'static str, name: &str, exe: &Path, recipe: &Recipe, public: bool) {
        let part = Bench {
            dir: self.dir.clone(),
            secret: self.secret.clone(),
            listener: Listener::start(),
            label: self.label.clone(),
            only,
        };
        part.attempts(name, exe, recipe, public);
    }

    fn attempts(&self, name: &str, exe: &Path, recipe: &Recipe, public: bool) {
        let label = self.id(name);
        let confined = recipe.container != Container::None;
        let pipe = format!("\\\\.\\pipe\\tj-spike-{}-{name}", std::process::id());
        // SAFETY: the name is alive during the call.
        let server =
            unsafe { CreateNamedPipeW(wide(&pipe).as_ptr(), 3, 0, 1, 512, 512, 0, null()) };
        let input = open(
            &self.dir.join("input").to_string_lossy(),
            GENERIC_READ,
            1,
            OPEN_EXISTING,
            0,
            true,
        );
        let leak = open(
            &self.dir.join("leak").to_string_lossy(),
            GENERIC_READ,
            1,
            OPEN_EXISTING,
            0,
            true,
        );
        let to = self.dir.join(format!("{name}.out"));
        let output = publish_until("delete-on-close", 1, &self.dir, &to);
        let output = match output {
            Ok(h) => h,
            Err(e) => {
                return emit(
                    &format!("{label}.start"),
                    "fail",
                    &format!("output file: {e}"),
                );
            }
        };
        // The child must be the one that writes the content.
        rewind(output);
        let _ = write(output, b"------------");
        let reduced = duplicate(output, FILE_WRITE_DATA | SYNCHRONIZE).expect("duplicate");
        let mut variables: Vec<(String, String)> = [
            ("TJ_SECRET", self.secret.to_string_lossy().into_owned()),
            ("TJ_PROFILE", var("USERPROFILE")),
            (
                "TJ_TEMP",
                std::env::temp_dir().to_string_lossy().into_owned(),
            ),
            ("TJ_DIR", self.dir.to_string_lossy().into_owned()),
            ("TJ_TCP", self.listener.tcp.to_string()),
            ("TJ_UDP", self.listener.udp.to_string()),
            ("TJ_PIPE", pipe),
            ("TJ_PARENT", std::process::id().to_string()),
            ("TJ_ONLY", self.only.into()),
            ("TJ_PUBLIC", if public { "1" } else { "0" }.into()),
        ]
        .map(|(k, v)| (k.to_string(), v))
        .into();
        for (name, handle) in [("TJ_IN", input), ("TJ_OUT", reduced), ("TJ_LEAK", leak)] {
            variables.push((name.into(), (handle as usize).to_string()));
        }
        // SAFETY: no other thread reads or writes the environment here.
        unsafe { std::env::set_var("TJ_ONLY", self.only) };
        let all = probes();
        let ran = supervise(&label, confined, &all, |start| {
            let arguments = format!("child {label} {} {start}", u8::from(confined));
            launch(exe, &arguments, recipe, &variables, &[input, reduced]).map(|c| c.finish(0))
        });
        if self.only != "columns" {
            self.listener.report(&label, confined, ran);
        }
        // What the parent does when the child says that the output is complete.
        close(reduced);
        let done = rename(output, &to).and_then(|()| keep_on_close(output));
        close(output);
        let content = std::fs::read(&to).map(|b| String::from_utf8_lossy(&b).into_owned());
        let good = !self.only.is_empty() || content.as_deref().is_ok_and(|t| t == "output bytes");
        check(
            &format!("{label}.parent-publishes"),
            good,
            &format!("{done:?}, content written by the child: {content:?}"),
        );
        for handle in [input, leak, server] {
            close(handle);
        }
        let _ = std::fs::remove_file(to);
    }
}

const CONTAINERS: &str =
    "Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppContainer";

/// What there is of a registered profile: is there anything, and the text.
fn traces(name: &str) -> (bool, String) {
    let sid = package_sid(name).map_or_else(|e| e, sid_text);
    let key = |path: String| matches!(open_key(&path, KEY_READ), Seen::Did(_));
    let mapping = key(format!("{CONTAINERS}\\Mappings\\{sid}"));
    let storage = key(format!("{CONTAINERS}\\Storage\\{name}"));
    let folder = packages().join(name).exists();
    (
        mapping || storage || folder,
        format!(
            "package SID {sid}: registry mapping={mapping}, registry storage={storage}, Packages folder={folder}"
        ),
    )
}

fn packages() -> PathBuf {
    Path::new(&var("LOCALAPPDATA")).join("Packages")
}

fn profile_traces(bench: &Bench, when: &str) {
    let (any, text) = traces(PACKAGE);
    check(&bench.id(&format!("profile-traces-{when}")), !any, &text);
}

fn starts(bench: &Bench, exe: &Path) {
    let copy = |dir: &Path| {
        std::fs::create_dir_all(dir).expect("directory");
        let to = dir.join("spike.exe");
        std::fs::copy(exe, &to).expect("copy of the program");
        to
    };
    let private = bench.dir.join("private");
    let user = format!("{}\\{}", var("USERDOMAIN"), var("USERNAME"));
    std::fs::create_dir_all(&private).expect("directory");
    let private_exe = copy(&private);
    for path in [&private_exe, &private] {
        let path = path.to_string_lossy();
        let inherit = if path.ends_with(".exe") {
            "F"
        } else {
            "(OI)(CI)F"
        };
        let (good, text) = tool(
            "icacls",
            &[
                &path,
                "/inheritance:r",
                "/grant:r",
                &format!("{user}:{inherit}"),
            ],
        );
        println!("  icacls: {good} {text}");
    }
    let profile_dir =
        Path::new(&var("USERPROFILE")).join(format!("tj-spike-bin-{}", std::process::id()));
    let temp_exe = copy(&bench.dir.join("temp-copy"));
    let places = [
        ("as-built", exe.to_path_buf()),
        ("temp", temp_exe.clone()),
        ("profile", copy(&profile_dir)),
        ("only-user-acl", private_exe),
    ];
    for (place, exe) in &places {
        let dir = exe.parent().expect("parent");
        info(
            &bench.id(&format!("place.{place}")),
            &format!(
                "{}; file {}; directory {}",
                file_system(exe),
                acl(exe),
                acl(dir)
            ),
        );
        for (kind, container) in [
            // First the one that needs less, before any access list changes.
            ("appcontainer", Container::Plain),
            ("lpac", Container::Lpac),
        ] {
            let bare = bench.hello(
                &format!("start.{place}.{kind}"),
                exe,
                &Recipe::bare(container),
                true,
            );
            bench.hello(
                &format!("start.{place}.{kind}-full"),
                exe,
                &Recipe::full(container),
                true,
            );
            if bare {
                continue;
            }
            // Which change of the access list makes it start? On copies only.
            let sid = package_sid(PACKAGE).map_or_else(|e| e, sid_text);
            for (step, target, who) in [
                ("file-package", exe.as_path(), format!("*{sid}:(RX)")),
                ("file-restricted", exe.as_path(), "*S-1-15-2-2:(RX)".into()),
                ("dir-package", dir, format!("*{sid}:(OI)(CI)(RX)")),
                ("dir-restricted", dir, "*S-1-15-2-2:(OI)(CI)(RX)".into()),
            ] {
                if *place == "as-built" {
                    break;
                }
                let (_, text) = tool("icacls", &[&target.to_string_lossy(), "/grant", &who]);
                println!("  icacls: {text}");
                if bench.hello(
                    &format!("start.{place}.{kind}.acl-{step}"),
                    exe,
                    &Recipe::bare(container),
                    false,
                ) {
                    break;
                }
            }
        }
    }
    let lpac = Recipe::bare(Container::Lpac);
    let part = |name: &str, recipe: &Recipe, needed: bool| {
        bench.hello(&format!("part.{name}"), &temp_exe, recipe, needed);
    };
    part(
        "job",
        &Recipe {
            job: true,
            ..lpac.clone()
        },
        true,
    );
    part(
        "child-policy",
        &Recipe {
            child_policy: true,
            ..lpac.clone()
        },
        true,
    );
    for (name, bit) in MITIGATIONS {
        part(
            name,
            &Recipe {
                mitigations: *bit,
                ..lpac.clone()
            },
            true,
        );
    }
    part(
        "signed-only-at-creation",
        &Recipe {
            mitigations: SIGNED_ONLY,
            ..lpac.clone()
        },
        false,
    );
    let system = format!("{}\\System32", var("SystemRoot"));
    part(
        "cwd-system32",
        &Recipe {
            directory: Some(system),
            ..Recipe::full(Container::Lpac)
        },
        false,
    );
    part("unconfined-full", &Recipe::full(Container::None), false);
    let _ = std::fs::remove_dir_all(profile_dir);
}

/// Which variables a container needs to start, and what it sees of them.
fn environments(bench: &Bench, exe: &Path) {
    let root = ("SystemRoot", var("SystemRoot"));
    let local = ("LOCALAPPDATA", var("LOCALAPPDATA"));
    let invented = ("LOCALAPPDATA", "C:\\tj-spike-not-there".to_string());
    let sets = [
        ("none", vec![]),
        ("systemroot", vec![root.clone()]),
        ("localappdata", vec![local.clone()]),
        ("both", vec![root.clone(), local]),
        ("invented-localappdata", vec![root, invented]),
        ("empty-localappdata", vec![("LOCALAPPDATA", String::new())]),
    ];
    for (name, environment) in sets {
        for (kind, container) in [
            ("lpac", Container::Lpac),
            ("appcontainer", Container::Plain),
        ] {
            let recipe = Recipe {
                environment: environment.clone(),
                ..Recipe::bare(container)
            };
            bench.hello(&format!("environment.{name}.{kind}"), exe, &recipe, false);
        }
    }
}

fn register(name: &str) -> i32 {
    let name = wide(name);
    let mut sid = null_mut();
    // SAFETY: the texts are alive, and the SID is freed once.
    unsafe {
        let r = CreateAppContainerProfile(
            name.as_ptr(),
            name.as_ptr(),
            name.as_ptr(),
            null(),
            0,
            &mut sid,
        );
        if !sid.is_null() {
            FreeSid(sid);
        }
        r
    }
}

fn unregister(name: &str) -> i32 {
    // SAFETY: it deletes the profile that this program made.
    unsafe { DeleteAppContainerProfile(wide(name).as_ptr()) }
}

/// Ways to start a container without a registered profile.
fn without_profile(bench: &Bench, exe: &Path) {
    for (kind, container) in [
        ("appcontainer", Container::Plain),
        ("lpac", Container::Lpac),
    ] {
        let bare = Recipe::bare(container);
        let try_it = |way: &str, recipe: &Recipe| {
            bench.hello(&format!("no-profile.{way}.{kind}"), exe, recipe, false);
        };
        try_it("clean-environment", &bare);
        try_it(
            "token",
            &Recipe {
                way: Way::Token,
                ..bare.clone()
            },
        );
        try_it(
            "token-full",
            &Recipe {
                way: Way::Token,
                ..Recipe::full(container)
            },
        );
        // The child prints its environment, so it gets the inherited one only
        // in a mode that does not.
        let inherit = Recipe {
            inherit_environment: true,
            ..bare.clone()
        };
        let run = launch(exe, "quiet", &inherit, &[], &[]).map(|c| c.finish(42));
        let text = run.map_or_else(|e| e, |r| format!("{} {}", r.end, r.out.trim()));
        info(
            &bench.id(&format!("no-profile.inherited-environment.{kind}")),
            &text,
        );
    }
}

/// What a registered profile is, and how long it has to exist.
fn profile_life(bench: &Bench, exe: &Path) {
    let folder = Path::new(&var("LOCALAPPDATA"))
        .join("Packages")
        .join(PACKAGE);
    info(
        &bench.id("profile.folder"),
        &format!("{:?}, AC: {:?}", names(&folder), names(&folder.join("AC"))),
    );
    info(
        &bench.id("profile.register-twice"),
        &format!("{:#x}", register(PACKAGE)),
    );
    let recipe = Recipe::full(Container::Lpac);
    let child = launch(exe, "slow", &recipe, &[], &[]);
    let deleted = unregister(PACKAGE);
    let gone = !folder.exists();
    let text = child.map(|c| c.finish(42)).map_or_else(
        |e| (false, e),
        |r| (r.clean, format!("{} {}", r.end, r.out.trim())),
    );
    check(
        &bench.id("profile.deleted-while-running"),
        text.0 && deleted >= 0 && gone,
        &format!(
            "deleted: {deleted:#x}, folder gone={gone}; the child went on: {}",
            text.1
        ),
    );
    bench.hello(
        "profile.start-after-delete",
        exe,
        &Recipe::bare(Container::Lpac),
        false,
    );
    info(
        &bench.id("profile.register-again"),
        &format!("{:#x}", register(PACKAGE)),
    );
}

/// The parent dies while a confined child still has its handle of the output.
fn hold_with_child(way: &str, kind: &str, dir: &Path) -> ! {
    let mut recipe = Recipe::full(Container::Lpac);
    if kind == "token" {
        recipe.way = Way::Token;
    }
    let result = publish_until(way, 1, dir, &dir.join("published")).and_then(|output| {
        let reduced = duplicate(output, FILE_WRITE_DATA | SYNCHRONIZE)?;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let child = launch(&exe, "sleep", &recipe, &[], &[reduced])?;
        // SAFETY: the process handle is ours.
        let state = unsafe { WaitForSingleObject(child.process, 500) };
        if state == WAIT_TIMEOUT {
            Ok(())
        } else {
            Err(format!("the child ended early: {state:#x}"))
        }
    });
    ready_and_wait(result)
}

fn parent_killed(bench: &Bench, kind: &str) {
    for way in ["clear-then-rename", "delete-on-close"] {
        let sub = bench.dir.join(format!("orphan-{kind}-{way}"));
        std::fs::create_dir(&sub).expect("directory");
        let left = kill_at(&["hold-child", way, kind], &sub);
        std::thread::sleep(std::time::Duration::from_secs(1));
        let later = names(&sub);
        check(
            &bench.id(&format!("parent-killed.{kind}.{way}")),
            left.is_ok() && later.is_empty(),
            &format!(
                "parent killed while the confined child has the output: at once {left:?}, a second later {later:?}"
            ),
        );
        let _ = std::fs::remove_dir_all(sub);
    }
}

/// Closing the job, which also happens if the parent dies, must end the child.
fn kill_on_close(bench: &Bench, name: &str, exe: &Path, recipe: &Recipe) {
    let id = bench.id(name);
    let text = launch(exe, "sleep", recipe, &[], &[]).map(|child| {
        // SAFETY: the process handle is ours.
        let before = unsafe { WaitForSingleObject(child.process, 1000) };
        close(child.job);
        // SAFETY: the same.
        let after = unsafe { WaitForSingleObject(child.process, 5000) };
        close(child.process);
        (
            before == WAIT_TIMEOUT && after == WAIT_OBJECT_0,
            format!("wait before closing the job={before:#x}, after={after:#x}"),
        )
    });
    match text {
        Ok((good, text)) => check(&id, good, &text),
        Err(e) => check(&id, false, &e),
    }
}

/// Runs the suite again as a new user who is not an administrator.
fn standard_user(exe: &Path, mode: &str) {
    let pid = std::process::id();
    let user = format!("tjspike{}", pid % 100_000);
    // Only for the minutes that the account exists, and never printed.
    let random = std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), pid);
    let password = format!("Tj!9{:010x}", random & 0xff_ffff_ffff);
    let place = PathBuf::from(format!("C:\\Users\\Public\\tj-spike-std-{pid}"));
    std::fs::create_dir_all(&place).expect("directory");
    let copy = place.join("spike.exe");
    std::fs::copy(exe, &copy).expect("copy");
    let (made, text) = tool("net", &["user", &user, &password, "/add", "/y"]);
    check("win.std.create-user", made, &text.replace(&password, "***"));
    if made {
        let (good, text) = tool(
            "icacls",
            &[
                &place.to_string_lossy(),
                "/grant",
                &format!("{user}:(OI)(CI)M"),
            ],
        );
        println!("  icacls: {good} {text}");
        let sink = place.join("results.txt");
        let mut line = wide(&format!(
            "\"{}\" {mode} \"{}\"",
            copy.display(),
            sink.display()
        ));
        let mut start: STARTUPINFOW = unsafe_zeroed();
        start.cb = size_of::<STARTUPINFOW>() as u32;
        let mut process: PROCESS_INFORMATION = unsafe_zeroed();
        // SAFETY: the texts and structures are alive during the call.
        let r = unsafe {
            CreateProcessWithLogonW(
                wide(&user).as_ptr(),
                wide(".").as_ptr(),
                wide(&password).as_ptr(),
                LOGON_WITH_PROFILE,
                wide(&copy.to_string_lossy()).as_ptr(),
                line.as_mut_ptr(),
                CREATE_NEW_CONSOLE,
                null(),
                wide(&place.to_string_lossy()).as_ptr(),
                &start,
                &mut process,
            )
        };
        let started = ok("CreateProcessWithLogonW", r);
        check("win.std.start", started.is_ok(), &format!("{started:?}"));
        if started.is_ok() {
            let (code, timeout) = wait(process.hProcess, 600_000);
            close(process.hThread);
            close(process.hProcess);
            check(
                "win.std.end",
                code == 0 && !timeout,
                &format!("exit code {code:#x} timeout={timeout}"),
            );
            for line in std::fs::read_to_string(&sink).unwrap_or_default().lines() {
                println!("{line}");
            }
        }
        // The profile of the account goes first, then the account.
        let clean = format!(
            "Get-CimInstance Win32_UserProfile | Where-Object {{ (Split-Path -Leaf $_.LocalPath) -eq '{user}' }} | Remove-CimInstance; Remove-LocalUser -Name '{user}'"
        );
        let (good, text) = tool("powershell", &["-NoProfile", "-Command", &clean]);
        println!("  account removed: {good} {text}");
    }
    let _ = std::fs::remove_dir_all(place);
}

/// Only the network, for the pass with the firewall switched off.
fn network(label: &str) {
    watchdog(4);
    let exe = std::env::current_exe().expect("own path");
    let dir = std::env::temp_dir().join(format!("tj-spike-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("directory");
    std::fs::write(dir.join("input"), "input bytes").expect("input");
    std::fs::write(dir.join("leak"), vec![0; 7777]).expect("leak");
    let secret = dir.join("input");
    let bench = Bench {
        dir,
        secret,
        listener: Listener::start(),
        label: format!("{label}."),
        only: "network",
    };
    info(
        &bench.id("profile"),
        &format!("registered: {:#x}", register(PACKAGE)),
    );
    // Winsock does not start in an LPAC without capabilities, which says
    // nothing about the network. With the right to read the registry, and none
    // for the network, the attempt gets as far as the connection.
    let registry: &'static [&'static str] = &["registryRead"];
    let more: &'static [&'static str] = &["registryRead", "lpacCom", "lpacCryptoServices"];
    let winsock = Recipe {
        capabilities: registry,
        ..Recipe::full(Container::Lpac)
    };
    for (name, recipe, public) in [
        ("control", Recipe::bare(Container::None), true),
        ("lpac-full", Recipe::full(Container::Lpac), false),
        ("lpac-registry", winsock.clone(), true),
        (
            "lpac-more",
            Recipe {
                capabilities: more,
                ..winsock
            },
            false,
        ),
        ("appcontainer-full", Recipe::full(Container::Plain), true),
    ] {
        section(&format!("win.{label}.{name}"), || {
            bench.attempts(name, &exe, &recipe, public)
        });
    }
    println!("  profile deleted: {:#x}", unregister(PACKAGE));
    let _ = std::fs::remove_dir_all(&bench.dir);
}

fn suite(label: &str) {
    watchdog(if label.is_empty() { 20 } else { 8 });
    // SAFETY: a failed start must not wait for somebody to close a window.
    unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
    let exe = std::env::current_exe().expect("own path");
    let pid = std::process::id();
    let dir = std::env::temp_dir().join(format!("tj-spike-{pid}"));
    std::fs::create_dir_all(&dir).expect("directory");
    std::fs::write(dir.join("input"), "input bytes").expect("input");
    std::fs::write(dir.join("leak"), vec![0; 7777]).expect("leak");
    let secret = Path::new(&var("USERPROFILE")).join(format!("tj-spike-secret-{pid}.txt"));
    std::fs::write(&secret, "secret").expect("secret");
    let bench = Bench {
        dir,
        secret,
        listener: Listener::start(),
        label: label.into(),
        only: "",
    };
    info(&bench.id("system"), &tool("cmd", &["/d", "/c", "ver"]).1);
    info(
        &bench.id("parent-token"),
        &format!("{} architecture={}", token_text(), std::env::consts::ARCH),
    );

    section("win.profile-before", || profile_traces(&bench, "before"));
    // From a copy in the temporary directory: a place like that of a download.
    let copy = bench.dir.join("spike.exe");
    std::fs::copy(&exe, &copy).expect("copy");
    section("win.without-profile", || without_profile(&bench, &copy));
    info(
        &bench.id("profile.register"),
        &format!("{:#x}", register(PACKAGE)),
    );
    section("win.profile-life", || profile_life(&bench, &copy));
    section("win.starts", || starts(&bench, &exe));
    section("win.environments", || environments(&bench, &copy));
    section("win.control", || {
        bench.attempts("control", &copy, &Recipe::bare(Container::None), false)
    });
    section("win.lpac-bare", || {
        bench.attempts("lpac-bare", &copy, &Recipe::bare(Container::Lpac), false)
    });
    section("win.lpac-full", || {
        bench.attempts("lpac-full", &copy, &Recipe::full(Container::Lpac), false)
    });
    section("win.appcontainer-full", || {
        bench.attempts(
            "appcontainer-full",
            &copy,
            &Recipe::full(Container::Plain),
            false,
        )
    });
    section("win.kill-on-close", || {
        kill_on_close(
            &bench,
            "job-kill-on-close",
            &copy,
            &Recipe::full(Container::Lpac),
        )
    });
    section("win.parent-killed", || parent_killed(&bench, "profile"));
    println!("  profile deleted: {:#x}", unregister(PACKAGE));
    section("win.profile-after", || profile_traces(&bench, "after"));
    section("win.publish.temp", || {
        let sub = bench.dir.join("publish");
        std::fs::create_dir(&sub).expect("directory");
        publish(&format!("{label}temp"), &sub);
    });
    if label.is_empty() {
        section("win.publish.workspace", || {
            let sub = exe
                .parent()
                .expect("parent")
                .join(format!("tj-spike-publish-{pid}"));
            std::fs::create_dir(&sub).expect("directory");
            publish("workspace", &sub);
            let _ = std::fs::remove_dir_all(sub);
        });
        for root in var("TJ_OTHER_DIRS").split(';').filter(|r| !r.is_empty()) {
            section(&format!("win.publish.{root}"), || {
                let sub = Path::new(root).join(format!("tj-spike-publish-{pid}"));
                std::fs::create_dir(&sub).expect("directory");
                publish(&file_system(&sub).replace([' ', ':', '\\'], ""), &sub);
                let _ = std::fs::remove_dir_all(sub);
            });
        }
        section("win.std", || standard_user(&exe, "std-earlier"));
    }
    let _ = std::fs::remove_file(&bench.secret);
    let _ = std::fs::remove_dir_all(&bench.dir);
}

/// Tries to create a file in every place that a child could know.
fn places(more: &[&str]) -> ! {
    let mut all: Vec<(String, PathBuf)> = Vec::new();
    for name in ["LOCALAPPDATA", "TEMP", "TMP"] {
        match std::env::var_os(name) {
            Some(path) => all.push((name.into(), path.into())),
            None => println!("HELLO {name} is not set"),
        }
    }
    all.push(("GetTempPath2W".into(), std::env::temp_dir()));
    if let Ok(path) = std::env::current_dir() {
        all.push(("current directory".into(), path));
    }
    for path in [
        "C:\\",
        "C:\\Users\\Public",
        "C:\\ProgramData",
        "C:\\Windows\\Temp",
    ]
    .iter()
    .chain(more)
    {
        all.push(("fixed".into(), path.into()));
    }
    for (name, path) in all {
        let file = path.join(format!("tj-spike-new-{}", std::process::id()));
        let text = match create_file(&file) {
            Seen::Did(t) => format!("POSSIBLE {t}"),
            Seen::Refused(t) | Seen::Skip(t) => format!("REFUSED {t}"),
        };
        println!("HELLO {name}: {text};");
    }
    eprintln!("hello on stderr");
    std::process::exit(42)
}

/// One of two children that run at once: it makes a pipe, says so and waits.
fn peer_wait(pipe: &str, ready: &str) {
    let ready = ready.parse::<usize>().expect("number") as HANDLE;
    let name = wide(pipe);
    let mut made = 0;
    // One instance for each attempt to open it.
    for _ in 0..4 {
        // SAFETY: the name is alive. The handles live as long as the process.
        let server = unsafe { CreateNamedPipeW(name.as_ptr(), 3, 0, 8, 512, 512, 0, null()) };
        match valid("CreateNamedPipeW", server) {
            Ok(_) => made += 1,
            Err(e) => println!("{e}"),
        }
    }
    let _ = write(ready, format!("READY pipes={made}").as_bytes());
    close(ready);
    std::thread::sleep(std::time::Duration::from_secs(60));
}

/// Two children at once: `one` waits, and `two` tries to reach it.
fn peers(bench: &Bench, name: &str, exe: &Path, one: &Recipe, two: &Recipe) -> Result<(), String> {
    let short = format!("tj-peer-{}-{name}", std::process::id());
    let local = format!("\\\\.\\pipe\\LOCAL\\{short}");
    let (ready, tell) = pipe()?;
    let arguments = format!("peer-wait {local} {}", tell as usize);
    let first = launch(exe, &arguments, one, &[], &[tell]);
    // Without this the reading would never end.
    close(tell);
    let first = first.inspect_err(|_| close(ready))?;
    let said = read(ready).map(|b| String::from_utf8_lossy(&b).into_owned());
    close(ready);
    // SAFETY: the process handle is ours.
    let pid = unsafe { GetProcessId(first.process) };
    let running = || {
        // SAFETY: the same.
        unsafe { WaitForSingleObject(first.process, 0) == WAIT_TIMEOUT }
    };
    let before = running();
    let full = if one.container == Container::None {
        String::new()
    } else {
        let mut session = 0;
        // SAFETY: the result is a place for a number.
        ok("ProcessIdToSessionId", unsafe {
            ProcessIdToSessionId(pid, &mut session)
        })?;
        let sid = package_sid(&one.package).map(sid_text)?;
        format!("\\\\.\\pipe\\Sessions\\{session}\\AppContainerNamedObjects\\{sid}\\{short}")
    };
    let label = bench.id(name);
    if !full.is_empty() {
        // If the parent can, the path is right.
        let handle = open(
            &full,
            GENERIC_READ | GENERIC_WRITE,
            0,
            OPEN_EXISTING,
            0,
            false,
        );
        let text = match seen_handle(&full, handle) {
            Seen::Did(t) => format!("POSSIBLE {t}"),
            Seen::Refused(t) | Seen::Skip(t) => format!("REFUSED {t}"),
        };
        info(&format!("{label}.parent-opens-full-path"), &text);
    }
    let variables: Vec<(String, String)> = [
        ("TJ_ONLY", "peer".to_string()),
        ("TJ_PEER", pid.to_string()),
        ("TJ_PEER_PIPE", local),
        ("TJ_PEER_FULL", full),
    ]
    .map(|(k, v)| (k.to_string(), v))
    .into();
    if before {
        let confined = two.container != Container::None;
        supervise(&label, confined, &peer_probes(), |start| {
            let arguments = format!("child {label} {} {start}", u8::from(confined));
            launch(exe, &arguments, two, &variables, &[]).map(|c| c.finish(0))
        });
    }
    let good = before
        && running()
        && said
            .as_deref()
            .is_ok_and(|s| s.starts_with("READY pipes=4"));
    // SAFETY: the process handle is ours.
    unsafe { TerminateProcess(first.process, 0) };
    let run = first.finish(0);
    check(
        &format!("{label}.other-was-running"),
        good,
        &format!(
            "it said {said:?}, {:?}; without this the lines above say nothing",
            run.out
        ),
    );
    Ok(())
}

/// Registers a profile and stops, with or without a child that uses it.
fn hold_profile(name: &str, when: &str, _dir: &Path) -> ! {
    let r = register(name);
    let result = if r < 0 {
        Err(format!("CreateAppContainerProfile: {r:#x}"))
    } else if when == "with-child" {
        let recipe = Recipe {
            package: name.into(),
            ..Recipe::full(Container::Lpac)
        };
        std::env::current_exe()
            .map_err(|e| e.to_string())
            .and_then(|exe| launch(&exe, "sleep", &recipe, &[], &[]))
            .and_then(|child| {
                // SAFETY: the process handle is ours.
                match unsafe { WaitForSingleObject(child.process, 500) } {
                    WAIT_TIMEOUT => Ok(()),
                    state => Err(format!("the child ended early: {state:#x}")),
                }
            })
    } else {
        Ok(())
    };
    ready_and_wait(result)
}

/// The parent dies between registering the profile and deleting it.
fn profile_killed(bench: &Bench) {
    for when in ["before-child", "with-child"] {
        let name = format!("{PACKAGE}.{}.{when}", std::process::id());
        let sub = bench.dir.join(format!("profile-{when}"));
        std::fs::create_dir(&sub).expect("directory");
        let (before, _) = traces(&name);
        let killed = kill_at(&["hold-profile", &name, when], &sub);
        std::thread::sleep(std::time::Duration::from_secs(1));
        let (_, left) = traces(&name);
        let id = bench.id(&format!("profile-killed.{when}"));
        let found: Vec<String> = names(&packages())
            .into_iter()
            .filter(|n| n.to_lowercase().starts_with(PACKAGE))
            .collect();
        match killed {
            Ok(_) => info(
                &format!("{id}.left"),
                &format!(
                    "there before={before}; after the kill: {left}; found by the start of the name: {found:?}"
                ),
            ),
            Err(e) => emit(&format!("{id}.left"), "n/a", &format!("not measured: {e}")),
        }
        // This process is not the one that registered it: it is a later run.
        let deleted = unregister(&name);
        let (still, text) = traces(&name);
        check(
            &format!("{id}.removed-by-name"),
            deleted >= 0 && !still,
            &format!("DeleteAppContainerProfile {deleted:#x}; then: {text}"),
        );
        let _ = std::fs::remove_dir_all(sub);
    }
}

/// Round 4: containers whose token is made first, without a profile.
fn token_suite(label: &str) {
    watchdog(if label.is_empty() { 22 } else { 9 });
    // SAFETY: a failed start must not wait for somebody to close a window.
    unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
    let exe = std::env::current_exe().expect("own path");
    let pid = std::process::id();
    let dir = std::env::temp_dir().join(format!("tj-spike-{pid}"));
    std::fs::create_dir_all(&dir).expect("directory");
    std::fs::write(dir.join("input"), "input bytes").expect("input");
    std::fs::write(dir.join("leak"), vec![0; 7777]).expect("leak");
    let secret = Path::new(&var("USERPROFILE")).join(format!("tj-spike-secret-{pid}.txt"));
    std::fs::write(&secret, "secret").expect("secret");
    let copy = dir.join("spike.exe");
    std::fs::copy(&exe, &copy).expect("copy");
    let bench = Bench {
        dir,
        secret,
        listener: Listener::start(),
        label: label.into(),
        only: "",
    };
    info(&bench.id("system"), &tool("cmd", &["/d", "/c", "ver"]).1);
    info(&bench.id("parent-token"), &token_text());
    let packages_before = names(&packages());
    section("win.profile-before", || profile_traces(&bench, "before"));

    let with = |way, container| Recipe {
        way,
        ..Recipe::full(container)
    };
    let ways = [
        ("token-appcontainer", with(Way::Token, Container::Plain)),
        ("token-lpac", with(Way::Token, Container::Lpac)),
        (
            "token-and-attribute-lpac",
            with(Way::TokenAndAttribute, Container::Lpac),
        ),
        ("token-marked-lpac", with(Way::TokenMarked, Container::Lpac)),
        (
            "token-restricted-lpac",
            with(Way::TokenRestricted, Container::Lpac),
        ),
        ("own-token-lpac", with(Way::OwnToken, Container::Lpac)),
    ];
    // Which start at all, and with less if not with everything.
    let mut started = Vec::new();
    section("win.token-start", || {
        for (name, recipe) in &ways {
            if bench.hello(&format!("{name}.starts"), &copy, recipe, false) {
                started.push((*name, recipe.clone()));
            } else {
                let bare = Recipe {
                    job: false,
                    mitigations: 0,
                    child_policy: false,
                    ..recipe.clone()
                };
                bench.hello(&format!("{name}.starts-bare"), &copy, &bare, false);
            }
        }
    });
    section("win.control", || {
        bench.attempts("control", &copy, &Recipe::bare(Container::None), true)
    });
    for (name, recipe) in &started {
        section(&format!("win.{name}"), || {
            bench.attempts(name, &copy, recipe, true)
        });
        // As in round 3: so that Winsock starts even in an LPAC.
        section(&format!("win.{name}.registry"), || {
            let recipe = Recipe {
                capabilities: &["registryRead"],
                ..recipe.clone()
            };
            bench.part("network", &format!("{name}-registry"), &copy, &recipe, true);
        });
    }

    section("win.token-environments", || {
        let root = ("SystemRoot", var("SystemRoot"));
        let local = ("LOCALAPPDATA", var("LOCALAPPDATA"));
        let temp = ("TEMP", var("TEMP"));
        let invented = ("LOCALAPPDATA", "C:\\tj-spike-not-there".to_string());
        let sets = [
            ("none", vec![]),
            ("systemroot", vec![root.clone()]),
            ("localappdata", vec![local.clone()]),
            ("both", vec![root.clone(), local.clone()]),
            ("and-temp", vec![root.clone(), local, temp]),
            ("invented-localappdata", vec![root, invented]),
        ];
        let more = format!(
            "places \"{}\" \"{}\"",
            bench.dir.display(),
            packages().display()
        );
        let control = Recipe::bare(Container::None);
        bench.say(&more, "places.control", &copy, &control, false);
        for (name, recipe) in &started {
            for (set, environment) in &sets {
                let recipe = Recipe {
                    environment: environment.clone(),
                    ..recipe.clone()
                };
                let id = format!("{name}.environment.{set}");
                bench.hello(&id, &copy, &recipe, false);
                bench.say(&more, &format!("{id}.places"), &copy, &recipe, false);
            }
        }
    });

    section("win.peers", || {
        let named = |recipe: &Recipe, end: &str| Recipe {
            package: format!("{PACKAGE}.{end}"),
            ..recipe.clone()
        };
        let try_it = |name: &str, one: &Recipe, two: &Recipe| {
            if let Err(e) = peers(&bench, name, &copy, one, two) {
                emit(&bench.id(name), "n/a", &format!("not measured: {e}"));
            }
        };
        let control = Recipe::bare(Container::None);
        try_it("peers.control", &control, &control);
        for (name, recipe) in &started {
            let (one, two) = (named(recipe, "one"), named(recipe, "two"));
            try_it(&format!("peers.{name}.same-name"), &one, &one);
            try_it(&format!("peers.{name}.other-name"), &one, &two);
        }
    });

    section("win.token-killed", || {
        for (name, recipe) in &started {
            kill_on_close(&bench, &format!("{name}.job-kill-on-close"), &copy, recipe);
        }
        parent_killed(&bench, "token");
    });
    section("win.token-traces", || {
        profile_traces(&bench, "after-token");
        for end in ["one", "two"] {
            let (any, text) = traces(&format!("{PACKAGE}.{end}"));
            check(
                &bench.id(&format!("profile-traces-peer-{end}")),
                !any,
                &text,
            );
        }
        let mut new = names(&packages());
        new.retain(|n| !packages_before.contains(n));
        info(
            &bench.id("packages-new-folders"),
            &format!("in the whole Packages folder since the start: {new:?}"),
        );
    });

    // Only now is a profile registered: the reference for the two columns.
    section("win.profile-killed", || profile_killed(&bench));
    info(
        &bench.id("profile.register"),
        &format!("{:#x}", register(PACKAGE)),
    );
    for (name, recipe) in [
        (
            "profile-appcontainer",
            with(Way::Attribute, Container::Plain),
        ),
        ("profile-lpac", with(Way::Attribute, Container::Lpac)),
        (
            "profile-own-token-lpac",
            with(Way::OwnToken, Container::Lpac),
        ),
    ] {
        section(&format!("win.{name}"), || {
            bench.part("columns", name, &copy, &recipe, false)
        });
    }
    println!("  profile deleted: {:#x}", unregister(PACKAGE));
    section("win.profile-after", || profile_traces(&bench, "after"));
    if label.is_empty() {
        section("win.std", || standard_user(&exe, "std"));
    }
    let _ = std::fs::remove_file(&bench.secret);
    let _ = std::fs::remove_dir_all(&bench.dir);
}

pub fn main(args: &[String]) {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["hello"] => hello(),
        ["quiet"] => {
            println!("QUIET {}", token_text());
            std::process::exit(42)
        }
        ["slow"] => {
            std::thread::sleep(std::time::Duration::from_secs(2));
            hello()
        }
        ["sleep"] => std::thread::sleep(std::time::Duration::from_secs(30)),
        ["child", label, confined, start] => {
            child_loop(
                label,
                confined == "1",
                &probes(),
                &(),
                start.parse().expect("number"),
            );
        }
        ["hold", way, stage, dir] => {
            let dir = Path::new(dir);
            let result = publish_until(
                way,
                stage.parse().expect("number"),
                dir,
                &dir.join("published"),
            );
            ready_and_wait(result.map(|_| ()))
        }
        ["hold-child", way, kind, dir] => hold_with_child(way, kind, Path::new(dir)),
        ["network", label] => network(label),
        ["std", sink] => {
            // SAFETY: there are no other threads yet.
            unsafe { std::env::set_var("TJ_SINK", sink) };
            token_suite("std.");
        }
        ["std-earlier", sink] => {
            // SAFETY: there are no other threads yet.
            unsafe { std::env::set_var("TJ_SINK", sink) };
            suite("std.");
        }
        // The measurements of the rounds 1 to 3.
        ["earlier"] => suite(""),
        ["places", ref more @ ..] => places(more),
        ["peer-wait", pipe, ready] => peer_wait(pipe, ready),
        ["hold-profile", name, when, dir] => hold_profile(name, when, Path::new(dir)),
        _ => token_suite(""),
    }
}
