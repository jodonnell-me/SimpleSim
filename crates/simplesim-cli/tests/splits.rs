#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A whole project made with the command line alone and with MCP alone (issue #333):
//! import, split line, load on a piece, adaptive meshing, run, design study table.
//! Skipped with a note without Gmsh, but failing when `SIMPLESIM_REQUIRE_GMSH=1`.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use simplesim_core::{Project, file};

fn gmsh_ready() -> bool {
    if simplesim_mesh::is_available() {
        return true;
    }
    if std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1") {
        panic!("Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded");
    }
    eprintln!("SKIPPED: the Gmsh library is not available");
    false
}

fn cli(args: &[&str]) -> String {
    let args: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = simplesim_cli::run(&args, &mut out, &mut err);
    let err = String::from_utf8(err).unwrap();
    assert_eq!(code, 0, "{args:?}: {err}");
    String::from_utf8(out).unwrap()
}

fn cli_fails(args: &[&str]) -> String {
    let args: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    assert_ne!(simplesim_cli::run(&args, &mut out, &mut err), 0);
    String::from_utf8(err).unwrap()
}

fn bracket() -> Project {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/bracket.ssim");
    file::open(&path).unwrap()
}

/// The largest flat face that looks up, with its centre.
fn top_face(project: &Project) -> (u32, [f64; 3]) {
    let face = project.parts[0]
        .faces
        .iter()
        .filter(|f| f.normal.is_some_and(|n| n.z > 0.99))
        .max_by(|a, b| a.area.total_cmp(&b.area))
        .unwrap();
    let c = face.centroid;
    (face.id.0, [c.x, c.y, c.z])
}

/// The smallest piece of a divided face (the disc of a circle).
fn disc(project: &Project) -> u32 {
    let part = &project.parts[0];
    let (face, _) = top_face(&bracket());
    let pieces = part.pieces_of(simplesim_core::FaceId(face)).unwrap();
    part.faces
        .iter()
        .filter(|f| pieces.contains(&f.id))
        .min_by(|a, b| a.area.total_cmp(&b.area))
        .unwrap()
        .id
        .0
}

fn script(dir: &Path, project: &str, steps: &Value) -> String {
    let path = dir.join("script.json");
    std::fs::write(&path, steps.to_string()).unwrap();
    cli(&["run", project, path.to_str().unwrap()])
}

#[test]
fn the_command_line_alone_splits_loads_a_piece_adapts_and_tabulates() {
    if !gmsh_ready() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let ssim = dir.path().join("p.ssim");
    let ssim = ssim.to_str().unwrap();
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/bracket.ssim"),
        ssim,
    )
    .unwrap();
    let start = bracket();
    let (face, c) = top_face(&start);
    let study = start.studies[0].id.0;
    let part = start.parts[0].id.0;
    let load = start.load_cell(start.studies[0].load_cell).unwrap().loads[0].id;
    let circle = json!({"step": "add_split_line", "name": "Pad", "kind": {
        "type": "circle", "face": face, "centre": {"x": c[0], "y": c[1], "z": c[2]},
        "diameter": 8.0}});
    let text = script(dir.path(), ssim, &json!([circle]));
    assert!(text.contains("Pad"), "{text}");
    let project = file::open(Path::new(ssim)).unwrap();
    let piece = disc(&project);
    let info = cli(&["info", ssim]);
    assert!(
        info.contains(&format!("Face {piece}: piece of face {face}")),
        "{info}"
    );

    script(
        dir.path(),
        ssim,
        &json!([
            {"command": "add_load", "study": study, "name": "On the pad",
             "target": {"type": "faces", "part": part, "faces": [piece]},
             "kind": {"type": "pressure", "value": 1.0}},
            {"command": "set_adaptive_meshing", "study": study,
             "adaptive": {"target_percent": 3.0, "max_passes": 2, "max_nodes": 20000}},
            {"command": "add_design_study", "name": "Sweep", "study": study,
             "parameter": {"type": "load", "load": load.0, "field": "size"},
             "values": {"type": "list", "values": [100.0, 200.0]}},
        ]),
    );
    let info = cli(&["info", ssim]);
    assert!(
        info.contains("Adaptive meshing: target error 3 %"),
        "{info}"
    );
    assert!(info.contains("Adaptive meshing in each run: on."), "{info}");
    let solved = cli(&["solve", ssim]);
    assert!(solved.contains("Adaptive meshing:\n  Pass 1:"), "{solved}");
    assert!(solved.contains("pass"), "{solved}");
    let table = cli(&["design", ssim, "Sweep"]);
    assert!(table.contains("100") && table.contains("200"), "{table}");

    // The pieces cannot be written by hand.
    let path = dir.path().join("raw.json");
    std::fs::write(
        &path,
        json!([{"command": "delete_split_line", "id": 1,
                "divided": {"faces": [], "edges": [], "face_pieces": [], "edge_pieces": [],
                            "face_overlaps": [], "edge_overlaps": []}}])
        .to_string(),
    )
    .unwrap();
    let refused = cli_fails(&["run", ssim, path.to_str().unwrap()]);
    assert!(refused.contains("works out the pieces"), "{refused}");

    // Deleting the split names the load that then needs faces.
    let id = project.parts[0].split_lines[0].id.0;
    let text = script(
        dir.path(),
        ssim,
        &json!([{"step": "delete_split", "id": id}]),
    );
    assert!(text.contains("'On the pad'"), "{text}");
    assert!(text.contains("needs faces"), "{text}");
}

fn call(server: &mut simplesim_mcp::Server, name: &str, args: Value) -> (bool, String, Value) {
    let line = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                      "params": {"name": name, "arguments": args}})
    .to_string();
    let reply: Value = serde_json::from_str(&server.handle_line(&line).unwrap()).unwrap();
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    let body: Value = serde_json::from_str(text).unwrap();
    (
        !body["ok"].as_bool().unwrap(),
        body["message"].as_str().unwrap().to_string(),
        body["data"].clone(),
    )
}

#[test]
fn mcp_alone_splits_loads_a_piece_adapts_and_tabulates() {
    if !gmsh_ready() {
        return;
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/bracket.ssim");
    let start = bracket();
    let (face, c) = top_face(&start);
    let study = start.studies[0].id.0;
    let part = start.parts[0].id.0;
    let load = start.load_cell(start.studies[0].load_cell).unwrap().loads[0].id;
    let mut server = simplesim_mcp::Server::default();
    let mut ok = |name: &str, args: Value| {
        let (failed, text, data) = call(&mut server, name, args);
        assert!(!failed, "{name}: {text}");
        (text, data)
    };
    ok("project_open", json!({"path": path.to_str().unwrap()}));
    // Lengths in another unit are converted.
    ok(
        "add_split_line",
        json!({"length_unit": "cm", "kind": {"type": "circle", "face": face,
               "centre": {"x": c[0] / 10.0, "y": c[1] / 10.0, "z": c[2] / 10.0},
               "diameter": 0.8}}),
    );
    let (_, splits) = ok("list_splits", json!({}));
    let pieces = splits["face_pieces"].as_array().unwrap();
    let small = pieces
        .iter()
        .min_by(|a, b| {
            a["area_mm2"]
                .as_f64()
                .unwrap()
                .total_cmp(&b["area_mm2"].as_f64().unwrap())
        })
        .unwrap();
    assert_eq!(small["parent_face"], face);
    let area = small["area_mm2"].as_f64().unwrap();
    assert!((area - std::f64::consts::PI * 16.0).abs() < 0.5, "{area}");
    ok(
        "apply_command",
        json!({"command": {"command": "add_load", "study": study, "name": "On the pad",
               "target": {"type": "faces", "part": part, "faces": [small["face"]]},
               "kind": {"type": "pressure", "value": 1.0}}}),
    );
    ok(
        "set_adaptive_meshing",
        json!({"on": true, "target_percent": 3.0, "max_passes": 2, "max_nodes": 20000}),
    );
    let (_, run) = ok("run_study", json!({}));
    assert_eq!(run["adaptive"]["passes"][0]["pass"], 1);
    assert!(
        run["adaptive"]["stop_reason"]
            .as_str()
            .unwrap()
            .contains("pass")
    );
    assert!(run["adaptive"]["sharp_corners"].is_array());
    let (_, made) = ok(
        "add_design_study",
        json!({"name": "Sweep", "setting": {"load": load.0, "field": "size"},
               "values": {"list": [100, 200]}}),
    );
    let design = made["created"][0].clone();
    ok(
        "set_design_study_adaptive",
        json!({"design_study": design, "on": false}),
    );
    let (_, table) = ok("run_design_study", json!({"design_study": design}));
    assert_eq!(table["rows"].as_array().unwrap().len(), 2);
    assert!(table["note"].as_str().unwrap().contains("was off"));
    let split = splits["split_lines"][0]["id"].clone();
    let (text, data) = ok("delete_split", json!({"id": split}));
    assert!(text.contains("'On the pad'"), "{text}");
    assert!(!data["needs_picking"].as_array().unwrap().is_empty());
}

#[test]
fn export_runs_a_2d_study() {
    if !gmsh_ready() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let ssim = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plate-2d.ssim");
    let csv = dir.path().join("r.csv");
    cli(&[
        "export",
        ssim.to_str().unwrap(),
        "--csv",
        csv.to_str().unwrap(),
    ]);
    assert!(std::fs::read_to_string(&csv).unwrap().lines().count() > 10);
    let mut server = simplesim_mcp::Server::default();
    let (failed, text, _) = call(
        &mut server,
        "project_open",
        json!({"path": ssim.to_str().unwrap()}),
    );
    assert!(!failed, "{text}");
    let (failed, text, data) = call(&mut server, "run_study", json!({}));
    assert!(!failed, "{text}");
    assert!(data["max_von_mises"]["value"].as_f64().unwrap() > 0.0);
}
