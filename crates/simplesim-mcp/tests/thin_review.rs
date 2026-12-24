//! What the review of the shell and beam tools found (issue #373), each through the tools.
//!
//! The signs of the beam forces are checked against a cantilever: a beam held at one end with a
//! force at the other has its pull on the side it is bent away from, and the moment at the held
//! end is force times length (Budynas & Nisbett, *Shigley's Mechanical Engineering Design*,
//! 10th ed., table A-9 case 1).

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use simplesim_core::{Command, DesignValue, Project, Session, file};
use simplesim_mcp::Server;
use simplesim_mcp::live::{LiveReply, LiveSession, MemoryHost};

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

/// The message of a call that must be refused with all of `says` in it.
fn refused(server: &mut Server, name: &str, args: Value, says: &[&str]) {
    let (bad, body) = call(server, name, args.clone());
    assert!(bad, "{name} {args}: {body}");
    let message = body["message"].as_str().unwrap();
    for s in says {
        assert!(message.contains(s), "{name} {args}: {message}");
    }
}

fn gmsh() -> bool {
    if simplesim_mesh::is_available() {
        return true;
    }
    assert!(std::env::var("SIMPLESIM_REQUIRE_GMSH").is_err());
    false
}

fn write(dir: &Path, name: &str, bytes: Vec<u8>) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn script_file(dir: &Path, name: &str, script: &str) -> PathBuf {
    let bytes = simplesim_mesh::testing::cad_of_script(script, "step").unwrap();
    write(dir, name, bytes)
}

fn block(dir: &Path, name: &str, size: [f64; 3]) -> PathBuf {
    write(dir, name, simplesim_mesh::testing::box_step(size).unwrap())
}

fn line_script(length: u32) -> String {
    format!("Point(1) = {{0, 0, 0}};\nPoint(2) = {{{length}, 0, 0}};\nLine(1) = {{1, 2}};")
}

fn saved(server: &mut Server, dir: &Path) -> Project {
    let path = dir.join("saved.ssim");
    ok(server, "project_save", json!({"path": path}));
    file::open(&path).unwrap()
}

/// Makes a shell of the top face of the only part; gives the number of the edge at x = 0.
fn shell_of_strip(s: &mut Server) -> u64 {
    let info = ok(s, "project_info", json!({}));
    let top = (info["data"]["parts"][0]["faces"].as_array().unwrap().iter())
        .find(|f| f["normal"]["z"].as_f64() == Some(1.0))
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    ok(s, "make_shell", json!({"faces": [top]}));
    let info = ok(s, "project_info", json!({}));
    let part = &info["data"]["parts"][0];
    let shell: Vec<u64> = (part["shell"]["edges"].as_array().unwrap().iter())
        .map(|e| e.as_u64().unwrap())
        .collect();
    (part["edges"].as_array().unwrap().iter())
        .find(|e| {
            shell.contains(&e["id"].as_u64().unwrap())
                && e["midpoint"]["x"].as_f64().unwrap().abs() < 1e-6
        })
        .unwrap()["id"]
        .as_u64()
        .unwrap()
}

fn push(edge: u64) -> Value {
    json!({"kind": "force", "name": "Push", "edges": [edge],
        "force": {"x": 0, "y": 0, "z": -10, "unit": "N"}})
}

#[test]
fn a_newer_file_replaces_surfaces_and_beam_lines() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let sheet = script_file(
        dir.path(),
        "sheet.step",
        "Rectangle(1) = {0, 0, 0, 100, 20};",
    );
    // The same face, and one more above it.
    let longer = script_file(
        dir.path(),
        "sheet2.step",
        "Rectangle(1) = {0, 0, 0, 100, 20};\nRectangle(2) = {0, 0, 50, 100, 20};",
    );
    let mut s = Server::new();
    ok(&mut s, "import_cad", json!({"path": sheet}));
    ok(
        &mut s,
        "set_shell",
        json!({"thickness": {"value": 2, "unit": "mm"}}),
    );
    ok(&mut s, "replace_part", json!({"path": longer}));
    let p = saved(&mut s, dir.path());
    assert_eq!(p.parts[0].step.file_name, "sheet2.step");
    assert_eq!(p.parts[0].shell.as_ref().unwrap().faces[0].typed, Some(2.0));

    let line = script_file(dir.path(), "line.step", &line_script(500));
    let longer = script_file(dir.path(), "line2.step", &line_script(600));
    let mut s = Server::new();
    ok(&mut s, "import_cad", json!({"path": line}));
    refused(
        &mut s,
        "replace_part",
        json!({"path": longer}),
        &["replace_frame"],
    );
    refused(
        &mut s,
        "replace_frame",
        json!({"path": longer, "frme": 1}),
        &["\"frame\""],
    );
    ok(&mut s, "replace_frame", json!({"path": longer}));
    let p = saved(&mut s, dir.path());
    let f = &p.frames[0];
    assert_eq!(f.source.as_ref().unwrap().step.file_name, "line2.step");
    let far = f.points.iter().map(|p| p.position.x).fold(0.0, f64::max);
    assert!((far - 600.0).abs() < 1e-6, "{far}");
}

#[test]
fn a_replaced_solid_of_a_shell_is_measured_again_in_the_same_undo_step() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let step = block(dir.path(), "strip.step", [100.0, 20.0, 2.0]);
    let thicker = block(dir.path(), "strip2.step", [100.0, 20.0, 3.0]);
    let mut s = Server::new();
    ok(&mut s, "import_part", json!({"path": step}));
    shell_of_strip(&mut s);
    let before = saved(&mut s, dir.path());
    let said = ok(&mut s, "replace_part", json!({"path": thicker}));
    assert!(said["message"].as_str().unwrap().contains("3 mm"), "{said}");
    let p = saved(&mut s, dir.path());
    let shell = p.parts[0].shell.as_ref().unwrap();
    assert!((shell.faces[0].measured.unwrap() - 3.0).abs() < 1e-6);
    assert!(!shell.edges.is_empty());
    // A load on an edge that is not on the shell is refused again.
    let other = (p.parts[0].edges.iter())
        .find(|e| !shell.edges.contains(&e.id))
        .unwrap()
        .id
        .0;
    refused(
        &mut s,
        "add_load",
        push(u64::from(other)),
        &["not in its shell"],
    );
    ok(&mut s, "undo", json!({}));
    assert_eq!(saved(&mut s, dir.path()).parts, before.parts);
}

#[test]
fn a_part_with_an_edge_load_says_why_it_stays_a_shell() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let step = block(dir.path(), "strip.step", [100.0, 20.0, 2.0]);
    let mut s = Server::new();
    ok(&mut s, "import_part", json!({"path": step}));
    let edge = shell_of_strip(&mut s);
    ok(&mut s, "add_load", push(edge));
    refused(
        &mut s,
        "set_part_solid",
        json!({}),
        &["'Push'", "cannot be a solid", "Delete it, or move it"],
    );
}

#[test]
fn what_would_not_be_read_is_refused() {
    let mut s = Server::new();
    ok(
        &mut s,
        "add_frame",
        json!({"points": [{"x": 0, "unit": "mm"}, {"x": 100, "unit": "mm"}]}),
    );
    ok(
        &mut s,
        "add_cross_section",
        json!({"name": "R", "shape": {"type": "rectangle", "height": 10, "width": 5, "unit": "mm"}}),
    );
    ok(&mut s, "set_beams", json!({"section": "R"}));
    let moved = |p: Value| json!({ "points": [p] });
    for (name, args, says) in [
        (
            "move_beam_points",
            moved(json!({"id": 2, "X": 5, "unit": "mm"})),
            "\"x\"",
        ),
        ("move_beam_points", moved(json!({"id": 2})), "\"x\""),
        ("move_beam_points", json!({"points": []}), "empty"),
        ("set_beams", json!({"hinge": true}), "\"hinge_a\""),
        ("set_beams", json!({"beams": [], "hinge_a": true}), "empty"),
        ("set_beams", json!({"section": "R"}), "Nothing would change"),
        ("set_beams", json!({"direction": {"X": 0, "z": 1}}), "\"x\""),
        ("set_shell", json!({"positon": "top"}), "\"position\""),
        (
            "set_shell",
            json!({"faces": [], "position": "top"}),
            "empty",
        ),
        (
            "add_cross_section",
            json!({"shape": {"type": "rectangle", "height": 1, "width": 1, "wall": 1, "unit": "mm"}}),
            "\"wall\"",
        ),
        ("switch_joint", json!({"joint": 1, "of": false}), "\"on\""),
        ("beam_results", json!({"beam": 1, "fram": 1}), "\"frame\""),
        ("list_joints", json!({"studdy": 1}), "\"study\""),
    ] {
        refused(&mut s, name, args, &[says]);
    }
    // None of them left an undo step: the last one is still the section of the beams.
    let undone = ok(&mut s, "undo", json!({}));
    assert!(
        saved(&mut s, tempfile::tempdir().unwrap().path()).frames[0].beams[0]
            .section
            .is_none(),
        "{undone}"
    );
}

#[test]
fn design_study_settings_of_shells_and_beams_refuse_unread_keys() {
    let mut s = Server::new();
    ok(
        &mut s,
        "add_frame",
        json!({"points": [{"x": 0, "unit": "mm"}, {"x": 100, "unit": "mm"}]}),
    );
    ok(
        &mut s,
        "add_cross_section",
        json!({"name": "R", "shape": {"type": "rectangle", "height": 10, "width": 5, "unit": "mm"}}),
    );
    ok(&mut s, "set_beams", json!({"section": "R"}));
    let p = saved(&mut s, tempfile::tempdir().unwrap().path());
    let section = p.cross_sections[0].id.0;
    let study =
        |setting: Value, values: Value| json!({"name": "D", "setting": setting, "values": values});
    let range = json!({"from": 10, "to": 20, "steps": 2});
    let good = json!({"cross_section": section, "field": "height"});
    refused(
        &mut s,
        "add_design_study",
        study(
            json!({"cross_section": section, "feild": "height", "field": "height"}),
            range.clone(),
        ),
        &["\"field\""],
    );
    refused(
        &mut s,
        "add_design_study",
        study(
            good.clone(),
            json!({"from": 1, "to": 2, "steps": 2, "unit": "in"}),
        ),
        &["mm", "\"unit\""],
    );
    refused(
        &mut s,
        "add_design_study",
        study(json!({"thickness_of": 1, "face": [1]}), range.clone()),
        &["\"faces\""],
    );
    refused(
        &mut s,
        "add_design_study",
        study(json!({"thickness_of": 1, "faces": []}), range.clone()),
        &["\"faces\" is an empty list"],
    );
    ok(&mut s, "add_design_study", study(good, range));
}

#[test]
fn a_row_note_of_a_design_study_is_in_the_table() {
    let mut s = Server::new();
    ok(
        &mut s,
        "add_frame",
        json!({"points": [{"x": 0, "unit": "mm"}, {"x": 100, "unit": "mm"}]}),
    );
    ok(
        &mut s,
        "add_cross_section",
        json!({"name": "R", "shape": {"type": "rectangle", "height": 10, "width": 5, "unit": "mm"}}),
    );
    ok(&mut s, "set_beams", json!({"section": "R"}));
    let section = saved(&mut s, tempfile::tempdir().unwrap().path()).cross_sections[0]
        .id
        .0;
    ok(
        &mut s,
        "add_design_study",
        json!({"name": "D", "setting": {"cross_section": section, "field": "height"},
            "values": {"from": 10, "to": 20, "steps": 2}}),
    );
    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::new(saved(&mut s, dir.path()));
    let id = session.project().design_studies[0].id;
    let mut row = session.project().design_studies[0].table[0].clone();
    row.value = DesignValue::Number { value: 10.0 };
    row.note = Some("joint 'A' is gone".into());
    session
        .apply(Command::RecordDesignRow {
            id,
            index: 0,
            row: row.clone(),
        })
        .unwrap();
    let text = simplesim_mcp::design_run::table_text(session.project(), id, &[row.clone()]);
    assert!(text.contains("joint 'A' is gone"), "{text}");
    let json = simplesim_mcp::design_run::rows_json(session.project(), id, &[row]);
    assert!(json.to_string().contains("joint 'A' is gone"), "{json}");
}

#[test]
fn beam_forces_say_their_signs_and_match_a_cantilever() {
    if !gmsh() {
        return;
    }
    let mut s = Server::new();
    ok(
        &mut s,
        "add_frame",
        json!({"points": [{"x": 0, "unit": "mm"}, {"x": 500, "unit": "mm"}]}),
    );
    ok(
        &mut s,
        "add_cross_section",
        json!({"name": "R", "shape": {"type": "rectangle", "height": 20, "width": 20, "unit": "mm"}}),
    );
    ok(&mut s, "set_beams", json!({"section": "R"}));
    // A beams-only study without material speaks of the frame, not of a part.
    ok(
        &mut s,
        "add_fixture",
        json!({"kind": "fixed", "points": [1]}),
    );
    ok(
        &mut s,
        "add_load",
        json!({"kind": "force", "points": [2], "force": {"y": 100, "z": -200, "unit": "N"}}),
    );
    refused(
        &mut s,
        "run_study",
        json!({}),
        &["material for the frame of beams"],
    );
    ok(
        &mut s,
        "set_material",
        json!({"library": "Steel, AISI 1020 hot rolled"}),
    );
    let run = ok(&mut s, "run_study", json!({}));
    let data = ok(&mut s, "beam_results", json!({"beam": 1}))["data"].clone();
    let signs = data["signs"].as_str().unwrap();
    for says in [
        "part of the beam beyond a cut (towards end b) puts on the part before it",
        "A bending y above zero pulls the side of the section at z above zero",
        "A bending z above zero presses the side at y above zero",
    ] {
        assert!(signs.contains(says), "{signs}");
    }
    assert_eq!(run["data"]["shells_and_beams"]["signs"], data["signs"]);
    // x = +X, y = up (+Z), z = x × y = -Y.
    assert_eq!(data["axes"]["y"], json!([0.0, 0.0, 1.0]));
    let held = &data["forces_at_end_a"];
    let value = |k: &str| held[k]["value"].as_f64().unwrap();
    // 200 N down: along -y, and 100 N.m that pulls the top (+y), so bending z is below zero.
    assert!((value("shear_y") + 200.0).abs() < 1.0, "{held}");
    let per_metre = |k: &str| match held[k]["unit"].as_str().unwrap() {
        "N*m" | "N·m" => 1000.0 * value(k),
        _ => value(k),
    };
    assert!(
        (per_metre("bending_z") + 200.0 * 500.0).abs() < 500.0,
        "{held}"
    );
    // 100 N towards +Y bends about the beam's y and pulls the side z above zero (-Y).
    assert!(
        (per_metre("bending_y") - 100.0 * 500.0).abs() < 500.0,
        "{held}"
    );
    // The stress there agrees: the pull is at y above zero and z above zero.
    let high = &data["highest_stress"];
    let v = |k: &str| high[k]["value"].as_f64().unwrap();
    assert!(v("along_beam") * v("section_y") > 0.0, "{high}");
    assert!(v("along_beam") * v("section_z") > 0.0, "{high}");
}

#[test]
fn an_inch_project_shows_inches() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let step = block(dir.path(), "strip.step", [100.0, 20.0, 2.0]);
    let mut s = Server::new();
    ok(&mut s, "import_part", json!({"path": step}));
    ok(
        &mut s,
        "apply_command",
        json!({"command": {"command": "set_display_units", "units": "ips"}}),
    );
    ok(
        &mut s,
        "add_cross_section",
        json!({"shape": {"type": "round_bar", "diameter": 1, "unit": "in"}}),
    );
    let info = ok(&mut s, "project_info", json!({}));
    let top = (info["data"]["parts"][0]["faces"].as_array().unwrap().iter())
        .find(|f| f["normal"]["z"].as_f64() == Some(1.0))
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let made = ok(&mut s, "make_shell", json!({"faces": [top]}));
    let message = made["message"].as_str().unwrap();
    assert!(message.contains("0.0787 in (measured)"), "{message}");
    let info = ok(&mut s, "project_info", json!({}));
    let size = &info["data"]["cross_sections"][0]["sizes"]["diameter"];
    assert_eq!(size["unit"], "in", "{info}");
    assert!((size["value"].as_f64().unwrap() - 1.0).abs() < 1e-9);
    let text = simplesim_mcp::thin_report::info_lines(&saved(&mut s, dir.path()));
    for says in ["0.0787 in measured", "of the sheet", "diameter 1 in"] {
        assert!(text.contains(says), "{text}");
    }
}

/// A plate with a wall standing on its middle: their joint is along an edge.
const WALL: &str = "Rectangle(1) = {0, 0, 0, 100, 50};
Rectangle(2) = {0, 0, 0, 100, 30};
Rotate {{1, 0, 0}, {0, 0, 0}, Pi/2} { Surface{2}; }
Translate {0, 25, 0} { Surface{2}; }";

#[test]
fn a_joint_along_an_edge_has_a_length_and_no_area() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let step = script_file(dir.path(), "wall.step", WALL);
    let mut s = Server::new();
    ok(&mut s, "import_cad", json!({"path": step}));
    ok(
        &mut s,
        "set_shell",
        json!({"thickness": {"value": 2, "unit": "mm"}}),
    );
    let joints = ok(&mut s, "list_joints", json!({}));
    let joint = &joints["data"]["joints"][0];
    assert!(joint.get("area").is_none(), "{joints}");
    assert!(
        (joint["length"]["value"].as_f64().unwrap() - 100.0).abs() < 1.0,
        "{joints}"
    );
    // A side with edges and faces is not read in part.
    let p = saved(&mut s, dir.path());
    let part = p.parts[0].id.0;
    let edge = p.parts[0].edges[0].id.0;
    refused(
        &mut s,
        "add_joint",
        json!({"a": {"part": part, "edges": [edge], "faces": [1]},
            "b": {"part": part, "faces": [2]}}),
        &["both \"edges\" and faces"],
    );
    refused(
        &mut s,
        "add_joint",
        json!({"a": {"part": part, "edges": [edge], "gap": 1},
            "b": {"part": part, "faces": [2]}}),
        &["\"gap\""],
    );
}

#[test]
fn a_suggested_frame_in_a_project_without_a_study_brings_one() {
    let line = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params":
        {"name": "add_frame", "arguments": {"reason": "start",
            "points": [{"x": 0, "unit": "mm"}, {"x": 100, "unit": "mm"}]}}})
    .to_string();
    let mut host = MemoryHost::new(Project::new("t"));
    let reply = LiveSession::new().handle_line(&mut host, &line);
    assert!(matches!(reply, Some(LiveReply::Now(_))));
    let id = host.assistant.pending()[0].id;
    host.assistant.apply(id, &mut host.session).unwrap();
    let p = host.session.project();
    assert_eq!(p.studies.len(), 1);
    assert_eq!(p.studies[0].frames(), [p.frames[0].id]);
    host.session.undo();
    assert!(host.session.project().studies.is_empty());
    assert!(host.session.project().frames.is_empty());
}

/// A block and a sheet above it in one file.
fn solid_and_surface(height: u32) -> String {
    format!("Box(1) = {{0, 0, 0, 100, 20, {height}}};\nRectangle(10) = {{0, 0, 40, 100, 20}};")
}

#[test]
fn a_newer_file_of_a_solid_leaves_the_surface_part_of_the_same_file_alone() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let old = script_file(dir.path(), "both.step", &solid_and_surface(5));
    let new = script_file(dir.path(), "both2.step", &solid_and_surface(8));
    let mut s = Server::new();
    ok(&mut s, "import_cad", json!({"path": old, "surfaces": true}));
    let before = saved(&mut s, dir.path());
    assert_eq!(before.parts.len(), 2);
    let (solid, sheet) = (&before.parts[0], &before.parts[1]);
    assert!(solid.shell.is_none() && sheet.shell.is_some());

    let said = ok(
        &mut s,
        "replace_part",
        json!({"path": new, "part": solid.id.0}),
    );
    let p = saved(&mut s, dir.path());
    assert_eq!(p.parts.len(), 2, "{said}");
    assert_eq!(p.parts[0].step.file_name, "both2.step", "{said}");
    assert_eq!(p.parts[0].faces.len(), 6);
    assert_eq!(&p.parts[1], sheet, "{said}");
    // The reply says that the sheet still has the old file.
    let message = said["message"].as_str().unwrap();
    assert!(message.contains(&sheet.name), "{message}");
    // The sheet is replaced by itself, with the new file's surfaces.
    ok(
        &mut s,
        "replace_part",
        json!({"path": new, "part": sheet.id.0}),
    );
    let p = saved(&mut s, dir.path());
    assert_eq!(p.parts[1].step.file_name, "both2.step");
    assert_eq!(p.parts[1].faces.len(), 1);
    assert_eq!(p.parts[0].faces.len(), 6);
}

#[test]
fn warnings_in_other_units_than_the_projects_say_so() {
    if !gmsh() {
        return;
    }
    let mut s = Server::new();
    // Five times as long as high: a warning.
    ok(
        &mut s,
        "add_frame",
        json!({"points": [{"x": 0, "unit": "mm"}, {"x": 100, "unit": "mm"}]}),
    );
    ok(
        &mut s,
        "add_cross_section",
        json!({"name": "R", "shape": {"type": "rectangle", "height": 20, "width": 10, "unit": "mm"}}),
    );
    ok(&mut s, "set_beams", json!({"section": "R"}));
    ok(
        &mut s,
        "add_fixture",
        json!({"kind": "fixed", "points": [1]}),
    );
    ok(
        &mut s,
        "add_load",
        json!({"kind": "force", "points": [2], "force": {"z": -100, "unit": "N"}}),
    );
    ok(
        &mut s,
        "set_material",
        json!({"library": "Steel, AISI 1020 hot rolled"}),
    );
    let run = ok(&mut s, "run_study", json!({}));
    assert!(run["data"]["warnings"][0].is_string(), "{run}");
    assert!(run["data"].get("units_note").is_none(), "{run}");
    ok(
        &mut s,
        "apply_command",
        json!({"command": {"command": "set_display_units", "units": "ips"}}),
    );
    let line = "Warnings and notes are in the units of the run (MPa, mm). Run again to see \
                them in psi, in.";
    let said = ok(&mut s, "results_summary", json!({}));
    assert_eq!(said["data"]["units_note"], line, "{said}");
    let beam = ok(&mut s, "beam_results", json!({"beam": 1}));
    assert!(beam["message"].as_str().unwrap().contains(line), "{beam}");
    let again = ok(&mut s, "run_study", json!({}));
    assert!(again["data"].get("units_note").is_none(), "{again}");
}
