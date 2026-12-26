//! [`simplesim_mesh::background::wait_for_background`] also waits for a thread that has not
//! reached Gmsh yet.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[test]
fn waiting_covers_a_thread_that_is_not_in_gmsh_yet() {
    let done = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&done);
    simplesim_mesh::background::spawn("slow-start", move || {
        std::thread::sleep(Duration::from_millis(300));
        flag.store(true, Ordering::SeqCst);
    })
    .unwrap();
    simplesim_mesh::background::wait_for_background();
    assert!(done.load(Ordering::SeqCst));
}
