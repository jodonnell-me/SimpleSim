//! After [`simplesim_mesh::shutdown`] no thread gets into Gmsh, also one that was started
//! before and had not reached it yet. Alone in its own test program: it closes Gmsh for good.

#![allow(clippy::unwrap_used)]

use std::sync::mpsc::channel;

#[test]
fn a_thread_that_reaches_gmsh_after_the_shutdown_is_turned_away() {
    if !simplesim_mesh::is_available() {
        eprintln!("skipped: no Gmsh");
        return;
    }
    let (go, gone) = channel::<()>();
    let (tx, rx) = channel();
    simplesim_mesh::background::spawn("late-reader", move || {
        gone.recv().unwrap();
        let read = simplesim_mesh::testing::cad_of_script("Box(1) = {0,0,0, 1,1,1};", "step");
        tx.send(read.map(drop).map_err(|e| e.to_string())).unwrap();
    })
    .unwrap();
    simplesim_mesh::shutdown();
    go.send(()).unwrap();
    let answer = rx.recv().unwrap();
    assert!(answer.is_err_and(|why| why.contains("closing")));
}
