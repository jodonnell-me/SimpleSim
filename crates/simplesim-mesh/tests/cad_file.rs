//! Telling solids, loose surfaces and loose lines of a CAD file apart, and beams from lines
//! (issue #363). All reference values are closed forms of the shapes drawn here.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use simplesim_core::*;
use simplesim_mesh::testing::cad_of_script;
use simplesim_mesh::*;

fn gmsh() -> bool {
    if is_available() {
        return true;
    }
    assert!(
        std::env::var("SIMPLESIM_REQUIRE_GMSH").is_err(),
        "Gmsh is required but was not found"
    );
    eprintln!("skipped: Gmsh is not available");
    false
}

fn read(script: &str, ext: &str) -> CadFile {
    let bytes = cad_of_script(script, ext).unwrap();
    read_cad(&format!("file.{ext}"), &bytes).unwrap()
}

fn kinds(f: &CadFile) -> Vec<(CadItemKind, bool)> {
    f.items().iter().map(|i| (i.kind, i.ticked)).collect()
}

/// A box, two plates that touch, and two lines and an arc, in one file.
const MIXED: &str = "Box(1) = {0,0,0, 10,20,30};
Rectangle(20) = {50,0,0, 100,40};
Rectangle(21) = {50,40,0, 100,25};
Point(100) = {0,0,50};
Point(101) = {30,0,50};
Point(102) = {30,30,50};
Line(100) = {100,101};
Line(101) = {101,102};";

#[test]
fn a_mixed_file_gives_solids_surfaces_and_lines() {
    if !gmsh() {
        return;
    }
    let f = read(MIXED, "step");
    for i in f.items() {
        println!("{i:?}");
    }
    assert_eq!(
        kinds(&f),
        [
            (CadItemKind::Solid(0), true),
            (CadItemKind::Surfaces, false),
            (CadItemKind::Lines, false)
        ]
    );
    assert!(!f.sewn);
    let details: Vec<String> = f.items().into_iter().map(|i| i.detail).collect();
    assert_eq!(details[1], "2 surfaces, calculated as a shell");
    assert_eq!(details[2], "2 lines, calculated as beams");
    assert_eq!(f.bodies.len(), 1);
    assert!((f.bodies[0].volume - 6000.0).abs() < 1e-6);
    // The solid has its own faces only.
    assert_eq!(f.bodies[0].part.faces.len(), 6);
    assert_eq!(f.bodies[0].part.edges.len(), 12);
    let surfaces = f.surfaces.as_ref().unwrap();
    let area: f64 = surfaces.part.faces.iter().map(|f| f.area).sum();
    assert!((area - 6500.0).abs() < 1e-6);
    assert_eq!(surfaces.part.edges.len(), 7);
    assert!(!surfaces.part.display.positions.is_empty());

    // All three can be added to one study, and the solid is meshed without the rest.
    let bytes = cad_of_script(MIXED, "step").unwrap();
    let step = StepFile::new("mixed.step", bytes);
    let mut s = Session::new(Project::new("t"));
    let new = Command::NewStudy {
        name: "Static".into(),
        dimension: Dimension::Solid3d,
        part: None,
        section: None,
    };
    let study = StudyId(s.apply(new).unwrap().created[0]);
    let bodies = new_bodies(s.project(), "mixed.step", &f.bodies, &[0]);
    assert!(bodies[0].body.is_some());
    s.apply(Command::AddBodies {
        step: step.clone(),
        bodies,
        studies: vec![study],
    })
    .unwrap();
    s.apply(surfaces.add_part("Plates", step.clone(), vec![study]))
        .unwrap();
    let lines = f.lines.as_ref().unwrap();
    s.apply(lines.add_frame("Lines", step, vec![study]))
        .unwrap();
    println!("{:?}", s.project().validate());
    let solid = s.project().parts[0].clone();
    let settings = MeshSettings::default();
    let m = mesh_part(&solid, &settings, &run::RunControl::default()).unwrap();
    let volume: f64 = (m.tets.iter()).map(|t| run::tet_volume(&m.nodes, t)).sum();
    assert!((volume - 6000.0).abs() < 1e-6);
    let found = simplesim_mesh::split::import_part(&solid).unwrap();
    assert_eq!(found.faces.len(), 6);
}

#[test]
fn files_with_one_kind() {
    if !gmsh() {
        return;
    }
    let solid = read("Box(1) = {0,0,0, 10,20,30};", "step");
    assert_eq!(kinds(&solid), [(CadItemKind::Solid(0), true)]);
    // Exactly what the readers before gave.
    let bytes = cad_of_script("Box(1) = {0,0,0, 10,20,30};", "step").unwrap();
    assert_eq!(solid.bodies, read_bodies("file.step", &bytes).unwrap());
    let old = import_cad("file.step", &bytes).unwrap();
    assert_eq!(solid.bodies[0].part, old);
    assert!(
        new_bodies(&Project::new("t"), "f.step", &solid.bodies, &[0])[0]
            .body
            .is_none()
    );

    for ext in ["step", "iges"] {
        let open = read("Rectangle(1) = {0,0,0, 60,40};", ext);
        assert_eq!(kinds(&open), [(CadItemKind::Surfaces, true)], "{ext}");
        assert_eq!(open.items()[0].detail, "1 surface, calculated as a shell");
    }
    // Surfaces around a space: a solid as before, or a shell.
    let shut = read("Box(1) = {0,0,0, 10,20,30};\nDelete { Volume{1}; }", "iges");
    assert!(shut.sewn);
    assert_eq!(
        kinds(&shut),
        [
            (CadItemKind::Solid(0), true),
            (CadItemKind::Surfaces, false)
        ]
    );
    let faces = &shut.surfaces.as_ref().unwrap().part;
    assert_eq!((faces.faces.len(), faces.edges.len()), (6, 12));
    // The top of a closed sheet is its outside.
    for f in &faces.faces {
        let n = f.normal.unwrap().to_array();
        let out = f.centroid.minus(Vec3::new(5.0, 10.0, 15.0)).to_array();
        assert!((0..3).map(|k| n[k] * out[k]).sum::<f64>() > 0.0);
    }

    let lines = read(
        "Point(1) = {0,0,0};\nPoint(2) = {9,0,0};\nLine(1) = {1,2};",
        "iges",
    );
    assert_eq!(kinds(&lines), [(CadItemKind::Lines, true)]);
}

#[test]
fn an_open_tray_is_no_solid_and_iges_can_be_mixed() {
    if !gmsh() {
        return;
    }
    let tray = "Box(1) = {0,0,0, 100,60,40};
Delete { Volume{1}; }
Recursive Delete { Surface{6}; }
Point(100) = {0,0,90};
Point(101) = {30,0,90};
Line(100) = {100,101};";
    for ext in ["step", "iges"] {
        let f = read(tray, ext);
        assert_eq!(
            kinds(&f),
            [(CadItemKind::Surfaces, true), (CadItemKind::Lines, true)],
            "{ext}"
        );
        let p = &f.surfaces.as_ref().unwrap().part;
        assert_eq!((p.faces.len(), p.edges.len()), (5, 12));
    }
}

#[test]
fn a_file_with_nothing_usable_says_so() {
    if !gmsh() {
        return;
    }
    let bytes = cad_of_script("Point(1) = {0,0,0};\nPoint(2) = {9,0,0};", "step").unwrap();
    let e = read_cad("points.step", &bytes).unwrap_err().to_string();
    println!("{e}");
    assert!(e.contains("no solid body, surface or line"), "{e}");
}

/// The ends of the beams of a line, in order.
fn path(l: &CadLines, line: u32) -> Vec<[f64; 3]> {
    let at: BTreeMap<BeamPointId, [f64; 3]> = (l.points.iter())
        .map(|p| (p.id, p.position.to_array()))
        .collect();
    let own = l.beams.iter().filter(|b| b.line == Some(PartEdgeId(line)));
    let mut out: Vec<[f64; 3]> = Vec::new();
    for b in own {
        if let Some(last) = out.last() {
            assert_eq!(*last, at[&b.a], "the beams follow each other");
        } else {
            out.push(at[&b.a]);
        }
        out.push(at[&b.b]);
    }
    out
}

#[test]
fn lines_with_an_arc_become_joined_beams() {
    if !gmsh() {
        return;
    }
    // Up 100, a quarter circle of radius 40 to the side, 60 straight on. The last line starts
    // 0.005 away from the end of the arc.
    let script = "Point(1) = {0,0,0};
Point(2) = {0,0,100};
Point(3) = {40,0,100};
Point(4) = {40,0,140};
Point(5) = {40.005,0,140};
Point(6) = {100,0,140};
Line(1) = {1,2};
Circle(2) = {2,3,4};
Line(3) = {5,6};";
    for ext in ["step", "iges"] {
        let l = read(script, ext).lines.unwrap();
        println!("{ext}: deviation {} notes {:?}", l.deviation, l.notes);
        assert_eq!(l.lines.len(), 3);
        // One beam for each line and 12 for the arc; 14 beams in a row have 15 points.
        assert_eq!((l.beams.len(), l.points.len()), (14, 15), "{ext}");
        let arc = path(&l, 2);
        assert_eq!(arc.len(), 13);
        for p in &arc {
            assert!(((p[0] - 40.0).hypot(p[2] - 100.0) - 40.0).abs() < 1e-6);
        }
        // Sagitta of a chord over 7.5°: R (1 − cos 3.75°).
        let sagitta = 40.0 * (1.0 - 3.75_f64.to_radians().cos());
        assert!(
            (l.deviation - sagitta).abs() < 0.01 * sagitta,
            "{}",
            l.deviation
        );
        assert!(l.notes.is_empty());
        // The automatic direction does not switch along this arc.
        assert!(l.beams.iter().all(|b| b.direction.is_none()));
        // It makes a valid frame.
        let mut s = Session::new(Project::new("t"));
        let step = StepFile::new("l.step", cad_of_script(script, ext).unwrap());
        s.apply(l.add_frame("Frame", step, vec![])).unwrap();
        let frame = &s.project().frames[0];
        assert!(
            beams::problems(frame).len() <= 1,
            "{:?}",
            beams::problems(frame)
        );
        let m = mesh_frames(&[frame], &BTreeMap::new()).unwrap();
        assert_eq!((m.nodes.len(), m.beams.elements.len()), (15, 14));
        assert_eq!(m.element_name(), "Beam");
        assert_eq!(draw_lines(&l).edges.len(), 3);
    }
}

#[test]
fn sections_do_not_jump_along_an_arc_that_is_upright_somewhere() {
    if !gmsh() {
        return;
    }
    // A bow of 90° whose middle is upright: "up, made square" is on the other side before and
    // after it.
    let l = read(
        "Circle(1) = {0,0,0, 50, -Pi/4, Pi/4};
Rotate { {1,0,0}, {0,0,0}, Pi/2 } { Curve{1}; }",
        "step",
    );
    let l = l.lines.unwrap();
    let arc = path(&l, 1);
    assert_eq!(arc.len(), 13);
    let dirs: Vec<[f64; 3]> = (l.beams.iter())
        .map(|b| b.direction.unwrap().to_array())
        .collect();
    for (w, d) in arc.windows(2).zip(&dirs) {
        assert!(
            (0..3)
                .map(|k| (w[1][k] - w[0][k]) * d[k])
                .sum::<f64>()
                .abs()
                < 1e-9
        );
        // It stays in the plane of the bow, along the radius.
        let r: Vec<f64> = (0..3).map(|k| (w[1][k] + w[0][k]) / 2.0).collect();
        let cosine = (0..3).map(|k| r[k] * d[k]).sum::<f64>() / r[0].hypot(r[2]);
        assert!(
            (cosine.abs() - 1.0).abs() < 1e-9 && d[1].abs() < 1e-9,
            "{d:?}"
        );
    }
    for w in dirs.windows(2) {
        let cosine: f64 = (0..3).map(|k| w[0][k] * w[1][k]).sum();
        assert!((cosine.acos().to_degrees() - 7.5).abs() < 0.1, "{cosine}");
    }
}

#[test]
fn a_flat_arc_keeps_the_rule_and_circles_are_closed() {
    if !gmsh() {
        return;
    }
    // A horizontal circle: up is up all the way round.
    let l = read("Circle(1) = {0,0,0, 50, 0, 2*Pi};", "step")
        .lines
        .unwrap();
    assert_eq!((l.beams.len(), l.points.len()), (48, 48));
    assert!(l.beams.iter().all(|b| b.direction.is_none()));
    // An ellipse is divided where it turns: never more than 7.5° between two beams.
    let l = read("Ellipse(1) = {0,0,0, 80, 20, 0, Pi/2};", "step");
    let p = path(l.lines.as_ref().unwrap(), 1);
    println!(
        "ellipse: {} {}",
        p.len(),
        l.lines.as_ref().unwrap().deviation
    );
    for q in &p {
        assert!(((q[0] / 80.0).powi(2) + (q[1] / 20.0).powi(2) - 1.0).abs() < 1e-6);
    }
    let angle = |a: [f64; 3], b: [f64; 3]| (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees();
    for w in p.windows(3) {
        let turn = (angle(w[1], w[2]) - angle(w[0], w[1])).abs();
        assert!(turn.min(360.0 - turn) < 7.6, "{turn}");
    }
}

#[test]
fn an_end_on_the_middle_of_a_line_is_told() {
    if !gmsh() {
        return;
    }
    let l = read(
        "Point(1) = {0,0,0};
Point(2) = {100,0,0};
Point(3) = {50,0,0};
Point(4) = {50,80,0};
Line(1) = {1,2};
Line(2) = {3,4};",
        "step",
    );
    let notes = l.lines.unwrap().notes;
    println!("{notes:?}");
    assert_eq!(notes.len(), 1);
    assert!(notes[0].contains("line 2 on line 1") && notes[0].contains("not joined"));
}
