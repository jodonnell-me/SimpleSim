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
    fn _dup2(from: i32, to: i32) -> i32;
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
    let _ = std::io::stdout().flush();
    // SAFETY: both numbers are the C runtime's descriptors for standard output (1) and
    // standard error (2). Rust's own `stdout()` uses the Windows handle, not the C
    // descriptor, so it keeps reaching the real standard output.
    if unsafe { _dup2(2, 1) } < 0 {
        return Err("Could not redirect the standard output.".into());
    }
    Ok(Box::new(std::io::stdout()))
}

#[cfg(not(any(unix, windows)))]
fn reserve() -> Result<Box<dyn Write + Send>, String> {
    Ok(Box::new(std::io::stdout()))
}
