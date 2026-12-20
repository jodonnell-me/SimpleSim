#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Drives whole JSON-RPC sessions through `Server::handle_line`. The parts that need
//! Gmsh are skipped without it unless `SIMPLESIM_REQUIRE_GMSH=1`.

use serde_json::{Value, json};
use simplesim_mcp::Server;
use simplesim_mesh::Solid;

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
    let reply = c.request(
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {},
               "clientInfo": {"name": "test", "version": "1"}}),
    );
    assert_eq!(reply["result"]["serverInfo"]["name"], "simplesim");
    assert!(reply["result"]["capabilities"]["tools"].is_object());
    let note = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    assert!(c.server.handle_line(&note.to_string()).is_none());
    c
}

fn error_code(reply: &Value) -> i64 {
    reply["error"]["code"].as_i64().unwrap()
}

#[test]
fn initialize_ping_and_tool_list() {
    let mut c = initialized();
    assert_eq!(c.request("ping", json!({}))["result"], json!({}));
    let list = c.request("tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    for wanted in [
        "project_new",
        "project_open",
        "project_save",
        "project_info",
        "import_part",
        "apply_command",
        "undo",
        "redo",
        "add_fixture",
        "add_load",
        "set_material",
        "set_mesh",
        "run_study",
        "results_summary",
        "write_report",
        "sample_points",
        "sample_path",
        "section_forces",
        "hot_spots",
    ] {
        assert!(names.contains(&wanted), "missing tool {wanted}");
    }
    for t in tools {
        assert!(t["description"].as_str().is_some_and(|d| !d.is_empty()));
        assert_eq!(t["inputSchema"]["type"], "object");
    }
}

#[test]
fn an_unknown_protocol_version_gets_the_one_we_offer() {
    let mut c = Client::new();
    let reply = c.request("initialize", json!({"protocolVersion": "1999-01-01"}));
    assert_eq!(
        reply["result"]["protocolVersion"],
        simplesim_mcp::PROTOCOL_VERSION
    );
}

#[test]
fn bad_messages_get_error_replies_and_the_session_goes_on() {
    let mut c = initialized();
    let raw = |c: &mut Client, line: &str| -> Value {
        serde_json::from_str(&c.server.handle_line(line).unwrap()).unwrap()
    };
    // Not JSON.
    let reply = raw(&mut c, "{ this is not json");
    assert_eq!(error_code(&reply), -32700);
    assert!(reply["id"].is_null());
    // JSON but not a request.
    assert_eq!(error_code(&raw(&mut c, "[1, 2]")), -32600);
    assert_eq!(error_code(&raw(&mut c, "42")), -32600);
    assert_eq!(
        error_code(&raw(&mut c, r#"{"jsonrpc":"2.0","id":7}"#)),
        -32600
    );
    assert_eq!(
        error_code(&raw(
            &mut c,
            r#"{"jsonrpc":"2.0","id":{"a":1},"method":"ping"}"#
        )),
        -32600
    );
    // Unknown method.
    let reply = c.request("no/such/method", json!({}));
    assert_eq!(error_code(&reply), -32601);
    // Unknown tool, and a tools/call with no name.
    let reply = c.request(
        "tools/call",
        json!({"name": "make_coffee", "arguments": {}}),
    );
    assert_eq!(error_code(&reply), -32602);
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("make_coffee")
    );
    assert_eq!(error_code(&c.request("tools/call", json!({}))), -32602);
    // Empty lines and replies from the client get no answer.
    assert!(c.server.handle_line("").is_none());
    assert!(
        c.server
            .handle_line(r#"{"jsonrpc":"2.0","id":1,"result":{}}"#)
            .is_none()
    );
    // The session still works.
    assert_eq!(c.request("ping", json!({}))["result"], json!({}));
}

#[test]
fn bad_arguments_are_tool_errors_in_plain_english() {
    let mut c = initialized();
    // Arguments that are not an object.
    let reply = c.request(
        "tools/call",
        json!({"name": "project_info", "arguments": [1]}),
    );
    assert_eq!(reply["result"]["isError"], true);
    // Missing and wrong-typed arguments.
    assert!(c.fails("project_open", json!({})).contains("path"));
    assert!(c.fails("project_open", json!({"path": 5})).contains("text"));
    let missing = c.fails("project_open", json!({"path": "/no/such/folder/x.ssim"}));
    assert!(!missing.is_empty());
    assert!(
        c.fails("import_part", json!({"path": "/no/such/part.step"}))
            .contains("Could not read")
    );
    // Nothing to work on yet.
    assert!(
        c.fails("add_fixture", json!({"kind": "fixed", "faces": [1]}))
            .contains("no study")
    );
    assert!(c.fails("run_study", json!({})).contains("no study"));
    assert!(c.fails("undo", json!({})).contains("nothing to undo"));
    assert!(c.fails("redo", json!({})).contains("nothing to redo"));
    assert!(c.fails("project_save", json!({})).contains("path"));
    // Bad commands.
    assert!(c.fails("apply_command", json!({})).contains("command"));
    assert!(
        c.fails("apply_command", json!({"command": {"command": "explode"}}))
            .contains("not a known command")
    );
    assert!(
        c.fails(
            "apply_command",
            json!({"command": {"command": "rename", "id": 999, "name": "x"}})
        )
        .contains("999")
    );
    // A replaced CAD file would arrive without its contents.
    assert!(
        c.fails(
            "apply_command",
            json!({"command": {"command": "replace_part_geometry", "part": 1,
            "step": {"file_name": "a.step", "sha256": "00", "size_bytes": 0}, "faces": []}})
        )
        .contains("cannot be replaced from JSON")
    );
    // Wrong units.
    c.ok(
        "apply_command",
        json!({"command": {"command": "new_study", "name": "S",
        "dimension": {"type": "solid3d"}, "part": null, "section": null}}),
    );
    assert!(
        c.fails("set_mesh", json!({"size": {"value": 5, "unit": "N"}}))
            .contains("does not fit")
    );
    assert!(c.fails("set_mesh", json!({"size": 5})).contains("unit"));
    assert!(
        c.fails("set_mesh", json!({"quality": "perfect"}))
            .contains("perfect")
    );
    assert!(
        c.fails("set_material", json!({"library": "Unobtainium"}))
            .contains("built-in")
    );
    assert!(c.fails("set_material", json!({})).contains("exactly one"));
    assert!(
        c.fails("set_material", json!({"library": "steel"}))
            .contains("more than one")
    );
    assert!(
        c.fails("add_load", json!({"kind": "magic"}))
            .contains("magic")
    );
    assert!(c.fails("results_summary", json!({})).contains("run_study"));
    assert!(
        c.fails("run_study", json!({"study": "Other"}))
            .contains("no study called")
    );
    assert!(
        c.fails("run_study", json!({"study": 12345}))
            .contains("12345")
    );
    // The session is still alive and the project unharmed.
    let info = c.ok("project_info", json!({}));
    assert_eq!(info["studies"].as_array().unwrap().len(), 1);
}

#[test]
fn new_study_command_is_one_undo_step_and_set_material_too() {
    let mut c = initialized();
    c.ok("project_new", json!({"name": "Steps"}));
    c.ok(
        "apply_command",
        json!({"command": {"command": "new_study", "name": "S",
        "dimension": {"type": "solid3d"}, "part": null, "section": null}}),
    );
    let data = c.ok("set_material", json!({"library": "aisi 1020"}));
    assert!(data["material"].as_u64().is_some());
    let info = c.ok("project_info", json!({}));
    assert_eq!(
        info["studies"][0]["material"]["name"].as_str().unwrap(),
        "Steel, AISI 1020 hot rolled"
    );
    assert_eq!(info["materials"].as_array().unwrap().len(), 1);
    // One call, one undo step: a single undo removes both the material and the choice.
    c.ok("undo", json!({}));
    let info = c.ok("project_info", json!({}));
    assert!(info["studies"][0]["material"].is_null());
    assert!(info["materials"].as_array().unwrap().is_empty());
    c.ok("redo", json!({}));
    let info = c.ok("project_info", json!({}));
    assert_eq!(info["materials"].as_array().unwrap().len(), 1);
}

#[test]
fn save_and_open_round_trip() {
    let mut c = initialized();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.ssim");
    let path = path.to_str().unwrap();
    c.ok("project_new", json!({"name": "Saved one"}));
    c.ok("project_save", json!({"path": path}));
    c.ok("project_new", json!({"name": "Other"}));
    let data = c.ok("project_open", json!({"path": path}));
    assert_eq!(data["name"], "Saved one");
    // Saving again with no path uses the file it was opened from.
    c.ok(
        "apply_command",
        json!({"command": {"command": "set_project_name", "name": "Renamed"}}),
    );
    c.ok("project_save", json!({}));
    let project = simplesim_core::file::open(std::path::Path::new(path)).unwrap();
    assert_eq!(project.name, "Renamed");
}

/// A 200 x 20 x 20 mm bar along X, as STEP bytes, like the benchmark cantilever.
fn cantilever_step(dir: &std::path::Path) -> String {
    let bytes = simplesim_mesh::build_step(&Solid::cuboid([0.0; 3], [200.0, 20.0, 20.0])).unwrap();
    let path = dir.join("cantilever.step");
    std::fs::write(&path, bytes).unwrap();
    path.to_str().unwrap().to_string()
}

/// The id of the face whose outward normal is `normal`.
fn face_with_normal(info: &Value, normal: [f64; 3]) -> u64 {
    info["parts"][0]["faces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| {
            let n = &f["normal"];
            !n.is_null()
                && n["x"].as_f64().unwrap().round() == normal[0]
                && n["y"].as_f64().unwrap().round() == normal[1]
                && n["z"].as_f64().unwrap().round() == normal[2]
        })
        .map(|f| f["id"].as_u64().unwrap())
        .unwrap()
}

#[test]
fn a_cantilever_from_import_to_results() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut c = initialized();
    c.ok("project_new", json!({"name": "Cantilever"}));
    let data = c.ok("import_part", json!({"path": cantilever_step(dir.path())}));
    assert_eq!(data["faces"], 6);
    assert!(data["study"].as_u64().is_some());

    let info = c.ok("project_info", json!({}));
    assert_eq!(info["parts"][0]["faces"].as_array().unwrap().len(), 6);
    let fixed_face = face_with_normal(&info, [-1.0, 0.0, 0.0]);
    let tip_face = face_with_normal(&info, [1.0, 0.0, 0.0]);
    let tip = info["parts"][0]["faces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == tip_face)
        .unwrap();
    assert_eq!(tip["area"]["unit"], "mm²");
    assert!((tip["area"]["value"].as_f64().unwrap() - 400.0).abs() < 1e-6);

    c.ok(
        "set_material",
        json!({"custom": {
            "name": "Test steel",
            "youngs_modulus": {"value": 200, "unit": "GPa"},
            "poisson_ratio": 0.3,
            "density": {"value": 7850, "unit": "kg/m3"},
            "yield_strength": {"value": 250, "unit": "MPa"},
        }}),
    );
    c.ok(
        "add_fixture",
        json!({"kind": "fixed", "faces": [fixed_face]}),
    );
    // 1 kN down, typed in kN: the project must hold 1000 N.
    c.ok(
        "add_load",
        json!({"kind": "force", "faces": [tip_face],
        "force": {"x": 0, "y": 0, "z": -1, "unit": "kN"}}),
    );
    c.ok(
        "set_mesh",
        json!({"quality": "high", "size": {"value": 5, "unit": "mm"}}),
    );

    let info = c.ok("project_info", json!({}));
    assert_eq!(info["studies"][0]["mesh"]["quality"], "high");
    assert_eq!(
        info["studies"][0]["mesh"]["size"],
        json!({"value": 5.0, "unit": "mm"})
    );
    assert!(info["problems"].as_array().unwrap().is_empty());

    // Results do not exist before a run.
    assert!(c.fails("results_summary", json!({})).contains("run_study"));
    let run = c.ok("run_study", json!({"study": "Study 1"}));
    let summary = c.ok("results_summary", json!({}));
    assert_eq!(summary["max_von_mises"], run["max_von_mises"]);
    assert_eq!(summary["max_displacement"], run["max_displacement"]);
    assert_eq!(summary["applied_total"]["unit"], "N");
    assert!((summary["applied_total"]["z"].as_f64().unwrap() + 1000.0).abs() < 1e-6);
    assert!((summary["reaction_total"]["z"].as_f64().unwrap() - 1000.0).abs() < 1.0);
    assert_eq!(summary["all_checks_ok"], true);
    assert!(!summary["checks"].as_array().unwrap().is_empty());
    assert_eq!(summary["mesh"]["element"], "Tet10");
    // Sanity check, not a benchmark: beam theory gives a tip deflection near
    // F L^3 / (3 E I) = 1.0 mm for this bar.
    let tip_deflection = summary["max_displacement"]["value"].as_f64().unwrap();
    assert!(
        (0.9..1.15).contains(&tip_deflection),
        "tip {tip_deflection} mm"
    );
    let fos = summary["min_factor_of_safety"]["value"].as_f64().unwrap();
    assert!(fos > 0.0);

    // Results queries (#156): views of the run, no undo step.
    let pts = c.ok(
        "sample_points",
        json!({"field": "uz", "points": [
            {"x": 200, "y": 10, "z": 10, "unit": "mm"},
            {"x": 30, "y": 1, "z": 1, "unit": "cm"},
        ]}),
    );
    let tip_uz = pts["samples"][0]["value"]["value"].as_f64().unwrap();
    assert!((-1.15..-0.9).contains(&tip_uz), "tip uz {tip_uz}");
    assert_eq!(pts["samples"][0]["value"]["unit"], "mm");
    assert!(
        pts["samples"][1]["value"].is_null(),
        "outside point has no value"
    );
    assert_eq!(pts["samples"][0]["near_boundary"], false);
    assert_eq!(pts["samples"][1]["near_boundary"], false);
    // 0.05 mm past the tip face (well under 5 % of a 5 mm element): flagged, not hidden.
    let near = c.ok(
        "sample_points",
        json!({"field": "uz", "points": [{"x": 200.05, "y": 10, "z": 10, "unit": "mm"}]}),
    );
    assert_eq!(near["samples"][0]["near_boundary"], true);
    assert!(
        near["samples"][0]["note"]
            .as_str()
            .unwrap()
            .contains("nearest element")
    );
    let path = c.ok(
        "sample_path",
        json!({"start": {"x": -10, "y": 10, "z": 10, "unit": "mm"},
               "end": {"x": 210, "y": 10, "z": 10, "unit": "mm"}, "count": 23}),
    );
    let rows = path["samples"].as_array().unwrap();
    assert_eq!(rows.len(), 23);
    assert!(rows[0]["value"].is_null() && rows[22]["value"].is_null());
    assert!(rows[1..22].iter().all(|r| r["value"]["value"].is_number()));
    assert!((rows[22]["distance"]["value"].as_f64().unwrap() - 220.0).abs() < 1e-9);
    // Statics of the cantilever: V = -1000 N along Z (2 %), M = 1000 (200 - x) N mm about
    // Y (3 %), away from the ends (issue #156 tolerances).
    let cuts = c.ok(
        "section_forces",
        json!({"start": {"x": 40, "y": 10, "z": 10, "unit": "mm"},
               "end": {"x": 160, "y": 10, "z": 10, "unit": "mm"}, "stations": 5}),
    );
    for row in cuts["stations"].as_array().unwrap() {
        assert_eq!(row["cut"], true);
        let x = row["point"]["x"].as_f64().unwrap();
        let v = row["shear_2"]["value"].as_f64().unwrap();
        let m = row["bending_1"]["value"].as_f64().unwrap();
        assert_eq!(row["bending_1"]["unit"], "N·mm");
        let want_m = 1000.0 * (200.0 - x);
        println!("MCP section x = {x}: V = {v}, M = {m} (want {want_m})");
        assert!((v + 1000.0).abs() < 0.02 * 1000.0, "shear {v} at x = {x}");
        assert!((m - want_m).abs() < 0.03 * want_m, "moment {m} at x = {x}");
    }
    let spots = c.ok("hot_spots", json!({"count": 3}));
    let spots = spots["hot_spots"].as_array().unwrap();
    assert!(!spots.is_empty() && spots.len() <= 3);
    assert_eq!(spots[0]["value"], summary["max_von_mises"]);
    assert!(spots[0]["face"].as_u64().is_some());
    let low = c.ok(
        "hot_spots",
        json!({"field": "factor_of_safety", "count": 1}),
    );
    let low_fos = low["hot_spots"][0]["value"]["value"].as_f64().unwrap();
    assert!((low_fos - fos).abs() <= 1e-9 * fos);
    assert!(
        c.fails(
            "sample_points",
            json!({"field": "hoop", "points": [{"x": 1, "unit": "mm"}]})
        )
        .contains("axisymmetric")
    );
    assert!(
        c.fails("hot_spots", json!({"field": "nonsense"}))
            .contains("Unknown result")
    );
    // Result components in a coordinate system (issue #301): with local x = world Y and
    // local y = world -X (90 degrees about Z), the normal stress along local y is the
    // world sxx at every node, so its smallest and largest values are the world x
    // component's, to round-off.
    let cs = c.ok(
        "add_coordinate_system",
        json!({"name": "Turned", "origin": {"x": 0, "y": 0, "z": 0, "unit": "mm"},
               "angles": {"z": 90}}),
    )["created"][0]
        .as_u64()
        .unwrap();
    let world = c.ok("result_component", json!({"component": "x"}));
    let turned = c.ok(
        "result_component",
        json!({"component": "y", "coordinate_system": cs}),
    );
    assert_eq!(turned["label"], "Normal stress along Y (in 'Turned')");
    for key in ["min", "max"] {
        let w = world[key]["value"]["value"].as_f64().unwrap();
        let t = turned[key]["value"]["value"].as_f64().unwrap();
        assert!(
            (w - t).abs() <= 1e-9 * w.abs().max(1.0),
            "{key}: {w} vs {t}"
        );
        assert_eq!(world[key]["value"]["unit"], "MPa");
    }
    assert!(
        c.fails(
            "result_component",
            json!({"component": "xy", "quantity": "displacement"})
        )
        .contains("no shear")
    );
    // Take the coordinate system away again, so the undo steps below are unchanged.
    c.ok("undo", json!({}));

    // The same numbers as the solver gives for the saved project (what `simplesim-cli
    // solve` prints).
    let file = dir.path().join("saved.ssim");
    c.ok("project_save", json!({"path": file.to_str().unwrap()}));
    let project = simplesim_core::file::open(&file).unwrap();
    let id = project.studies[0].id;
    let direct = simplesim_solver::run_study(
        &project,
        id,
        |part, settings, ctl| {
            simplesim_mesh::mesh_part(part, settings, ctl).map_err(|e| e.to_string())
        },
        &simplesim_core::run::RunControl::new(),
    )
    .unwrap();
    let max = |v: &[f64]| v.iter().copied().fold(0.0_f64, f64::max);
    let vm = summary["max_von_mises"]["value"].as_f64().unwrap();
    assert!((vm - max(&direct.von_mises)).abs() <= 1e-9 * vm.abs().max(1.0));
    let disp = summary["max_displacement"]["value"].as_f64().unwrap();
    let want = max(&direct.displacement_magnitude());
    assert!((disp - want).abs() <= 1e-9 * want.abs().max(1.0));

    // Changing the study makes the old results stale; the summary says so.
    c.ok("add_load", json!({"kind": "gravity"}));
    assert!(
        c.fails("results_summary", json!({}))
            .contains("out of date")
    );

    // Undo walks back one tool call at a time.
    c.ok("undo", json!({}));
    let info = c.ok("project_info", json!({}));
    assert_eq!(info["studies"][0]["loads"].as_array().unwrap().len(), 1);
    c.ok("results_summary", json!({}));
    c.ok("undo", json!({})); // set_mesh
    c.ok("undo", json!({})); // load
    let info = c.ok("project_info", json!({}));
    assert!(info["studies"][0]["loads"].as_array().unwrap().is_empty());
    assert_eq!(info["studies"][0]["fixtures"].as_array().unwrap().len(), 1);
    c.ok("redo", json!({}));
    let info = c.ok("project_info", json!({}));
    assert_eq!(info["studies"][0]["loads"].as_array().unwrap().len(), 1);

    // Soft springs on (#157): the run and the summary always list the check line that
    // says so, not only when it warns.
    c.ok("set_solver_settings", json!({"free_parts": "soft_springs"}));
    let run = c.ok("run_study", json!({}));
    let summary = c.ok("results_summary", json!({}));
    for v in [&run, &summary] {
        let lines: Vec<&str> = v["checks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["text"].as_str().unwrap())
            .collect();
        assert!(
            lines.iter().any(|t| t.contains("Soft springs on")),
            "{lines:?}"
        );
    }
}

#[test]
fn inches_and_pounds_are_converted_at_the_edge() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut c = initialized();
    c.ok("import_part", json!({"path": cantilever_step(dir.path())}));
    let info = c.ok("project_info", json!({}));
    let tip_face = face_with_normal(&info, [1.0, 0.0, 0.0]);
    c.ok("set_mesh", json!({"size": {"value": 1, "unit": "in"}}));
    c.ok(
        "add_load",
        json!({"kind": "pressure", "faces": [tip_face],
        "pressure": {"value": 1000, "unit": "psi"}}),
    );
    c.ok(
        "add_load",
        json!({"kind": "force", "faces": [tip_face],
        "normal": {"value": 10, "unit": "lbf"}, "distribution": "per_face"}),
    );
    let id = c.ok("project_info", json!({}))["studies"][0]["id"]
        .as_u64()
        .unwrap();
    let file = dir.path().join("units.ssim");
    c.ok("project_save", json!({"path": file.to_str().unwrap()}));
    let project = simplesim_core::file::open(&file).unwrap();
    let study = project.study(simplesim_core::StudyId(id)).unwrap();
    let mesh = &project.mesh_cell(study.mesh_cell).unwrap().settings;
    assert_eq!(mesh.size, simplesim_core::MeshSize::Value { size: 25.4 });
    let loads = &project.load_cell(study.load_cell).unwrap().loads;
    let pressure = loads
        .iter()
        .find_map(|l| match &l.kind {
            simplesim_core::LoadKind::Pressure { value } => value.constant(),
            _ => None,
        })
        .unwrap();
    assert!((pressure - 1000.0 * 0.006894757293168361).abs() < 1e-9);
}

#[test]
fn a_gravity_load_and_a_displacement_fixture_use_the_typed_helpers() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut c = initialized();
    c.ok("import_part", json!({"path": cantilever_step(dir.path())}));
    let info = c.ok("project_info", json!({}));
    let face = face_with_normal(&info, [-1.0, 0.0, 0.0]);
    assert!(
        c.fails(
            "add_fixture",
            json!({"kind": "displacement", "faces": [face]})
        )
        .contains("at least one")
    );
    c.ok("add_fixture", json!({"kind": "displacement", "faces": [face],
        "x": {"value": 0, "unit": "mm"}, "y": {"value": 0, "unit": "mm"}, "z": {"value": 0, "unit": "mm"}}));
    c.ok("add_load", json!({"kind": "gravity"}));
    let info = c.ok("project_info", json!({}));
    assert_eq!(info["studies"][0]["loads"][0]["target"]["type"], "body");
    assert_eq!(info["studies"][0]["loads"][0]["kind"]["type"], "gravity");
}

/// A saved project with a part, 3D studies "One" and "Two" and a 2D study "Flat".
fn cells_project(dir: &std::path::Path) -> String {
    use simplesim_core::*;
    let mut s = Session::new(Project::new("Cells"));
    s.apply(Command::AddPart {
        name: "Plate".into(),
        step: StepFile::new("plate.step", b"x".to_vec()),
        faces: vec![],
        edges: Vec::new(),
    })
    .unwrap();
    for name in ["One", "Two"] {
        s.apply(Command::NewStudy {
            name: name.into(),
            dimension: Dimension::Solid3d,
            part: Some(PartId(1)),
            section: None,
        })
        .unwrap();
    }
    s.apply(Command::NewStudy2d {
        name: "Flat".into(),
        dimension: Dimension::PlaneStrain,
        part: PartId(1),
        section_name: "Cut".into(),
        source: SectionSource::Plane {
            origin: Vec3::default(),
            normal: Vec3::new(0.0, 0.0, 1.0),
        },
        axes: InPlaneAxes {
            u: Vec3::new(1.0, 0.0, 0.0),
            v: Vec3::new(0.0, 1.0, 0.0),
        },
        axis: None,
        edges: vec![],
    })
    .unwrap();
    let path = dir.join("cells.ssim");
    file::save(s.project(), &path).unwrap();
    path.to_str().unwrap().to_string()
}

#[test]
fn cell_tools_link_copy_unlink_duplicate_and_refuse_in_plain_english() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = initialized();
    c.ok("project_open", json!({"path": cells_project(dir.path())}));
    c.ok(
        "set_material",
        json!({"study": "One", "library": "aisi 1020"}),
    );

    // Link by name; project_info shows the summary and who shares it.
    c.ok(
        "link_cell",
        json!({"from": "One", "to": "Two", "cell": "material"}),
    );
    let info = c.ok("project_info", json!({}));
    let one = &info["studies"][0]["cell_info"]["material"];
    assert_eq!(one["summary"], "Steel, AISI 1020 hot rolled");
    assert_eq!(one["shared_with"].as_array().unwrap().len(), 1);
    assert_eq!(
        info["studies"][0]["cell_info"]["mesh"]["summary"],
        "Draft (Tet4)"
    );

    // One call is one undo step.
    c.ok("undo", json!({}));
    let info = c.ok("project_info", json!({}));
    assert!(
        info["studies"][0]["cell_info"]["material"]["shared_with"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    c.ok("redo", json!({}));

    // Unlink gives Two its own copy; unlinking again is refused.
    c.ok("unlink_cell", json!({"study": "Two", "cell": "material"}));
    let message = c.fails("unlink_cell", json!({"study": "Two", "cell": "material"}));
    assert!(message.contains("not linked"), "{message}");

    // Copy, with a 3D to 2D refusal that is plain English, never a panic.
    c.ok("copy_cell", json!({"from": 2, "to": "Two", "cell": "mesh"}));
    let message = c.fails(
        "link_cell",
        json!({"from": "One", "to": "Flat", "cell": "fixtures"}),
    );
    assert!(
        message.contains("Fixtures on faces cannot go to a 2D study"),
        "{message}"
    );
    let message = c.fails(
        "link_cell",
        json!({"from": "One", "to": "Flat", "cell": "mesh"}),
    );
    assert!(message.contains("Only the material"), "{message}");
    let message = c.fails(
        "link_cell",
        json!({"from": "One", "to": "Two", "cell": "wheels"}),
    );
    assert!(message.contains("Unknown cell"), "{message}");
    let message = c.fails("link_cell", json!({"from": "One", "cell": "mesh"}));
    assert!(message.contains("\"to\" is missing"), "{message}");

    // Duplicate: one undo step, new study first in `created`.
    let data = c.ok(
        "duplicate_study",
        json!({"study": "One", "name": "One copy"}),
    );
    assert_eq!(data["created"].as_array().unwrap().len(), 5);
    let info = c.ok("project_info", json!({}));
    assert_eq!(info["studies"].as_array().unwrap().len(), 4);
    assert_eq!(info["studies"][3]["name"], "One copy");
    c.ok("undo", json!({}));
    let info = c.ok("project_info", json!({}));
    assert_eq!(info["studies"].as_array().unwrap().len(), 3);
    assert!(info["problems"].as_array().unwrap().is_empty());
}

/// A saved project with a part (faces 1 and 2 flat, 100 and 300 mm²; face 3 round, axis
/// along Y through (10, 20, 0)) and one 3D study.
fn round_part_project(dir: &std::path::Path) -> String {
    use simplesim_core::*;
    let flat = |id: u32, area: f64| Face {
        id: FaceId(id),
        kind: FaceKind::Plane,
        area,
        centroid: Vec3::new(0.0, 0.0, 0.0),
        normal: Some(Vec3::new(0.0, 0.0, 1.0)),
        axis: None,
        radius: None,
        fingerprint: format!("plane {id}"),
    };
    let round = Face {
        id: FaceId(3),
        kind: FaceKind::Cylinder,
        area: 50.0,
        centroid: Vec3::new(10.0, 20.0, 0.0),
        normal: None,
        axis: Some(Axis {
            origin: Vec3::new(10.0, 20.0, 0.0),
            direction: Vec3::new(0.0, 1.0, 0.0),
        }),
        radius: Some(5.0),
        fingerprint: "cylinder 3".into(),
    };
    let mut s = Session::new(Project::new("Round"));
    s.apply(Command::AddPart {
        name: "Block".into(),
        step: StepFile::new("block.step", b"x".to_vec()),
        faces: vec![flat(1, 100.0), flat(2, 300.0), round],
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
    let path = dir.join("round.ssim");
    file::save(s.project(), &path).unwrap();
    path.to_str().unwrap().to_string()
}

#[test]
fn m6_fixture_and_load_kinds_take_explicit_units() {
    use simplesim_core::*;
    let dir = tempfile::tempdir().unwrap();
    let mut c = initialized();
    c.ok(
        "project_open",
        json!({"path": round_part_project(dir.path())}),
    );

    // Elastic: per area in lbf/in3, and a total that is shared over the face area.
    c.ok(
        "add_fixture",
        json!({"kind": "elastic", "faces": [1],
            "stiffness_per_area": {"value": 1000, "unit": "lbf/in3"}}),
    );
    c.ok(
        "add_fixture",
        json!({"kind": "elastic", "faces": [1, 2],
            "stiffness_total": {"value": 800, "unit": "N/mm"}}),
    );
    assert!(
        c.fails(
            "add_fixture",
            json!({"kind": "elastic", "faces": [1],
                "stiffness_per_area": {"value": 1, "unit": "MPa"}})
        )
        .contains("does not fit")
    );
    assert!(
        c.fails("add_fixture", json!({"kind": "elastic", "faces": [1]}))
            .contains("stiffness")
    );
    c.ok("add_fixture", json!({"kind": "hinge", "faces": [3]}));

    // Torque from the round face (reversed), and about Z through a point in metres.
    c.ok(
        "add_load",
        json!({"kind": "torque", "faces": [3], "reverse": true,
            "torque": {"value": 50, "unit": "N*m"}, "axis": {"from_face": true}}),
    );
    c.ok(
        "add_load",
        json!({"kind": "torque", "faces": [1],
            "torque": {"value": 10, "unit": "N*m"},
            "axis": {"direction": "z", "point": {"x": 0.01, "y": 0.02, "z": 0, "unit": "m"}}}),
    );
    assert!(
        c.fails(
            "add_load",
            json!({"kind": "torque", "faces": [1], "torque": {"value": 1, "unit": "N*m"},
                "axis": {"from_face": true}})
        )
        .contains("not round")
    );
    assert!(
        c.fails(
            "add_load",
            json!({"kind": "torque", "faces": [1, 3], "torque": {"value": 1, "unit": "N*m"},
                "axis": {"from_face": true}})
        )
        .contains("not round")
    );
    c.ok(
        "add_load",
        json!({"kind": "bearing", "faces": [3],
            "bearing": {"x": 0, "y": 0, "z": -100, "unit": "lbf"}}),
    );
    assert!(
        c.fails(
            "add_load",
            json!({"kind": "bearing", "faces": [3], "bearing": {"x": 0, "unit": "N"}})
        )
        .contains("zero")
    );

    let saved = dir.path().join("out.ssim");
    c.ok("project_save", json!({"path": saved.to_str().unwrap()}));
    let project = file::open(&saved).unwrap();
    let fixtures = &project.fixture_cells[0].fixtures;
    let FixtureKind::Elastic {
        stiffness_per_area: a,
    } = fixtures[0].kind
    else {
        panic!("not elastic");
    };
    // 1000 lbf/in3 = 1000 * 4.4482216152605 / 25.4^3 N/mm3.
    assert!(
        (a - 1000.0 * 4.4482216152605 / 25.4_f64.powi(3)).abs() < 1e-12,
        "{a}"
    );
    let FixtureKind::Elastic {
        stiffness_per_area: b,
    } = fixtures[1].kind
    else {
        panic!("not elastic");
    };
    assert!((b - 2.0).abs() < 1e-12, "{b}"); // 800 N/mm over 400 mm2
    assert_eq!(fixtures[2].kind, FixtureKind::Hinge);
    let loads = &project.load_cells[0].loads;
    let LoadKind::Torque { value, axis } = &loads[0].kind else {
        panic!("not a torque");
    };
    assert!((value - 50_000.0).abs() < 1e-9);
    assert_eq!(axis.direction, Vec3::new(0.0, -1.0, 0.0));
    assert_eq!(axis.origin, Vec3::new(10.0, 20.0, 0.0));
    let LoadKind::Torque { value, axis } = &loads[1].kind else {
        panic!("not a torque");
    };
    assert!((value - 10_000.0).abs() < 1e-9);
    assert!((axis.origin.x - 10.0).abs() < 1e-9 && (axis.origin.y - 20.0).abs() < 1e-9);
    let LoadKind::Bearing { force } = loads[2].kind else {
        panic!("not a bearing load");
    };
    assert!((force.z + 444.82216152605).abs() < 1e-9);
}

/// The CAD edge of `info`'s first part along Y at x = `x`, z = `z` (ends in mm).
fn edge_along_y(info: &Value, x: f64, z: f64) -> u64 {
    info["parts"][0]["edges"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| {
            let (s, t) = (&e["start"], &e["end"]);
            let at = |p: &Value, k: &str, v: f64| (p[k].as_f64().unwrap() - v).abs() < 1e-6;
            at(s, "x", x) && at(t, "x", x) && at(s, "z", z) && at(t, "z", z)
        })
        .map(|e| e["id"].as_u64().unwrap())
        .unwrap()
}

/// Issue #227 headless: project_info lists the part's CAD edges with units, and
/// add_fixture with "edges" holds the part along two lines; the study then runs and the
/// reactions balance the load. Kinds that need faces are refused in plain words.
#[test]
fn add_fixture_holds_a_part_along_its_edges() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut c = initialized();
    c.ok("import_part", json!({"path": cantilever_step(dir.path())}));
    let info = c.ok("project_info", json!({}));
    let edges = info["parts"][0]["edges"].as_array().unwrap();
    assert_eq!(edges.len(), 12, "a box has 12 edges");
    assert!(edges.iter().all(|e| e["kind"] == "line"));
    assert!(edges.iter().all(|e| e["length"]["unit"] == "mm"));
    let lengths: Vec<f64> = edges
        .iter()
        .map(|e| e["length"]["value"].as_f64().unwrap())
        .collect();
    assert_eq!(
        lengths.iter().filter(|l| (*l - 200.0).abs() < 1e-6).count(),
        4
    );
    let (bottom, top) = (
        edge_along_y(&info, 0.0, 0.0),
        edge_along_y(&info, 0.0, 20.0),
    );
    let tip = face_with_normal(&info, [1.0, 0.0, 0.0]);
    c.ok("set_material", json!({"library": "aisi 1020"}));
    assert!(
        c.fails("add_fixture", json!({"kind": "hinge", "edges": [bottom]}))
            .contains("needs faces")
    );
    c.ok(
        "add_fixture",
        json!({"kind": "fixed", "edges": [bottom, top], "name": "Two lines"}),
    );
    c.ok(
        "add_load",
        json!({"kind": "force", "faces": [tip],
        "force": {"x": 0, "y": 0, "z": -1, "unit": "kN"}}),
    );
    let info = c.ok("project_info", json!({}));
    let target = &info["studies"][0]["fixtures"][0]["target"];
    assert_eq!(target["type"], "part_edges");
    assert_eq!(target["edges"], json!([bottom, top]));
    c.ok("run_study", json!({}));
    let summary = c.ok("results_summary", json!({}));
    assert!((summary["reaction_total"]["z"].as_f64().unwrap() - 1000.0).abs() < 1.0);
    assert_eq!(summary["all_checks_ok"], true);
}

#[test]
fn write_report_needs_a_path_and_writes_a_pdf_for_the_bracket() {
    let mut c = initialized();
    assert!(c.fails("write_report", json!({})).contains("\"path\""));
    if !gmsh() {
        return;
    }
    let bracket =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/bracket.ssim");
    c.ok("project_open", json!({"path": bracket.to_str().unwrap()}));
    c.ok(
        "set_report_settings",
        json!({"title": "Bracket via the AI", "notes": "Written by write_report."}),
    );
    let dir = tempfile::tempdir().unwrap();
    let pdf = dir.path().join("r.pdf");
    // `SIMPLESIM_APP` is not changed here (tests share the process): without a `simplesim`
    // program next to the tests the report has no pictures, and the reply says so.
    let data = c.ok("write_report", json!({"path": pdf.to_str().unwrap()}));
    assert_eq!(data["path"], pdf.to_str().unwrap());
    let bytes = std::fs::read(&pdf).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    assert!(String::from_utf8_lossy(&bytes).contains("Bracket via the AI"));
}
