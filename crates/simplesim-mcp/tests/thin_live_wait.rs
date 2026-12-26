//! The window answers a `make_shell` suggestion without waiting for the CAD reader, which a
//! running study holds while it meshes (issue #373).

#![allow(clippy::unwrap_used)]

use std::sync::mpsc;
use std::time::Duration;

use serde_json::json;
use simplesim_core::{Command, Project, Session, StepFile};
use simplesim_mcp::live::{LiveSession, MemoryHost};

#[test]
fn the_windows_thread_does_not_wait_for_the_cad_reader() {
    if !simplesim_mesh::is_available() {
        assert!(std::env::var("SIMPLESIM_REQUIRE_GMSH").is_err());
        return;
    }
    let bytes = simplesim_mesh::testing::box_step([100.0, 20.0, 2.0]).unwrap();
    let bodies = simplesim_mesh::read_bodies("strip.step", &bytes).unwrap();
    let part = bodies.into_iter().next().unwrap().part;
    let top = (part.faces.iter())
        .find(|f| f.normal.is_some_and(|n| n.z > 0.9))
        .unwrap()
        .id
        .0;
    let mut session = Session::new(Project::new("t"));
    session
        .apply(Command::AddPart {
            name: "strip".into(),
            step: StepFile::new("strip.step", bytes),
            faces: part.faces,
            edges: part.edges,
        })
        .unwrap();
    let project: Project = session.project().clone();
    let line = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params":
        {"name": "make_shell", "arguments": {"faces": [top], "reason": "thin"}}})
    .to_string();

    // As a study that is being meshed.
    let meshing = simplesim_mesh::testing::hold_gmsh().unwrap();
    let (tx, rx) = mpsc::channel();
    let window = std::thread::spawn(move || {
        let mut host = MemoryHost::new(project);
        let answered = LiveSession::new().handle_line(&mut host, &line).is_some();
        let _ = tx.send(answered);
    });
    let answered = rx.recv_timeout(Duration::from_secs(20));
    drop(meshing);
    window.join().unwrap();
    assert_eq!(
        answered,
        Ok(true),
        "the window's thread waited for the CAD reader"
    );
}
