#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Shells and beams (file format 12) through `apply_command`: what cannot come from JSON,
//! and what a command changed besides what was asked (review of #362).

use serde_json::{Value, json};
use simplesim_core::*;
use simplesim_mcp::Server;

fn call(server: &mut Server, name: &str, args: Value) -> (bool, Value) {
    let line = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": name, "arguments": args}});
    let reply = server.handle_line(&line.to_string()).unwrap();
    let reply: Value = serde_json::from_str(&reply).unwrap();
    let result = &reply["result"];
    let text = result["content"][0]["text"].as_str().unwrap();
    (
        result["isError"].as_bool().unwrap(),
        serde_json::from_str(text).unwrap(),
    )
}

fn face(id: u32) -> Face {
    Face {
        id: FaceId(id),
        kind: FaceKind::Plane,
        area: 100.0,
        centroid: Vec3::new(0.0, 0.0, f64::from(id)),
        normal: Some(Vec3::new(0.0, 0.0, 1.0)),
        axis: None,
        radius: None,
        fingerprint: format!("plane {id}"),
    }
}

/// A server with a saved project: part 1 "Plate" (faces 1 and 2), study 2 with a pressure on
/// both faces.
fn server(dir: &std::path::Path) -> Server {
    let mut s = Session::new(Project::new("Shell"));
    s.apply(Command::AddPart {
        name: "Plate".into(),
        step: StepFile::new("plate.step", b"STEP".to_vec()),
        faces: vec![face(1), face(2)],
        edges: Vec::new(),
    })
    .unwrap();
    s.apply(Command::NewStudy {
        name: "S".into(),
        dimension: Dimension::Solid3d,
        part: Some(PartId(1)),
        section: None,
    })
    .unwrap();
    s.apply(Command::AddLoad {
        study: StudyId(2),
        name: "Push".into(),
        target: Target::Faces {
            part: PartId(1),
            faces: vec![FaceId(1), FaceId(2)],
        },
        kind: LoadKind::Pressure { value: 1.0.into() },
    })
    .unwrap();
    let path = dir.join("shell.ssim");
    file::save(s.project(), &path).unwrap();
    let mut server = Server::new();
    let (bad, body) = call(
        &mut server,
        "project_open",
        json!({"path": path.to_str().unwrap()}),
    );
    assert!(!bad, "{body}");
    server
}

#[test]
fn a_cad_file_cannot_come_from_json() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = server(dir.path());
    let step = json!({"file_name": "new.step", "sha256": "00", "size_bytes": 4});
    let faces = serde_json::to_value([face(1)]).unwrap();
    let ends = json!([{"id": 1, "position": {"x": 0, "y": 0, "z": 0}},
        {"id": 2, "position": {"x": 9, "y": 0, "z": 0}}]);
    let beam = json!([{"id": 1, "a": 1, "b": 2}]);
    let commands = [
        json!({"command": "add_part", "name": "P", "step": step, "faces": faces}),
        json!({"command": "replace_part_geometry", "part": 1, "step": step, "faces": faces}),
        json!({"command": "add_bodies", "step": step,
            "bodies": [{"name": "B", "faces": faces}]}),
        json!({"command": "replace_bodies", "step": step, "parts": []}),
        json!({"command": "add_surface_part", "name": "P", "step": step, "faces": faces}),
        json!({"command": "add_frame", "name": "F", "points": ends, "beams": beam,
            "source": {"step": step, "lines": []}}),
        json!({"command": "replace_frame_file", "frame": 1,
            "file": {"step": step, "lines": [], "points": [], "beams": []}}),
    ];
    for command in commands {
        let name = command["command"].clone();
        let (bad, body) = call(&mut s, "apply_command", json!({"command": command}));
        assert!(bad, "{name}: {body}");
        let message = body["message"].as_str().unwrap();
        assert!(message.contains("JSON"), "{name}: {message}");
    }
    // A drawn frame has no file, and the project can still be saved.
    let drawn = json!({"command": "add_frame", "name": "F", "points": ends, "beams": beam});
    let (bad, body) = call(&mut s, "apply_command", json!({"command": drawn}));
    assert!(!bad, "{body}");
    let (bad, body) = call(&mut s, "project_save", json!({}));
    assert!(!bad, "{body}");
}

#[test]
fn a_command_says_what_else_it_changed() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = server(dir.path());
    let shell = json!({"command": "set_part_shell", "part": 1, "faces": [{"face": 1, "typed": 2}]});
    let (bad, body) = call(&mut s, "apply_command", json!({"command": shell}));
    assert!(!bad, "{body}");
    let line = "Load 'Push' loses 1 of its 2 faces, which are not in the shell.";
    assert!(body["message"].as_str().unwrap().contains(line), "{body}");
    assert_eq!(body["data"]["notes"], json!([line]));
}
