//! Keeps the CAD kernel's chatter off the process's standard output.
//!
//! OpenCASCADE (inside Gmsh) prints transfer statistics to the C standard output while
//! it reads or writes a STEP file. A program that talks on standard output, such as the
//! MCP server, would then send text that is not a message. [`reserve_stdout`] gives the
//! program a private copy of the real standard output and points the process's standard
//! output at standard error, so stray text goes to the error stream instead.
//!
//! This is part of the Gmsh wrapper, the only place where `unsafe` is allowed
//! (CLAUDE.md rule 9).

#![allow(unsafe_code)]

use std::io::Write;

#[cfg(unix)]
unsafe extern "C" {
    fn dup(fd: i32) -> i32;
    fn dup2(from: i32, to: i32) -> i32;
}

#[cfg(windows)]
unsafe extern "C" {
    fn _dup(fd: i32) -> i32;
    fn _dup2(from: i32, to: i32) -> i32;
    fn _get_osfhandle(fd: i32) -> isize;
}

/// Moves everything written by C code to standard output over to standard error, and
/// returns a writer that still reaches the real standard output. Use that writer for
/// anything meant for the reader of standard output.
///
/// Call it once, before any CAD file is read. After the call, `println!` and similar
/// calls from this process also go to standard error.
pub fn reserve_stdout() -> Result<Box<dyn Write + Send>, String> {
    reserve()
}

#[cfg(unix)]
fn reserve() -> Result<Box<dyn Write + Send>, String> {
    use std::os::fd::FromRawFd;
    let _ = std::io::stdout().flush();
    // SAFETY: `dup` only reads the descriptor number 1 and returns a new descriptor (or
    // -1). Nothing else is touched.
    let saved = unsafe { dup(1) };
    if saved < 0 {
        return Err("Could not copy the standard output.".into());
    }
    // SAFETY: both numbers are open descriptors (1 was just copied, 2 is standard
    // error); `dup2` closes descriptor 1 and makes it a copy of 2.
    if unsafe { dup2(2, 1) } < 0 {
        return Err("Could not redirect the standard output.".into());
    }
    // SAFETY: `saved` is a descriptor we own (from `dup` above) that nothing else
    // uses, so the file may close it.
    Ok(Box::new(unsafe { std::fs::File::from_raw_fd(saved) }))
}

#[cfg(windows)]
fn reserve() -> Result<Box<dyn Write + Send>, String> {
    use std::os::windows::io::FromRawHandle;
    let _ = std::io::stdout().flush();
    // SAFETY: `_dup` only reads descriptor number 1 and returns a new descriptor (or -1).
    let saved = unsafe { _dup(1) };
    if saved < 0 {
        return Err("Could not copy the standard output.".into());
    }
    // SAFETY: `saved` is an open descriptor we just made; this returns its Windows
    // handle (or -1, checked below).
    let handle = unsafe { _get_osfhandle(saved) };
    if handle == -1 {
        return Err("Could not copy the standard output.".into());
    }
    // SAFETY: both numbers are the C runtime's descriptors for standard output (1) and
    // standard error (2). The runtime also points the Windows standard-output handle
    // at standard error, so Rust's own `stdout()` no longer reaches the reader; the
    // copy made above does.
    if unsafe { _dup2(2, 1) } < 0 {
        return Err("Could not redirect the standard output.".into());
    }
    // SAFETY: the handle belongs to descriptor `saved`, which is never closed, and
    // nothing else writes to it, so the file may use it for the life of the process.
    Ok(Box::new(unsafe {
        std::fs::File::from_raw_handle(handle as *mut std::ffi::c_void)
    }))
}

#[cfg(not(any(unix, windows)))]
fn reserve() -> Result<Box<dyn Write + Send>, String> {
    Ok(Box::new(std::io::stdout()))
}
