//! The threads that read and mesh in the background, and the end of the program.
//!
//! A thread that is inside Gmsh or OpenCASCADE while the process ends crashes it, and so does
//! one that only gets there then. Two things keep that from happening:
//! * [`shutdown`](crate::shutdown), for a program that is about to end: it waits for the thread
//!   that is inside Gmsh and lets no other one in. It does not wait for a long calculation.
//! * [`wait_for_background`], for a program that goes on (the tests): it waits until every
//!   thread started with [`spawn`] has ended, also one that has not reached Gmsh yet.

use std::cell::Cell;
use std::sync::{Condvar, Mutex, PoisonError};

/// How many threads started with [`spawn`] have not ended.
static RUNNING: Mutex<usize> = Mutex::new(0);
/// One of them ended.
static ENDED: Condvar = Condvar::new();

thread_local! {
    /// This thread is one of them.
    static COUNTED: Cell<bool> = const { Cell::new(false) };
}

/// Counts one thread while it lives (also when its work panics or it never starts).
struct Running;

impl Running {
    fn new() -> Self {
        *RUNNING.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        Self
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        *RUNNING.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
        ENDED.notify_all();
    }
}

/// Starts a thread that may use Gmsh. Every such thread of the program is started here.
///
/// # Errors
/// When the operating system cannot start a thread.
pub fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    let running = Running::new();
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || {
            let _running = running;
            COUNTED.set(true);
            work();
        })
        .map(drop)
}

/// Waits until every thread started with [`spawn`] has ended and Gmsh is free. Returns at once
/// on such a thread itself, which would wait for its own end.
pub fn wait_for_background() {
    if COUNTED.get() {
        return;
    }
    let running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
    drop(
        ENDED
            .wait_while(running, |n| *n > 0)
            .unwrap_or_else(PoisonError::into_inner),
    );
    crate::wait_idle();
}
