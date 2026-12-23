#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The tools for studies of several parts (0.9.4), through whole JSON-RPC sessions. Those that
//! need Gmsh are skipped without it unless `SIMPLESIM_REQUIRE_GMSH=1`.

use serde_json::{Value, json};
use simplesim_mcp::Server;
use simplesim_mesh::{Solid, build_step_bodies};

fn gmsh() -> bool {
    if simplesim_mesh::is_available() {
        return true;
    }
    assert!(
        !std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1"),
        "Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded"
    );
    eprintln!("Gmsh not available: test skipped");
    false
}

struct Client {
    server: Server,
    next: u64,
}

impl Client {
    fn new() -> Self {
        Self {
            server: Server::new(),
            next: 1,
        }
    }

    /// Sends a request and returns the whole reply message.
    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let reply = self.server.handle_line(&line.to_string()).unwrap();
        let reply: Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(reply["jsonrpc"], "2.0");
        assert_eq!(reply["id"], id);
        reply
    }

    /// Calls a tool; returns (is_error, `{ok, message, data}`).
    fn tool(&mut self, name: &str, args: Value) -> (bool, Value) {
        let reply = self.request("tools/call", json!({"name": name, "arguments": args}));
        let result = &reply["result"];
        assert!(result.is_object(), "no result: {reply}");
        let text = result["content"][0]["text"].as_str().unwrap();
        let body: Value = serde_json::from_str(text).unwrap();
        let is_error = result["isError"].as_bool().unwrap();
        assert_eq!(body["ok"].as_bool().unwrap(), !is_error);
        (is_error, body)
    }

    /// Calls a tool that must work; returns its data.
    fn ok(&mut self, name: &str, args: Value) -> Value {
        let (is_error, body) = self.tool(name, args);
        assert!(!is_error, "{name} failed: {body}");
        body["data"].clone()
    }

    /// Calls a tool that must fail; returns its message.
    fn fails(&mut self, name: &str, args: Value) -> String {
        let (is_error, body) = self.tool(name, args);
        assert!(is_error, "{name} should have failed: {body}");
        assert!(body["data"].is_null());
        body["message"].as_str().unwrap().to_string()
    }
}

fn initialized() -> Client {
    let mut c = Client::new();
    c.request(
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {},
               "clientInfo": {"name": "test", "version": "1"}}),
    );
    c
}

/// Two plates on each other, each with a hole at x = 15 and x = 45, in one STEP file.
fn plates(dir: &std::path::Path) -> String {
    let plate = |z: f64, height: f64| {
        [15.0, 45.0].into_iter().fold(
            Solid::cuboid([0.0, 0.0, z], [60.0, 30.0, height]),
            |b, x| {
                b.cut(Solid::cylinder(
                    [x, 15.0, z - 1.0],
                    [0.0, 0.0, height + 2.0],
                    4.5,
                ))
            },
        )
    };
    let step = build_step_bodies(&[plate(0.0, 10.0), plate(10.0, 6.0)]).unwrap();
    let path = dir.join("plates.step");
    std::fs::write(&path, step).unwrap();
    path.display().to_string()
}

/// The numbers of the faces of part `i` for which `wanted` holds.
fn faces(info: &Value, i: usize, wanted: impl Fn(&Value) -> bool) -> Vec<u64> {
    info["parts"][i]["faces"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| wanted(f))
        .map(|f| f["id"].as_u64().unwrap())
        .collect()
}

fn facing(info: &Value, i: usize, up: f64) -> Vec<u64> {
    faces(info, i, |f| {
        f["normal"]["z"].as_f64().is_some_and(|z| z * up > 0.9)
    })
}

/// The round face of part `i` around x = `x`.
fn hole(info: &Value, i: usize, x: f64) -> Vec<u64> {
    faces(info, i, |f| {
        f["kind"] == "cylinder" && (f["centroid"]["x"].as_f64().unwrap() - x).abs() < 1.0
    })
}

fn mm(v: f64) -> Value {
    json!({"value": v, "unit": "mm"})
}

fn joints(c: &mut Client) -> Vec<Value> {
    c.ok("project_info", json!({}))["studies"][0]["joints"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn every_tool_for_several_parts() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::TempDir::new().unwrap();
    let path = plates(dir.path());
    let mut c = initialized();
    let listed = c.ok("list_bodies", json!({"path": path}));
    assert_eq!(listed["bodies"].as_array().unwrap().len(), 2, "{listed}");
    // One body, then the other beside it: two parts of the one study.
    c.ok(
        "import_bodies",
        json!({"path": path, "bodies": [0], "name": "Base"}),
    );
    c.ok(
        "import_bodies",
        json!({"path": path, "bodies": [1], "name": "Cover"}),
    );
    let info = c.ok("project_info", json!({}));
    assert_eq!(info["studies"][0]["parts"].as_array().unwrap().len(), 2);
    assert_eq!(joints(&mut c).len(), 1, "found when imported");
    let (base, cover) = (&info["parts"][0]["id"], &info["parts"][1]["id"]);

    // Face numbers need the part, and go to that part.
    let top = facing(&info, 1, 1.0);
    let bottom = facing(&info, 0, -1.0);
    let why = c.fails(
        "add_load",
        json!({"kind": "pressure", "faces": top,
        "pressure": {"value": 1, "unit": "MPa"}}),
    );
    assert!(
        why.contains("several parts") && why.contains("\"part\""),
        "{why}"
    );
    c.ok(
        "add_load",
        json!({"kind": "pressure", "part": "Cover", "faces": top,
        "pressure": {"value": 1, "unit": "MPa"}}),
    );
    c.ok(
        "add_fixture",
        json!({"kind": "fixed", "part": base, "faces": bottom}),
    );
    let info2 = c.ok("project_info", json!({}));
    assert_eq!(&info2["studies"][0]["loads"][0]["target"]["part"], cover);
    assert_eq!(&info2["studies"][0]["fixtures"][0]["target"]["part"], base);

    // Materials: the study's, a part's own, and back.
    c.ok("set_material", json!({"library": "Aluminium 6061-T6"}));
    c.ok(
        "set_part_material",
        json!({"part": "Cover", "library": "Brass C360 free-cutting, half hard"}),
    );
    c.ok(
        "set_part_material",
        json!({"part": "Base", "library": "Aluminium 6061-T6"}),
    );
    let info3 = c.ok("project_info", json!({}));
    let names: Vec<&str> = (info3["materials"].as_array().unwrap().iter())
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    assert_eq!(names.len(), 2, "used again, not added twice: {names:?}");
    c.ok(
        "set_part_material",
        json!({"part": "Base", "use_study_material": true}),
    );
    assert_eq!(
        c.ok("project_info", json!({}))["studies"][0]["part_materials"][0]["own"],
        false
    );
    let directions = c.ok(
        "set_material_orientation",
        json!({"part": "Cover",
        "source": "face", "face": top[0]}),
    );
    assert_eq!(
        directions["directions"]["direction3"]["z"], 1.0,
        "{directions}"
    );

    // Where parts are.
    c.ok(
        "place_part",
        json!({"part": "Cover", "moved": {"z": 2, "unit": "mm"}}),
    );
    assert!(joints(&mut c).is_empty(), "moved away");
    c.ok("set_gap_limit", json!({"gap_limit": mm(3.0)}));
    assert_eq!(joints(&mut c).len(), 1);
    c.ok("set_gap_limit", json!({"gap_limit": "default"}));
    assert!(joints(&mut c).is_empty());
    c.ok("undo", json!({}));
    assert_eq!(joints(&mut c).len(), 1);
    c.ok("redo", json!({}));
    assert!(joints(&mut c).is_empty());
    c.ok(
        "face_to_face",
        json!({"part": "Cover", "face": facing(&info, 1, -1.0)[0],
        "onto_part": "Base", "onto_face": facing(&info, 0, 1.0)[0]}),
    );
    assert_eq!(joints(&mut c).len(), 1);
    // An edit through apply_command finds the joints too.
    let placement = json!({"command": "set_part_placement", "part": cover, "placement": null});
    c.ok("apply_command", json!({"command": placement}));
    assert_eq!(joints(&mut c).len(), 1);

    // Joints by hand and changes to the found one.
    let found = joints(&mut c)[0]["id"].clone();
    c.ok(
        "update_joint",
        json!({"joint": found, "type": "sliding", "name": "Face"}),
    );
    assert_eq!(joints(&mut c)[0]["type"], "Sliding");
    c.ok(
        "apply_command",
        json!({"command": {"command": "set_suppressed", "id": found, "suppressed": true}}),
    );
    c.ok(
        "add_joint",
        json!({"name": "By hand",
        "a": {"part": "Base", "faces": facing(&info, 0, 1.0)},
        "b": {"part": "Cover", "faces": facing(&info, 1, -1.0)}}),
    );
    assert!(
        joints(&mut c)
            .iter()
            .any(|j| j["name"] == "By hand" && j["by_hand"] == true)
    );

    // Every connector.
    let head = json!({"part": "Cover", "circle_at": {"x": 15, "y": 15, "z": 16, "unit": "mm"}});
    let nut = json!({"part": "Base", "circle_at": {"x": 15, "y": 15, "z": 0, "unit": "mm"}});
    c.ok(
        "add_connector",
        json!({"kind": "bolt", "name": "Left bolt", "head": head, "nut": nut,
        "strength": "8.8", "tightening": {"torque": {"value": 10, "unit": "N*m"}}}),
    );
    let holes = json!([{"part": "Base", "faces": hole(&info, 0, 45.0)},
        {"part": "Cover", "faces": hole(&info, 1, 45.0)}]);
    c.ok(
        "add_connector",
        json!({"kind": "pin", "holes": holes, "library": "Steel, AISI 1045 hot rolled"}),
    );
    c.ok(
        "add_connector",
        json!({"kind": "spring", "name": "Spring",
        "a": {"part": "Cover", "faces": top}, "stiffness": {"value": 1000, "unit": "N/mm"},
        "direction": {"x": 0, "y": 0, "z": -1}}),
    );
    c.ok(
        "add_connector",
        json!({"kind": "rigid_link", "name": "Link",
        "a": {"part": "Base", "faces": hole(&info, 0, 15.0)},
        "b": {"part": "Cover", "faces": hole(&info, 1, 15.0)}}),
    );
    c.ok(
        "update_connector",
        json!({"connector": "Spring", "name": "Soft spring"}),
    );
    let study = c.ok("project_info", json!({}))["studies"][0].clone();
    let kinds: Vec<&str> = (study["connectors"].as_array().unwrap().iter())
        .map(|x| x["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["bolt", "pin", "spring", "rigid link"], "{study}");
    assert_eq!(
        study["connectors"][0]["settings"]["size"]["m"], 8,
        "fits the hole"
    );
    assert_eq!(study["connectors"][2]["name"], "Soft spring");
    // The link and the pin would do the same work as the joint and bolt: off for the run.
    for i in [1, 3] {
        let id = &study["connectors"][i]["id"];
        c.ok(
            "apply_command",
            json!({"command": {"command": "delete", "id": id}}),
        );
    }

    c.ok("run_study", json!({}));
    let results = c.ok("results_summary", json!({}));
    let a = &results["assembly"];
    assert_eq!(a["parts"].as_array().unwrap().len(), 2, "{a}");
    assert_eq!(a["joints"][0]["name"], "By hand");
    assert!(a["joints"][0]["force_on_first_part"]["z"].is_number());
    let bolt = &a["connectors"][0];
    assert!(
        bolt["check"]["factor_of_safety"].as_f64().unwrap() > 0.0,
        "{bolt}"
    );
    assert!(bolt["ends"][0]["force"]["z"].is_number());
    assert!(
        a["bolt_and_pin_check"]["formula"]
            .as_str()
            .unwrap()
            .contains("Combined")
    );
    let notes = a["notes"].as_array().unwrap();
    assert!(
        notes
            .iter()
            .any(|n| n.as_str().unwrap().contains("contact")),
        "{notes:?}"
    );
    // Hot spots name the part with its own face number.
    let hot = c.ok("hot_spots", json!({"count": 3}));
    for spot in hot["hot_spots"].as_array().unwrap() {
        let part = spot["part_name"].as_str().unwrap();
        let i = usize::from(part == "Cover");
        let face = spot["face"].as_u64().unwrap();
        assert!(!faces(&info, i, |f| f["id"] == face).is_empty(), "{spot}");
    }

    // The study's parts, and replacing the file.
    c.ok("set_study_parts", json!({"parts": ["Cover", "Base"]}));
    assert_eq!(
        &c.ok("project_info", json!({}))["studies"][0]["parts"][0],
        cover
    );
    let why = c.fails("set_study_parts", json!({"parts": ["Lid"]}));
    assert!(why.contains("no part"), "{why}");
    c.ok("replace_part", json!({"path": path, "part": "Base"}));
    assert_eq!(
        c.ok("project_info", json!({}))["parts"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn replace_part_asks_which_body_where_it_is_not_clear() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::TempDir::new().unwrap();
    let path = plates(dir.path());
    let mut c = initialized();
    c.ok("import_bodies", json!({"path": path}));
    let info = c.ok("project_info", json!({}));
    let second = info["parts"][1]["name"].as_str().unwrap().to_string();
    // The second body is now a longer plate somewhere else.
    let step = build_step_bodies(&[
        Solid::cuboid([0.0, 0.0, 0.0], [60.0, 30.0, 10.0]),
        Solid::cuboid([200.0, 0.0, 0.0], [90.0, 30.0, 6.0]),
    ])
    .unwrap();
    let newer = dir.path().join("newer.step");
    std::fs::write(&newer, step).unwrap();
    let newer = newer.display().to_string();
    let why = c.fails("replace_part", json!({"path": newer, "part": second}));
    assert!(why.contains("not clear") && why.contains(&second), "{why}");
    let why = c.fails(
        "replace_part",
        json!({"path": newer, "part": second, "bodies": [{"part": second, "body": 7}]}),
    );
    assert!(why.contains("no body 7"), "{why}");
    c.ok(
        "replace_part",
        json!({"path": newer, "part": second, "bodies": [{"part": second, "body": 1}]}),
    );
    let after = c.ok("project_info", json!({}));
    assert_eq!(after["parts"].as_array().unwrap().len(), 2, "{after}");
    let lengths: Vec<f64> = (after["parts"][1]["faces"].as_array().unwrap().iter())
        .map(|f| f["centroid"]["x"].as_f64().unwrap())
        .collect();
    assert!(lengths.iter().all(|x| *x >= 200.0), "{lengths:?}");
}

/// An angle left out of "turned" is kept; a wrong value is refused, never taken as 0.
#[test]
fn place_part_keeps_the_angles_left_out_and_refuses_wrong_ones() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::TempDir::new().unwrap();
    let path = plates(dir.path());
    let mut c = initialized();
    c.ok("import_bodies", json!({"path": path}));
    let id = c.ok("project_info", json!({}))["parts"][1]["id"].clone();
    let turned =
        |c: &mut Client| c.ok("project_info", json!({}))["parts"][1]["placement"]["turned"].clone();
    c.ok("place_part", json!({"part": id, "turned": {"x": 30}}));
    c.ok("place_part", json!({"part": id, "turned": {"z": 90}}));
    let now = turned(&mut c);
    assert_eq!(
        (now["x"].as_f64(), now["z"].as_f64()),
        (Some(30.0), Some(90.0))
    );
    for wrong in [json!({"x": "45"}), json!({"X": 45})] {
        let why = c.fails("place_part", json!({"part": id, "turned": wrong}));
        assert!(why.contains("turned"), "{why}");
    }
    assert_eq!(turned(&mut c), now);
}
