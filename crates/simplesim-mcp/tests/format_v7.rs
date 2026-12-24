#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The MCP tools for SimpleSim 0.9.2 (file format 7): coordinate systems, loads by
//! equation, force per area, centrifugal loads, cylindrical fixtures, design studies and
//! the report settings. No Gmsh needed: the project is built in memory and opened.

use serde_json::{Value, json};
use simplesim_core::*;
use simplesim_mcp::Server;

struct Client {
    server: Server,
    next: u64,
}

impl Client {
    fn tool(&mut self, name: &str, args: Value) -> (bool, Value) {
        let id = self.next;
        self.next += 1;
        let line = json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": name, "arguments": args}});
        let reply: Value =
            serde_json::from_str(&self.server.handle_line(&line.to_string()).unwrap()).unwrap();
        let result = &reply["result"];
        let text = result["content"][0]["text"].as_str().unwrap();
        (
            result["isError"].as_bool().unwrap(),
            serde_json::from_str(text).unwrap(),
        )
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let (err, body) = self.tool(name, args);
        assert!(!err, "{name} failed: {body}");
        body["data"].clone()
    }

    fn fails(&mut self, name: &str, args: Value) -> String {
        let (err, body) = self.tool(name, args);
        assert!(err, "{name} should fail: {body}");
        body["message"].as_str().unwrap().to_string()
    }
}

/// A plate with a round hole (face 3, axis along Z through (20, 0, 0)), opened in a
/// fresh server.
fn opened(dir: &std::path::Path) -> Client {
    let mut s = Session::new(Project::new("Plate"));
    let plane = |id: u32, z: f64, nz: f64| Face {
        id: FaceId(id),
        kind: FaceKind::Plane,
        area: 100.0,
        centroid: Vec3::new(20.0, 0.0, z),
        normal: Some(Vec3::new(0.0, 0.0, nz)),
        axis: None,
        radius: None,
        fingerprint: format!("p{id}"),
    };
    let hole = Face {
        id: FaceId(3),
        kind: FaceKind::Cylinder,
        area: 314.0,
        centroid: Vec3::new(20.0, 0.0, 5.0),
        normal: None,
        axis: Some(Axis {
            origin: Vec3::new(20.0, 0.0, 0.0),
            direction: Vec3::new(0.0, 0.0, 1.0),
        }),
        radius: Some(5.0),
        fingerprint: "hole".into(),
    };
    let part = PartId(
        s.apply(Command::AddPart {
            name: "Plate".into(),
            step: StepFile::new("plate.step", b"plate".to_vec()),
            faces: vec![plane(1, 0.0, -1.0), plane(2, 10.0, 1.0), hole],
            edges: Vec::new(),
        })
        .unwrap()
        .created[0],
    );
    s.apply(Command::NewStudy {
        name: "Static".into(),
        dimension: Dimension::Solid3d,
        part: Some(part),
        section: None,
    })
    .unwrap();
    let path = dir.join("plate.ssim");
    file::save(s.project(), &path).unwrap();
    let mut c = Client {
        server: Server::new(),
        next: 1,
    };
    c.ok("project_open", json!({"path": path}));
    c
}

#[test]
fn the_new_tools_are_listed() {
    let mut server = Server::new();
    let line = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
    let reply: Value =
        serde_json::from_str(&server.handle_line(&line.to_string()).unwrap()).unwrap();
    let names: Vec<&str> = reply["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for name in [
        "add_coordinate_system",
        "add_design_study",
        "set_report_settings",
    ] {
        assert!(names.contains(&name), "{name} missing from {names:?}");
    }
    // The live (in-app) server suggests them too.
    let live: Vec<String> = simplesim_mcp::live::definitions()
        .iter()
        .map(|t| t["name"].as_str().unwrap_or("").to_string())
        .collect();
    for name in [
        "add_coordinate_system",
        "add_design_study",
        "set_report_settings",
    ] {
        assert!(
            live.iter().any(|n| n == name),
            "{name} missing from the live tools"
        );
    }
}

#[test]
fn coordinate_systems_loads_fixtures_design_and_report() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = opened(dir.path());

    let cs = c.ok(
        "add_coordinate_system",
        json!({"name": "Turned", "origin": {"x": 0, "y": 0, "z": 10, "unit": "mm"},
               "angles": {"z": 90}}),
    )["created"][0]
        .as_u64()
        .unwrap();
    let msg = c.fails(
        "add_coordinate_system",
        json!({"name": "Line", "origin": {"x": 0, "unit": "mm"},
               "x_point": {"x": 1, "unit": "mm"}, "xy_point": {"x": 2, "unit": "mm"}}),
    );
    assert!(msg.contains("on one line"), "{msg}");

    c.ok(
        "add_load",
        json!({"kind": "pressure", "faces": [1], "equation": "0.1 + 0.02*z",
               "coordinate_system": cs}),
    );
    let msg = c.fails(
        "add_load",
        json!({"kind": "pressure", "faces": [1], "equation": "0.1 + q"}),
    );
    assert_eq!(msg, "Unknown name 'q'. Use x, y, z or r.");
    let fpa = c.ok(
        "add_load",
        json!({"kind": "force_per_area", "faces": [2],
               "force_per_area": {"value": 0.2, "unit": "MPa"}, "direction": {"x": 1}}),
    )["created"][0]
        .as_u64()
        .unwrap();
    c.ok(
        "add_load",
        json!({"kind": "centrifugal", "rpm": 3000, "spin_axis": {"face": 3}}),
    );
    let msg = c.fails(
        "add_load",
        json!({"kind": "centrifugal", "rpm": 3000, "spin_axis": {"face": 1}}),
    );
    assert!(msg.contains("Pick a round face"), "{msg}");
    c.ok(
        "add_fixture",
        json!({"kind": "cylindrical", "faces": [3], "radial": "fixed",
               "tangential": {"value": 2, "unit": "deg"}, "axial": "free"}),
    );
    c.ok(
        "add_fixture",
        json!({"kind": "displacement", "faces": [2], "x": {"value": 0.1, "unit": "mm"},
               "coordinate_system": cs}),
    );
    c.ok(
        "add_design_study",
        json!({"name": "Sweep", "setting": {"load": fpa}, "values": {"from": 0.1, "to": 0.5, "steps": 5}}),
    );
    let msg = c.fails(
        "add_design_study",
        json!({"name": "Bad", "setting": "mesh_size", "values": {"list": [1, 0]}}),
    );
    assert_eq!(msg, "Design study 'Bad': a mesh size must be above zero.");
    let msg = c.fails(
        "add_design_study",
        json!({"name": "Bad", "setting": {"cross_section": 1, "field": "depth"},
               "values": {"list": [1]}}),
    );
    assert!(msg.contains("Use one of: diameter, height"), "{msg}");
    c.ok(
        "set_report_settings",
        json!({"title": "Plate check", "plots": ["von_mises", "error_estimate"]}),
    );

    // Saved and read back: everything is there, in the right kinds.
    let path = dir.path().join("out.ssim");
    c.ok("project_save", json!({"path": path}));
    let p = file::open(&path).unwrap();
    assert_eq!(p.format_version, simplesim_core::FORMAT_VERSION);
    assert_eq!(p.coordinate_systems.len(), 1);
    assert_eq!(p.design_studies[0].table.len(), 5);
    assert_eq!(p.report.title, "Plate check");
    let loads: Vec<&LoadKind> = p
        .load_cells
        .iter()
        .flat_map(|c| &c.loads)
        .map(|l| &l.kind)
        .collect();
    assert!(loads.iter().any(|k| matches!(
        k,
        LoadKind::Pressure {
            value: Magnitude::Equation {
                system: Some(_),
                ..
            }
        }
    )));
    assert!(
        loads
            .iter()
            .any(|k| matches!(k, LoadKind::ForcePerArea { .. }))
    );
    assert!(
        loads
            .iter()
            .any(|k| matches!(k, LoadKind::Centrifugal { rpm, .. } if *rpm == 3000.0))
    );
    let fixtures: Vec<&FixtureKind> = p
        .fixture_cells
        .iter()
        .flat_map(|c| &c.fixtures)
        .map(|f| &f.kind)
        .collect();
    assert!(
        fixtures
            .iter()
            .any(|k| matches!(k, FixtureKind::Cylindrical {
        radial: Movement::Fixed,
        tangential: Movement::Given { value },
        axial: Movement::Free,
    } if *value == 2.0))
    );
    assert!(fixtures.iter().any(|k| matches!(
        k,
        FixtureKind::Displacement {
            system: Some(_),
            ..
        }
    )));

    // Every new command is also reachable through apply_command (the same JSON as the
    // command line's run scripts).
    let cs_id = p.coordinate_systems[0].id.0;
    c.ok(
        "apply_command",
        json!({"command": {"command": "update_coordinate_system", "id": cs_id,
            "definition": {"type": "typed", "origin": {"x": 0, "y": 0, "z": 0}, "angles_deg": [0, 0, 0]}}}),
    );
    let ds = p.design_studies[0].id.0;
    c.ok(
        "apply_command",
        json!({"command": {"command": "record_design_row", "id": ds, "index": 0,
            "row": {"value": {"type": "number", "value": 0.1}, "state": {"type": "done"},
                    "max_von_mises": 10.0, "max_displacement": 0.01,
                    "min_factor_of_safety": 25.0, "pass": true}}}),
    );
    c.ok(
        "apply_command",
        json!({"command": {"command": "clear_design_table", "id": ds}}),
    );
    // Each was one undo step.
    c.ok("undo", json!({}));
    c.ok("undo", json!({}));
}

/// Face and edge numbers repeat from part to part. In a study with several parts a tool that
/// takes numbers only cannot know the part: it refuses and changes nothing, instead of
/// putting a load on the first part and answering "Done".
#[test]
fn face_and_edge_numbers_are_refused_with_several_parts() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = opened(dir.path());
    let path = dir.path().join("plate.ssim");
    let mut s = Session::new(file::open(&path).unwrap());
    let (one, faces) = (s.project().parts[0].id, s.project().parts[0].faces.to_vec());
    let study = s.project().studies[0].id;
    let two = Command::AddPart {
        name: "Lid".into(),
        step: StepFile::new("lid.step", b"lid".to_vec()),
        faces,
        edges: Vec::new(),
    };
    let two = PartId(s.apply(two).unwrap().created[0]);
    let parts = vec![one, two];
    s.apply(Command::SetStudyParts { study, parts }).unwrap();
    let path = dir.path().join("two.ssim");
    file::save(s.project(), &path).unwrap();
    c.ok("project_open", json!({"path": path}));
    let before = c.ok("project_info", json!({}));
    for (tool, args) in [
        ("add_fixture", json!({"kind": "fixed", "faces": [1]})),
        ("add_fixture", json!({"kind": "fixed", "edges": [1]})),
        (
            "add_load",
            json!({"kind": "force", "faces": [2],
                "force": {"x": 0, "y": 0, "z": -100, "unit": "N"}}),
        ),
        (
            "add_load",
            json!({"kind": "centrifugal", "rpm": 100,
                "spin_axis": {"face": 3}}),
        ),
        (
            "add_coordinate_system",
            json!({"name": "Local", "face": 1, "edge": 1}),
        ),
        (
            "set_material_orientation",
            json!({"source": "face", "face": 1}),
        ),
        (
            "set_material_orientation",
            json!({"source": "edge", "edge_direction": {"x": 0, "y": 1, "z": 0}}),
        ),
    ] {
        let why = c.fails(tool, args);
        assert!(why.contains("several parts"), "{tool}: {why}");
    }
    assert_eq!(c.ok("project_info", json!({})), before);
}
