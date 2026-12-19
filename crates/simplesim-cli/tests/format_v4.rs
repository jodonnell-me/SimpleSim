#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A CLI run script with the commands added in file format 4 (issue #151). No Gmsh
//! needed.

use serde_json::json;
use simplesim_core::{FreeParts, PartAxis, Vec3};
use std::fs;
use tempfile::TempDir;

fn cli(args: &[&str]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_simplesim-cli"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn a_script_sets_an_orthotropic_material_its_direction_and_the_solver_setting() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("wood.ssim");
    let out = cli(&["new", file.to_str().unwrap()]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // Values of a typical softwood: to be checked, used only as a valid example.
    let wood = json!({
        "id": 0, "name": "Pine", "youngs_modulus": 0, "poisson_ratio": 0,
        "density": 5e-10, "yield_strength": null, "ultimate_strength": null,
        "notes": "", "source": {"type": "user"},
        "orthotropic": {"e1": 11000, "e2": 900, "e3": 900, "g12": 700, "g13": 700,
            "g23": 700, "nu12": 0.37, "nu13": 0.42, "nu23": 0.47}
    });
    let script = dir.path().join("steps.json");
    let steps = json!([
        {"command": "add_material", "material": wood},
        {"command": "new_study", "name": "Shelf", "dimension": {"type": "solid3d"},
            "part": null, "section": null},
        {"command": "set_study_material", "study": 2, "material": 1},
        {"command": "set_material_orientation", "cell": 3,
            "orientation": {"type": "part_axes", "direction1": "y", "stacked": "x"}},
        {"command": "set_solver_settings", "study": 2,
            "settings": {"free_parts": "inertia_relief"}}
    ]);
    fs::write(&script, serde_json::to_string_pretty(&steps).unwrap()).unwrap();
    let out = cli(&["run", file.to_str().unwrap(), script.to_str().unwrap()]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("ok: Change the material direction of material cell 'Material'"),
        "{text}"
    );
    assert!(
        text.contains("ok: Change the solver settings of study 'Shelf'"),
        "{text}"
    );

    let p = simplesim_core::file::open(&file).unwrap();
    assert_eq!(p.format_version, simplesim_core::FORMAT_VERSION);
    let m = &p.materials[0];
    assert_eq!((m.youngs_modulus, m.poisson_ratio), (11_000.0, 0.37));
    let o = &p.material_cells[0].orientation;
    assert_eq!(o.direction1, PartAxis::Y.unit());
    assert_eq!(o.direction2, Vec3::new(0.0, 0.0, 1.0));
    assert_eq!(o.direction3, PartAxis::X.unit());
    assert_eq!(
        p.studies[0].solver_settings.free_parts,
        FreeParts::InertiaRelief
    );
}
