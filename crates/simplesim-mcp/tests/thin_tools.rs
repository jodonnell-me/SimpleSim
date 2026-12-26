//! Shells and beams without the window, through the MCP tools (issue #373): one shell study and
//! one beam study are made, run and read, and compared with beam theory and with the solver
//! called directly.
//!
//! Hand formulas (cantilever of length L with a force P at the free end): largest bending
//! stress σ = M c / I = P L c / I, movement of the end δ = P L³ / (3 E I). Budynas & Nisbett,
//! *Shigley's Mechanical Engineering Design*, 10th ed., eq. 3-24 and table A-9 case 1. With
//! Poisson's ratio 0 a plate strip held along one edge bends exactly like that beam.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use serde_json::{Value, json};
use simplesim_core::file;
use simplesim_core::run::{RunControl, RunResults};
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

fn ok(server: &mut Server, name: &str, args: Value) -> Value {
    let (bad, body) = call(server, name, args);
    assert!(!bad, "{name}: {body}");
    body
}

fn refused(server: &mut Server, name: &str, args: Value, says: &str) {
    let (bad, body) = call(server, name, args);
    assert!(bad, "{name}: {body}");
    let message = body["message"].as_str().unwrap();
    assert!(message.contains(says), "{name}: {message}");
}

fn close(value: &Value, expected: f64, share: f64, what: &str) {
    let v = value.as_f64().unwrap_or_else(|| panic!("{what}: {value}"));
    assert!(
        (v - expected).abs() <= share * expected.abs(),
        "{what}: {v}, expected {expected}"
    );
}

fn gmsh() -> bool {
    if simplesim_mesh::is_available() {
        return true;
    }
    assert!(std::env::var("SIMPLESIM_REQUIRE_GMSH").is_err());
    false
}

/// The same study of the saved project, run by the solver without the MCP tools.
fn direct(server: &mut Server, path: &std::path::Path) -> RunResults {
    ok(server, "project_save", json!({"path": path}));
    let project = file::open(path).unwrap();
    simplesim_solver::adaptive::run(
        &project,
        project.studies[0].id,
        &simplesim_mesh::GmshMesher,
        &RunControl::new(),
    )
    .unwrap()
}

fn steel_without_poisson(server: &mut Server) {
    ok(
        server,
        "set_material",
        json!({"custom": {"name": "Test steel", "poisson_ratio": 0.0,
            "youngs_modulus": {"value": 210000, "unit": "MPa"},
            "density": {"value": 7850, "unit": "kg/m3"},
            "yield_strength": {"value": 300, "unit": "MPa"}}}),
    );
}

/// The number of the edge of part 1 whose middle is at this x.
fn edge_at(info: &Value, x: f64) -> u64 {
    let part = &info["data"]["parts"][0];
    let shell: Vec<u64> = (part["shell"]["edges"].as_array().unwrap().iter())
        .map(|e| e.as_u64().unwrap())
        .collect();
    (part["edges"].as_array().unwrap().iter())
        .find(|e| {
            shell.contains(&e["id"].as_u64().unwrap())
                && (e["midpoint"]["x"].as_f64().unwrap() - x).abs() < 1e-6
        })
        .unwrap()["id"]
        .as_u64()
        .unwrap()
}

#[test]
fn a_shell_study_is_made_run_and_read() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let step = dir.path().join("strip.step");
    std::fs::write(
        &step,
        simplesim_mesh::testing::box_step([100.0, 20.0, 2.0]).unwrap(),
    )
    .unwrap();
    let mut s = Server::new();
    ok(&mut s, "import_part", json!({"path": step}));
    let info = ok(&mut s, "project_info", json!({}));
    let top = (info["data"]["parts"][0]["faces"].as_array().unwrap().iter())
        .find(|f| f["normal"]["z"].as_f64() == Some(1.0))
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let made = ok(&mut s, "make_shell", json!({"faces": [top]}));
    close(
        &made["data"]["faces"][0]["measured"]["value"],
        2.0,
        1e-6,
        "thickness",
    );
    let info = ok(&mut s, "project_info", json!({}));
    let (held, pushed) = (edge_at(&info, 0.0), edge_at(&info, 100.0));
    steel_without_poisson(&mut s);
    ok(
        &mut s,
        "add_fixture",
        json!({"kind": "fixed", "edges": [held]}),
    );
    ok(
        &mut s,
        "add_load",
        json!({"kind": "force", "edges": [pushed],
            "force": {"z": -10, "unit": "N"}}),
    );
    let run = ok(&mut s, "run_study", json!({}));
    let data = &run["data"];
    // σ = 6 P L / (b t²) = 75 MPa; δ = P L³ / (3 E b t³/12) = 1.190 mm.
    close(&data["max_displacement"]["value"], 1.1905, 0.01, "movement");
    let shell = &data["shells_and_beams"]["shells"][0];
    for side in ["top", "bottom"] {
        close(
            &shell["highest_von_mises_by_side"][side]["von_mises"]["value"],
            75.0,
            0.03,
            side,
        );
    }
    assert!(shell["highest_von_mises_by_side"]["middle"].is_object());
    close(
        &shell["highest_of_both_sides"]["von_mises"]["value"],
        75.0,
        0.03,
        "both sides",
    );
    close(&data["min_factor_of_safety"]["value"], 4.0, 0.03, "safety");
    close(&data["reaction_total"]["z"], 10.0, 1e-6, "reaction");

    let results = direct(&mut s, &dir.path().join("strip.ssim"));
    close(
        &data["max_von_mises"]["value"],
        results.highest_von_mises(),
        1e-9,
        "solver",
    );
    // The report has the shell.
    let report = dir.path().join("strip.pdf");
    ok(&mut s, "write_report", json!({"path": report}));
    assert!(std::fs::read(&report).unwrap().starts_with(b"%PDF"));
    let project = file::open(&dir.path().join("strip.ssim")).unwrap();
    let document = simplesim_report::build(&simplesim_report::ReportInput {
        project: &project,
        study: project.studies[0].id,
        results: Some(&results),
        pictures: Default::default(),
        logo: None,
        date: "2026-01-01".into(),
        criterion: Default::default(),
        results_stale: false,
        advanced: false,
    })
    .unwrap();
    let text = format!("{:?}", document.blocks);
    for says in ["Shells", "2 mm (measured)", "Higher of both sides"] {
        assert!(text.contains(says), "{says}");
    }
    // Undo takes the shell back in one step each.
    for _ in 0..4 {
        ok(&mut s, "undo", json!({}));
    }
    let info = ok(&mut s, "project_info", json!({}));
    assert!(info["data"]["parts"][0]["shell"].is_null());
}

/// A cantilever of 1000 mm, 20 mm high and 10 mm wide, with 100 N down at its end.
fn cantilever(s: &mut Server, length: f64) {
    ok(s, "project_new", json!({"name": "Beam"}));
    ok(
        s,
        "add_cross_section",
        json!({"name": "Bar", "shape": {"type": "rectangle", "height": 20, "width": 10,
            "unit": "mm"}}),
    );
    ok(
        s,
        "add_frame",
        json!({"points": [{"x": 0, "unit": "mm"}, {"x": length, "unit": "mm"}],
            "section": "Bar"}),
    );
    steel_without_poisson(s);
    ok(
        s,
        "add_fixture",
        json!({"kind": "fixed", "frame": "Frame 1", "points": [1]}),
    );
    ok(
        s,
        "add_load",
        json!({"kind": "force", "points": [2], "frame": "Frame 1",
            "force": {"z": -100, "unit": "N"}}),
    );
}

#[test]
fn a_beam_study_is_made_run_and_read() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::new();
    cantilever(&mut s, 1000.0);
    let run = ok(&mut s, "run_study", json!({}));
    let data = &run["data"];
    // σ = P L c / I = 100·1000·10 / (10·20³/12) = 150 MPa; δ = P L³ / (3 E I) = 23.81 mm.
    close(&data["max_von_mises"]["value"], 150.0, 0.005, "stress");
    close(&data["max_displacement"]["value"], 23.81, 0.005, "movement");
    close(&data["min_factor_of_safety"]["value"], 2.0, 0.005, "safety");
    let beam = &data["shells_and_beams"]["frames"][0]["beams"][0];
    close(
        &beam["highest_stress"]["von_mises"]["value"],
        150.0,
        0.005,
        "beam stress",
    );
    let held = &beam["forces_at_end_a"];
    let moments = [&held["bending_y"]["value"], &held["bending_z"]["value"]];
    let largest = (moments.iter())
        .map(|m| m.as_f64().unwrap().abs())
        .fold(0.0, f64::max);
    close(&json!(largest), 100_000.0, 0.001, "moment at the held end");
    assert_eq!(data["warnings"], json!([]));

    let along = ok(&mut s, "beam_results", json!({"beam": 1}));
    let stations = along["data"]["stations"].as_array().unwrap();
    assert!(stations.len() > 2);
    close(
        &stations[0]["highest_von_mises"]["value"],
        150.0,
        0.005,
        "first",
    );

    let results = direct(&mut s, &dir.path().join("beam.ssim"));
    close(
        &data["max_von_mises"]["value"],
        results.highest_von_mises(),
        1e-9,
        "solver",
    );
    let report = dir.path().join("beam.pdf");
    ok(&mut s, "write_report", json!({"path": report}));

    // Between 3 and 10 times as long as high: a warning, clearly in the reply.
    cantilever(&mut s, 100.0);
    let run = ok(&mut s, "run_study", json!({}));
    assert!(
        run["message"].as_str().unwrap().contains("WARNING:"),
        "{run}"
    );
    assert!(!run["data"]["warnings"].as_array().unwrap().is_empty());
    // Below 3 times the run stops, with the whole reason.
    cantilever(&mut s, 40.0);
    refused(&mut s, "run_study", json!({}), "times as long");
}

#[test]
fn surfaces_and_lines_are_imported_joined_and_switched() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let step = dir.path().join("post.step");
    let script = "Rectangle(1) = {0, 0, 0, 100, 20};\n\
        Point(101) = {50, 10, 0};\nPoint(102) = {50, 10, 200};\nLine(101) = {101, 102};";
    std::fs::write(
        &step,
        simplesim_mesh::testing::cad_of_script(script, "step").unwrap(),
    )
    .unwrap();
    let mut s = Server::new();
    let list = ok(&mut s, "list_cad_items", json!({"path": step}));
    assert_eq!(list["data"]["items"].as_array().unwrap().len(), 2, "{list}");
    let made = ok(&mut s, "import_cad", json!({"path": step}));
    assert_eq!(made["data"]["parts"].as_array().unwrap().len(), 1);
    assert_eq!(made["data"]["frames"].as_array().unwrap().len(), 1);
    ok(
        &mut s,
        "set_shell",
        json!({"thickness": {"value": 2, "unit": "mm"}}),
    );
    // A beam touches a sheet by its real outline, so joints are found once it has one.
    ok(
        &mut s,
        "add_cross_section",
        json!({"name": "Rod", "shape": {"type": "round_bar", "diameter": 6, "unit": "mm"}}),
    );
    ok(&mut s, "set_beams", json!({"section": "Rod"}));
    let joints = ok(&mut s, "list_joints", json!({}));
    let rows = joints["data"]["joints"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{joints}");
    let id = rows[0]["id"].as_u64().unwrap();
    ok(&mut s, "switch_joint", json!({"joint": id, "on": false}));
    let joints = ok(&mut s, "list_joints", json!({}));
    assert_eq!(joints["data"]["joints"][0]["suppressed"], json!(true));
    ok(&mut s, "undo", json!({}));

    // Run it: the force on the post goes through the joint into the plate.
    let info = ok(&mut s, "project_info", json!({}));
    let held = edge_at(&info, 0.0);
    steel_without_poisson(&mut s);
    ok(
        &mut s,
        "add_fixture",
        json!({"kind": "fixed", "edges": [held]}),
    );
    ok(
        &mut s,
        "add_load",
        json!({"kind": "force", "frame": "post lines", "points": [2],
            "force": {"z": -10, "unit": "N"}}),
    );
    let run = ok(&mut s, "run_study", json!({}));
    let joint = &run["data"]["assembly"]["joints"][0];
    close(
        &json!(joint["force_on_first_part"]["z"].as_f64().map(f64::abs)),
        10.0,
        1e-3,
        "joint force",
    );

    // Points, beams and hinges of the frame.
    let added = ok(
        &mut s,
        "add_beams",
        json!({"points": [{"x": 80, "y": 10, "z": 200, "unit": "mm"}], "beams": [[2, 3]]}),
    );
    assert_eq!(added["data"]["points"], json!([3]), "{added}");
    ok(&mut s, "set_beams", json!({"beams": [2], "hinge_b": true}));
    ok(
        &mut s,
        "move_beam_points",
        json!({"points": [{"id": 3, "x": 90, "unit": "mm"}]}),
    );
    let info = ok(&mut s, "project_info", json!({}));
    let frame = &info["data"]["frames"][0];
    assert_eq!(frame["beams"][1]["hinge_b"], json!(true));
    assert_eq!(frame["points"][2]["position"]["x"], json!(90.0));
    // Every line and a number that is not there: nothing is deleted.
    for (args, says) in [
        (json!({"beams": [1, 2, 99]}), "no beam 99"),
        (json!({"beams": [1, 2], "points": [99]}), "no point 99"),
        (json!({"all": true, "points": [99]}), "no point 99"),
    ] {
        refused(&mut s, "delete_beams", args, says);
    }
    let kept = ok(&mut s, "project_info", json!({}));
    assert_eq!(kept["data"]["frames"][0]["beams"], frame["beams"]);
    ok(&mut s, "delete_beams", json!({"beams": [2], "points": [3]}));
}

#[test]
fn refusals_come_through_whole() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::new();
    let step = dir.path().join("block.step");
    std::fs::write(
        &step,
        simplesim_mesh::testing::box_step([50.0, 50.0, 50.0]).unwrap(),
    )
    .unwrap();
    ok(&mut s, "import_part", json!({"path": step}));
    ok(
        &mut s,
        "add_frame",
        json!({"points": [{"x": 25, "y": 25, "z": 50, "unit": "mm"},
            {"x": 25, "y": 25, "z": 150, "unit": "mm"}]}),
    );
    refused(
        &mut s,
        "add_joint",
        json!({"a": {"frame": "Frame 1", "points": [1]}, "b": {"part": "block", "faces": [1]}}),
        "Beams can only be joined to a part calculated as a shell.",
    );
    refused(&mut s, "make_shell", json!({"faces": [1]}), "thin");
}

/// Two strips of 3 mm that overlap, with a hole of 9 mm in the middle of the overlap, as one
/// file with two surfaces.
const LAP: &str = "Rectangle(1) = {-80, -20, 0, 100, 40};
Disk(101) = {0, 0, 0, 4.5};
BooleanDifference{ Surface{1}; Delete; }{ Surface{101}; Delete; }
Rectangle(2) = {-20, -20, 3, 100, 40};
Disk(102) = {0, 0, 3, 4.5};
BooleanDifference{ Surface{2}; Delete; }{ Surface{102}; Delete; }";

#[test]
fn a_bolt_and_a_pin_go_through_holes_in_sheets() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let step = dir.path().join("lap.step");
    std::fs::write(
        &step,
        simplesim_mesh::testing::cad_of_script(LAP, "step").unwrap(),
    )
    .unwrap();
    let at = |z: i32| json!({"part": "lap", "circle_at": {"x": 0, "y": 0, "z": z, "unit": "mm"}});
    for connector in [
        json!({"kind": "bolt", "head": at(3), "nut": at(0), "strength": "8.8"}),
        json!({"kind": "pin", "holes": [at(3), at(0)], "library": "Steel, AISI 1020 hot rolled", "hold_sliding": true}),
    ] {
        let mut s = Server::new();
        ok(&mut s, "import_cad", json!({"path": step}));
        ok(
            &mut s,
            "set_shell",
            json!({"thickness": {"value": 3, "unit": "mm"}}),
        );
        // The bolt or pin alone holds the two strips.
        let joints = ok(&mut s, "list_joints", json!({}));
        for joint in joints["data"]["joints"].as_array().unwrap() {
            ok(
                &mut s,
                "switch_joint",
                json!({"joint": joint["id"], "on": false}),
            );
        }
        let info = ok(&mut s, "project_info", json!({}));
        let (held, pushed) = (edge_at(&info, -80.0), edge_at(&info, 80.0));
        steel_without_poisson(&mut s);
        ok(
            &mut s,
            "add_fixture",
            json!({"kind": "fixed", "edges": [held]}),
        );
        ok(
            &mut s,
            "add_load",
            json!({"kind": "force", "edges": [pushed], "force": {"x": 1000, "unit": "N"}}),
        );
        // Stops the turn about the bolt or pin and takes nothing.
        ok(
            &mut s,
            "add_fixture",
            json!({"kind": "displacement", "edges": [pushed], "y": {"value": 0, "unit": "mm"}}),
        );
        ok(&mut s, "add_connector", connector.clone());
        let run = ok(&mut s, "run_study", json!({}));
        // Statics: all of the 1000 N go across the bolt or pin.
        let found = &run["data"]["assembly"]["connectors"][0];
        close(&found["shear"]["value"], 1000.0, 0.005, "shear");
    }
}

#[test]
fn a_connector_that_cannot_go_on_a_sheet_is_refused_with_the_reason() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let step = dir.path().join("lap.step");
    std::fs::write(
        &step,
        simplesim_mesh::testing::cad_of_script(LAP, "step").unwrap(),
    )
    .unwrap();
    let mut s = Server::new();
    ok(&mut s, "import_cad", json!({"path": step}));
    let at = |z: i32| json!({"part": "lap", "circle_at": {"x": 0, "y": 0, "z": z, "unit": "mm"}});
    refused(
        &mut s,
        "add_connector",
        json!({"kind": "rigid_link", "a": at(0), "b": at(3)}),
        "faces",
    );
    let face = |n: u32| json!({"part": "lap", "faces": [n]});
    refused(
        &mut s,
        "add_connector",
        json!({"kind": "bolt", "head": at(3), "thread": face(1), "size": "M8", "strength": "8.8"}),
        "a part calculated as a shell has no wall for a thread",
    );
}
