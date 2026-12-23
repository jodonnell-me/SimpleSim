#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Studies of several parts from the command line (0.9.4): a script that builds and solves
//! a bolted assembly, the steps that change it, and `info`, `bodies`, `import`, `measure`
//! and `reimport`. Skipped without Gmsh unless `SIMPLESIM_REQUIRE_GMSH=1`.

use serde_json::{Value, json};
use simplesim_mesh::{Solid, build_step_bodies};
use std::fs;
use std::path::Path;
use std::process::Output;
use tempfile::TempDir;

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

fn cli(args: &[&str]) -> Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_simplesim-cli"))
        .args(args)
        .output()
        .unwrap()
}

fn s(path: &Path) -> &str {
    path.to_str().unwrap()
}

fn good(out: &Output) -> String {
    let text = String::from_utf8(out.stdout.clone()).unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{text}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    text
}

fn run(dir: &Path, steps: &Value) -> Output {
    let script = dir.join("steps.json");
    fs::write(&script, steps.to_string()).unwrap();
    cli(&["run", s(&dir.join("p.ssim")), s(&script)])
}

fn info(dir: &Path) -> Value {
    let out = good(&cli(&["info", s(&dir.join("p.ssim")), "--json", "yes"]));
    serde_json::from_str(&out).unwrap()
}

/// Two plates on each other, each with a hole at x = 15 and x = 45, in one STEP file.
fn plates(dir: &Path) {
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
    fs::write(dir.join("plates.step"), step).unwrap();
}

/// The number of the flat face of a part whose outward normal points along `up` in Z.
fn flat_face(data: &Value, part: usize, up: f64) -> u64 {
    data["parts"][part]["faces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["normal"]["z"].as_f64().is_some_and(|z| z * up > 0.9))
        .unwrap()["id"]
        .as_u64()
        .unwrap()
}

#[test]
fn a_script_builds_and_solves_a_bolted_assembly() {
    if !gmsh() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let d = dir.path();
    plates(d);
    let bodies = good(&cli(&["bodies", s(&d.join("plates.step"))]));
    assert!(bodies.lines().count() == 2, "{bodies}");

    good(&cli(&["new", s(&d.join("p.ssim"))]));
    good(&run(
        d,
        &json!([{"step": "import_bodies", "path": "plates.step"}]),
    ));
    let data = info(d);
    assert_eq!(data["parts"].as_array().unwrap().len(), 2, "{data}");
    let (base, cover) = (&data["parts"][0]["name"], &data["parts"][1]["name"]);
    // The plates touch, so the joint was found.
    assert_eq!(data["studies"][0]["joints"][0]["type"], "Bonded");
    let study = data["studies"][0]["id"].as_u64().unwrap();
    let part_id = |i: usize| data["parts"][i]["id"].as_u64().unwrap();
    let out = good(&run(
        d,
        &json!([
            {"step": "set_part_material", "part": base, "library": "Aluminium 6061-T6"},
            {"step": "set_part_material", "part": cover, "library": "Steel, AISI 1045 hot rolled"},
            {"command": "add_fixture", "study": study, "name": "Held",
                "target": {"type": "faces", "part": part_id(0), "faces": [flat_face(&data, 0, -1.0)]},
                "kind": {"type": "fixed"}},
            {"command": "add_load", "study": study, "name": "Push",
                "target": {"type": "faces", "part": part_id(1), "faces": [flat_face(&data, 1, 1.0)]},
                "kind": {"type": "pressure", "value": 1.0}},
            {"step": "add_connector", "kind": "bolt", "name": "Left bolt",
                "head": {"part": cover, "circle_at": {"x": 15, "y": 15, "z": 16, "unit": "mm"}},
                "nut": {"part": base, "circle_at": {"x": 15, "y": 15, "z": 0, "unit": "mm"}},
                "size": "M8", "strength": "8.8",
                "tightening": {"force": {"value": 5, "unit": "kN"}}},
        ]),
    ));
    assert!(out.contains("Saved"), "{out}");

    let listed = good(&cli(&["info", s(&d.join("p.ssim"))]));
    for wanted in [
        "Parts: 2 (listed below)",
        "Aluminium 6061-T6",
        "Steel, AISI 1045 hot rolled",
        "Joints:",
        "Left bolt (bolt, M8)",
    ] {
        assert!(listed.contains(wanted), "{wanted}: {listed}");
    }

    let solved = good(&cli(&["solve", s(&d.join("p.ssim"))]));
    for wanted in [
        "Parts:",
        "Joints (force and moment on the first part):",
        "Connectors (force on each part):",
        "Left bolt:",
        "Tightening force: 5000.000000 N",
        "Combined stress:",
        "This is not a full check to a design code",
    ] {
        assert!(solved.contains(wanted), "{wanted}: {solved}");
    }
    // Every note of the run is printed.
    assert!(solved.contains("contact"), "{solved}");

    // Measuring needs the part named when there are several.
    let out = cli(&["measure", s(&d.join("p.ssim")), "face:1"]);
    assert_eq!(out.status.code(), Some(1));
    let name = data["parts"][1]["name"].as_str().unwrap();
    let measured = good(&cli(&[
        "measure",
        s(&d.join("p.ssim")),
        "--part",
        name,
        "face:1",
    ]));
    assert!(measured.contains(&format!("Part: {name}")), "{measured}");
}

#[test]
fn moving_a_part_finds_the_joints_again_and_the_file_can_be_replaced() {
    if !gmsh() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let d = dir.path();
    plates(d);
    good(&cli(&[
        "import",
        s(&d.join("plates.step")),
        s(&d.join("p.ssim")),
    ]));
    let data = info(d);
    let cover = data["parts"][1]["name"].as_str().unwrap().to_string();
    let base = data["parts"][0]["name"].as_str().unwrap().to_string();
    let joints = |d: &Path| info(d)["studies"][0]["joints"].as_array().unwrap().len();
    assert_eq!(joints(d), 1);

    // Moved away: no joint. A gap limit of 3 mm covers the 2 mm gap again.
    good(&run(
        d,
        &json!([{"step": "place_part", "part": cover, "moved": {"z": 2, "unit": "mm"}}]),
    ));
    assert_eq!(joints(d), 0);
    good(&run(
        d,
        &json!([{"step": "set_gap_limit", "gap_limit": {"value": 3, "unit": "mm"}}]),
    ));
    assert_eq!(joints(d), 1);
    // Undo and redo in one script keep the joints with the edit.
    good(&run(
        d,
        &json!([
            {"step": "set_gap_limit", "gap_limit": "default"},
            {"step": "undo"},
        ]),
    ));
    assert_eq!(joints(d), 1);
    good(&run(
        d,
        &json!([{"step": "face_to_face", "part": cover, "face": flat_face(&data, 1, -1.0),
            "onto_part": base, "onto_face": flat_face(&data, 0, 1.0)},
            {"step": "set_gap_limit", "gap_limit": "default"}]),
    ));
    assert_eq!(joints(d), 1);

    // The same file again: every part keeps its body.
    let out = good(&cli(&[
        "reimport",
        s(&d.join("p.ssim")),
        "--part",
        &base,
        s(&d.join("plates.step")),
    ]));
    assert!(out.contains("Saved"), "{out}");
    assert_eq!(info(d)["parts"].as_array().unwrap().len(), 2);
    assert_eq!(joints(d), 1);
}
