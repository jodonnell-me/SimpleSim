#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The MCP tools for the data added in file format 4 (issue #151): orthotropic
//! materials, material directions, remote load connection and the solver setting for
//! parts without enough fixtures. No Gmsh needed.

use serde_json::{Value, json};
use simplesim_mcp::Server;

struct Client {
    server: Server,
    next: u64,
}

impl Client {
    fn new() -> Self {
        let mut c = Self {
            server: Server::new(),
            next: 1,
        };
        c.request(
            "initialize",
            json!({"protocolVersion": "2025-06-18", "capabilities": {},
                   "clientInfo": {"name": "test", "version": "1"}}),
        );
        c
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let reply = self.server.handle_line(&line.to_string()).unwrap();
        serde_json::from_str(&reply).unwrap()
    }

    fn tool(&mut self, name: &str, args: Value) -> (bool, Value) {
        let reply = self.request("tools/call", json!({"name": name, "arguments": args}));
        let result = &reply["result"];
        let text = result["content"][0]["text"].as_str().unwrap();
        let body: Value = serde_json::from_str(text).unwrap();
        (result["isError"].as_bool().unwrap(), body)
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let (is_error, body) = self.tool(name, args);
        assert!(!is_error, "{name} failed: {body}");
        body["data"].clone()
    }

    fn fails(&mut self, name: &str, args: Value) -> String {
        let (is_error, body) = self.tool(name, args);
        assert!(is_error, "{name} should have failed: {body}");
        body["message"].as_str().unwrap().to_string()
    }
}

/// A project with one part (face 1 flat, normal +Z) and one 3D study, saved to `dir`.
fn project(dir: &std::path::Path) -> String {
    use simplesim_core::*;
    let mut s = Session::new(Project::new("Shelf"));
    s.apply(Command::AddPart {
        name: "Shelf".into(),
        step: StepFile::new("shelf.step", b"x".to_vec()),
        faces: vec![Face {
            id: FaceId(1),
            kind: FaceKind::Plane,
            area: 100.0,
            centroid: Vec3::default(),
            normal: Some(UP),
            axis: None,
            radius: None,
            fingerprint: "top".into(),
        }],
        edges: Vec::new(),
    })
    .unwrap();
    s.apply(Command::NewStudy {
        name: "Static".into(),
        dimension: Dimension::Solid3d,
        part: Some(PartId(1)),
        section: None,
    })
    .unwrap();
    let path = dir.join("shelf.ssim");
    file::save(s.project(), &path).unwrap();
    path.to_str().unwrap().to_string()
}

fn wood() -> Value {
    json!({
        "e1": {"value": 11, "unit": "GPa"},
        "e2": {"value": 900, "unit": "MPa"},
        "e3": {"value": 900, "unit": "MPa"},
        "g12": {"value": 700, "unit": "MPa"},
        "g13": {"value": 700, "unit": "MPa"},
        "g23": {"value": 700, "unit": "MPa"},
        "nu12": 0.37, "nu13": 0.42, "nu23": 0.47,
    })
}

#[test]
fn the_new_tools_are_listed() {
    let mut c = Client::new();
    let list = c.request("tools/list", json!({}));
    let names: Vec<String> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    for wanted in [
        "set_solver_settings",
        "set_material_orientation",
        "update_material",
    ] {
        assert!(names.iter().any(|n| n == wanted), "missing tool {wanted}");
    }
}

#[test]
fn orthotropic_material_orientation_and_solver_settings() {
    let dir = tempfile::tempdir().unwrap();
    let path = project(dir.path());
    let mut c = Client::new();
    c.ok("project_open", json!({"path": path}));

    // An orthotropic material: E and ν come from E1 and ν12 (11 GPa = 11 000 MPa).
    let data = c.ok(
        "set_material",
        json!({"custom": {"name": "Pine", "density": {"value": 500, "unit": "kg/m3"},
            "orthotropic": wood()}}),
    );
    let mat = data["material"].as_u64().unwrap();
    let info = c.ok("project_info", json!({}));
    assert_eq!(info["studies"][0]["material"]["orthotropic"], true);
    assert_eq!(
        info["studies"][0]["cell_info"]["material"]["summary"],
        "Pine (orthotropic), direction 1 along X, layers stacked in Z"
    );

    // Bad values are refused in plain English.
    let mut bad = wood();
    bad["nu12"] = json!(4.0);
    let msg = c.fails(
        "update_material",
        json!({"material_id": mat, "material": {"name": "Pine",
            "density": {"value": 500, "unit": "kg/m3"}, "orthotropic": bad}}),
    );
    assert!(msg.contains("not possible"), "{msg}");
    let mut softer = wood();
    softer["g23"] = json!({"value": 60, "unit": "MPa"});
    c.ok(
        "update_material",
        json!({"material_id": mat, "material": {"name": "Pine",
            "density": {"value": 500, "unit": "kg/m3"}, "orthotropic": softer}}),
    );

    // Material directions: part axes, then a face; undo goes back one step.
    let data = c.ok(
        "set_material_orientation",
        json!({"source": "part_axes", "direction1": "y", "stacked": "x"}),
    );
    assert_eq!(
        data["directions"]["direction2"],
        json!({"x": 0.0, "y": 0.0, "z": 1.0})
    );
    let data = c.ok(
        "set_material_orientation",
        json!({"source": "face", "face": 1, "normal_is": "direction3", "other": "y"}),
    );
    assert_eq!(
        data["directions"]["direction1"],
        json!({"x": 0.0, "y": 1.0, "z": 0.0})
    );
    assert_eq!(
        data["directions"]["direction3"],
        json!({"x": 0.0, "y": 0.0, "z": 1.0})
    );
    let msg = c.fails(
        "set_material_orientation",
        json!({"source": "part_axes", "direction1": "z", "stacked": "z"}),
    );
    assert!(msg.contains("Choose two different axes"), "{msg}");
    for bad in [json!({"x": 1, "y": 0}), json!({"x": 1, "y": "0", "z": 0})] {
        let msg = c.fails(
            "set_material_orientation",
            json!({"source": "edge", "edge_direction": bad}),
        );
        assert!(msg.contains("as a number"), "{msg}");
    }
    c.ok("undo", json!({}));
    let info = c.ok("project_info", json!({}));
    assert_eq!(
        info["studies"][0]["material_orientation"]["source"]["type"],
        "part_axes"
    );

    // Solver setting.
    c.ok("set_solver_settings", json!({"free_parts": "soft_springs"}));
    let info = c.ok("project_info", json!({}));
    assert_eq!(info["studies"][0]["free_parts"], "soft_springs");
    let msg = c.fails("set_solver_settings", json!({"free_parts": "maybe"}));
    assert!(
        msg.contains("Use stop, soft_springs or inertia_relief"),
        "{msg}"
    );

    // A remote load with a flexible connection, units converted at the edge.
    c.ok(
        "add_load",
        json!({"kind": "remote", "faces": [1],
            "point": {"x": 0, "y": 0, "z": 0.1, "unit": "m"},
            "force": {"x": 0, "y": 0, "z": -1, "unit": "kN"},
            "moment": {"x": 2, "unit": "N*m"},
            "mass": {"value": 3, "unit": "kg"},
            "connection": "flexible"}),
    );
    let info = c.ok("project_info", json!({}));
    let kind = &info["studies"][0]["loads"][0]["kind"];
    assert_eq!(kind["type"], "remote");
    assert_eq!(kind["connection"], "flexible");
    assert_eq!(kind["point"]["z"], 100.0);
    assert_eq!(kind["force"]["z"], -1000.0);
    assert_eq!(kind["moment"]["x"], 2000.0);
    assert_eq!(kind["mass"], 0.003);
    let msg = c.fails(
        "add_load",
        json!({"kind": "remote", "faces": [1],
            "point": {"x": 0, "unit": "mm"}, "connection": "glued"}),
    );
    assert!(msg.contains("Use rigid or flexible"), "{msg}");

    // Saved in the current format and opened again unchanged.
    let out = dir.path().join("out.ssim");
    c.ok("project_save", json!({"path": out.to_str().unwrap()}));
    let back = simplesim_core::file::open(&out).unwrap();
    assert_eq!(back.format_version, simplesim_core::FORMAT_VERSION);
    assert_eq!(back.materials[0].orthotropic.unwrap().g23, 60.0);
    assert_eq!(back.materials[0].youngs_modulus, 11_000.0);
    assert_eq!(
        back.studies[0].solver_settings.free_parts,
        simplesim_core::FreeParts::SoftSprings
    );
}
