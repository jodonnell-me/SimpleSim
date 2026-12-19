//! Windows side of the pipe: a named pipe `\\.\pipe\simplesim-<user name>`.
//!
//! Each pipe instance is created with a DACL that admits only the current user
//! (`D:P(A;;GA;;;<user SID>)`) and with `PIPE_REJECT_REMOTE_CLIENTS`. The first instance
//! uses `FILE_FLAG_FIRST_PIPE_INSTANCE`, so a second window (or anyone else) cannot take
//! over a name that is in use. The listener always keeps one instance waiting.
//!
//! This is the only module of SimpleSim's own code (besides the Gmsh wrapper) with
//! `unsafe`: raw Win32 calls through `windows-sys`, each with a `SAFETY` comment.
#![allow(unsafe_code)]

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::null_mut;
use std::time::Duration;

use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE,
    LocalFree,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

const PREFIX: &str = r"\\.\pipe\";
const BUFFER: u32 = 64 * 1024;

pub(super) fn default_name() -> String {
    let user: String = std::env::var("USERNAME")
        .unwrap_or_default()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if user.is_empty() {
        "simplesim".into()
    } else {
        format!("simplesim-{user}")
    }
}

fn path(name: &str) -> String {
    if name.starts_with(PREFIX) {
        name.to_string()
    } else {
        format!("{PREFIX}{name}")
    }
}

pub(super) fn location(name: &str) -> io::Result<String> {
    Ok(path(name))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The current user's SID as text ("S-1-5-21-…").
fn current_user_sid() -> io::Result<String> {
    let mut token: HANDLE = null_mut();
    // SAFETY: GetCurrentProcess returns a pseudo handle that needs no closing; `token` is a
    // local the call writes the new token handle to.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the call succeeded, so `token` is an open handle that we now own (closed on
    // drop).
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut len = 0u32;
    // SAFETY: a size query: no buffer (null, length 0); `len` receives the size needed.
    // It fails with ERROR_INSUFFICIENT_BUFFER by design, so its result is not checked.
    unsafe { GetTokenInformation(token.as_raw_handle(), TokenUser, null_mut(), 0, &mut len) };
    if len == 0 {
        return Err(io::Error::last_os_error());
    }
    // u64 elements keep the buffer aligned for TOKEN_USER (pointer alignment).
    let mut buf = vec![0u64; (len as usize).div_ceil(8)];
    // SAFETY: `buf` holds at least `len` writable bytes, aligned to 8.
    let ok = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buf.as_mut_ptr().cast(),
            len,
            &mut len,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the call filled `buf` with a TOKEN_USER at its start; its SID pointer points
    // into `buf`, which lives until the end of this function.
    let sid = unsafe { (*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    let mut text: *mut u16 = null_mut();
    // SAFETY: `sid` is valid (see above); `text` receives a string the system allocates.
    if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `text` is a NUL-terminated UTF-16 string from ConvertSidToStringSidW; we read
    // up to its NUL and then free it once with LocalFree, as its documentation says.
    let sid_text = unsafe {
        let mut n = 0;
        while *text.add(n) != 0 {
            n += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(text, n));
        LocalFree(text.cast());
        s
    };
    Ok(sid_text)
}

/// Creates one pipe instance that only the current user may open.
fn create_instance(path: &[u16], first: bool) -> io::Result<OwnedHandle> {
    let sddl = wide(&format!("D:P(A;;GA;;;{})", current_user_sid()?));
    let mut sd: PSECURITY_DESCRIPTOR = null_mut();
    // SAFETY: `sddl` is a NUL-terminated UTF-16 string; `sd` receives a descriptor the
    // system allocates (freed below with LocalFree); the size output is optional (null).
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd,
        bInheritHandle: 0,
    };
    let mut open_mode = PIPE_ACCESS_DUPLEX;
    if first {
        open_mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
    }
    // SAFETY: `path` is a NUL-terminated UTF-16 pipe name and `attributes` (with its
    // descriptor) stays alive for the whole call.
    let handle = unsafe {
        CreateNamedPipeW(
            path.as_ptr(),
            open_mode,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            BUFFER,
            BUFFER,
            0,
            &attributes,
        )
    };
    let error = io::Error::last_os_error();
    // SAFETY: `sd` came from ConvertStringSecurityDescriptorToSecurityDescriptorW and is
    // freed exactly once; the pipe keeps its own copy of the security settings.
    unsafe { LocalFree(sd) };
    if handle == INVALID_HANDLE_VALUE {
        return Err(error);
    }
    // SAFETY: CreateNamedPipeW succeeded, so `handle` is an open handle we now own.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

pub(super) struct Listener {
    path: Vec<u16>,
    /// The instance waiting for the next client.
    waiting: Option<OwnedHandle>,
}

impl Listener {
    pub(super) fn bind(name: &str) -> io::Result<Self> {
        let path = wide(&path(name));
        let first = create_instance(&path, true).map_err(|e| {
            if e.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) {
                io::Error::new(io::ErrorKind::AddrInUse, super::OWNED_ELSEWHERE)
            } else {
                e
            }
        })?;
        Ok(Self {
            path,
            waiting: Some(first),
        })
    }

    pub(super) fn accept(&mut self) -> io::Result<Stream> {
        let handle = match self.waiting.take() {
            Some(h) => h,
            None => create_instance(&self.path, false)?,
        };
        // SAFETY: `handle` is an open pipe instance in blocking mode, so no OVERLAPPED is
        // needed (null).
        let ok = unsafe { ConnectNamedPipe(handle.as_raw_handle(), null_mut()) };
        if ok == 0 {
            let e = io::Error::last_os_error();
            // A client that connected between creating the instance and this call.
            if e.raw_os_error() != Some(ERROR_PIPE_CONNECTED as i32) {
                return Err(e);
            }
        }
        // Keep an instance waiting so the next client finds the pipe, and so the name
        // stays ours.
        self.waiting = create_instance(&self.path, false).ok();
        Ok(Stream(File::from(handle)))
    }
}

pub(super) struct Stream(File);

impl Stream {
    pub(super) fn try_clone(&self) -> io::Result<Self> {
        self.0.try_clone().map(Self)
    }
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

pub(super) fn connect(name: &str) -> io::Result<Stream> {
    let path = path(name);
    // All instances busy: wait a little (the window creates the next one at once).
    for _ in 0..50 {
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
        {
            Ok(file) => return Ok(Stream(file)),
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        "SimpleSim did not take the connection in time.",
    ))
}
