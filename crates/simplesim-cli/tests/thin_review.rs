//! What the review of the shell and beam commands found (issue #373), through the command line:
//! `reimport` of surfaces, beam lines and the solid of a shell, and what `info` prints.

#![allow(clippy::unwrap_used)]

use std::path::Path;

use serde_json::{Value, json};
use simplesim_core::cross_section::SectionSize;
use simplesim_core::design::{DesignParameter, DesignValues};
use simplesim_core::model::Dimension;
use simplesim_core::{Command, CrossSectionId, Project, Session, file};

fn good(args: &[&str]) -> String {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = simplesim_cli::run(&args, &mut out, &mut err);
    let (out, err) = (
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    );
    assert_eq!(code, 0, "{args:?}: {out}{err}");
    out
}

fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

fn gmsh() -> bool {
    if simplesim_mesh::is_available() {
        return true;
    }
    assert!(std::env::var("SIMPLESIM_REQUIRE_GMSH").is_err());
    false
}

fn script_file(path: &Path, script: &str) {
    let bytes = simplesim_mesh::testing::cad_of_script(script, "step").unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn run(dir: &Path, project: &Path, steps: &[Value]) {
    let file = dir.join("steps.json");
    std::fs::write(&file, Value::from(steps.to_vec()).to_string()).unwrap();
    good(&["run", text(project), text(&file)]);
}

fn line(length: u32) -> String {
    format!("Point(1) = {{0, 0, 0}};\nPoint(2) = {{{length}, 0, 0}};\nLine(1) = {{1, 2}};")
}

#[test]
fn reimport_replaces_surfaces_and_beam_lines() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    for (first, second, a, b) in [
        (
            "Rectangle(1) = {0, 0, 0, 100, 20};".to_string(),
            "Rectangle(1) = {0, 0, 0, 120, 20};".to_string(),
            "sheet.step",
            "sheet2.step",
        ),
        (line(500), line(600), "line.step", "line2.step"),
    ] {
        let (old, new) = (d.join(a), d.join(b));
        script_file(&old, &first);
        script_file(&new, &second);
        let project = d.join(format!("{a}.ssim"));
        good(&["import", text(&old), text(&project)]);
        let said = good(&["reimport", text(&project), text(&new)]);
        assert!(said.contains("Saved"), "{said}");
        let p = file::open(&project).unwrap();
        let name = match p.parts.first() {
            Some(part) => part.step.file_name.clone(),
            None => p.frames[0].source.as_ref().unwrap().step.file_name.clone(),
        };
        assert_eq!(name, b);
    }
}

#[test]
fn reimport_measures_a_shell_again_and_info_says_what_it_uses() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let block = |name: &str, t: f64| {
        let path = d.join(name);
        std::fs::write(
            &path,
            simplesim_mesh::testing::box_step([100.0, 20.0, t]).unwrap(),
        )
        .unwrap();
        path
    };
    let (old, new) = (block("strip.step", 2.0), block("strip2.step", 3.0));
    let project = d.join("strip.ssim");
    good(&["import", text(&old), text(&project)]);
    let p = file::open(&project).unwrap();
    let top = (p.parts[0].faces.iter())
        .find(|f| f.normal.is_some_and(|n| n.z > 0.9))
        .unwrap()
        .id
        .0;
    run(
        d,
        &project,
        &[
            json!({"step": "make_shell", "faces": [top]}),
            json!({"step": "add_cross_section", "name": "R",
                "shape": {"type": "rectangle", "height": 20, "width": 10, "unit": "mm"}}),
        ],
    );
    let said = good(&["reimport", text(&project), text(&new)]);
    assert!(said.contains("measured again"), "{said}");
    let p = file::open(&project).unwrap();
    let shell = p.parts[0].shell.as_ref().unwrap();
    assert!((shell.faces[0].measured.unwrap() - 3.0).abs() < 1e-6);
    assert!(!shell.edges.is_empty());
    let info = good(&["info", text(&project)]);
    for says in [
        "3 mm measured",
        "the surface is the top of the sheet",
        "height 20 mm, width 10 mm",
    ] {
        assert!(info.contains(says), "{info}");
    }
}

#[test]
fn info_shows_the_note_of_a_design_study_row() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("d.ssim");
    let mut s = Session::new(Project::new("t"));
    let shape = json!({"command": "add_cross_section", "name": "R",
        "shape": {"type": "rectangle", "height": 10.0, "width": 5.0}});
    let add: Command = serde_json::from_value(shape).unwrap();
    let section = s.apply(add).unwrap().created[0];
    s.apply(Command::NewStudy {
        name: "Study 1".into(),
        dimension: Dimension::Solid3d,
        part: None,
        section: None,
    })
    .unwrap();
    let study = s.project().studies[0].id;
    s.apply(Command::AddDesignStudy {
        name: "D".into(),
        study,
        parameter: DesignParameter::CrossSection {
            cross_section: CrossSectionId(section),
            size: SectionSize::Height,
        },
        values: DesignValues::List {
            values: vec![10.0, 20.0],
        },
    })
    .unwrap();
    let ds = &s.project().design_studies[0];
    let (id, mut row) = (ds.id, ds.table[0].clone());
    row.note = Some("joint 'A' is gone".into());
    s.apply(Command::RecordDesignRow { id, index: 0, row })
        .unwrap();
    file::save(s.project(), &path).unwrap();
    let info = good(&["info", text(&path)]);
    assert!(info.contains("joint 'A' is gone"), "{info}");
}
