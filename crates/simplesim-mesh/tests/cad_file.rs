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

fn lines(script: &str) -> CadLines {
    let l = read(script, "step").lines.unwrap();
    println!(
        "{} beams, {} points, {:?}",
        l.beams.len(),
        l.points.len(),
        l.notes
    );
    l
}

/// The number of beams that end at each point.
fn at_points(l: &CadLines) -> BTreeMap<BeamPointId, usize> {
    let mut out = BTreeMap::new();
    for id in l.beams.iter().flat_map(|b| [b.a, b.b]) {
        *out.entry(id).or_default() += 1;
    }
    out
}

fn total(l: &CadLines) -> f64 {
    let at: BTreeMap<BeamPointId, Vec3> = l.points.iter().map(|p| (p.id, p.position)).collect();
    (l.beams.iter())
        .map(|b| at[&b.b].minus(at[&b.a]))
        .map(|v| v.dot(v).sqrt())
        .sum()
}

#[test]
fn an_end_on_the_middle_of_a_line_is_joined() {
    if !gmsh() {
        return;
    }
    // A post with cross-bars at two heights, one of them on both sides.
    let l = lines(
        "Point(1) = {0,0,0};
Point(2) = {0,0,100};
Point(3) = {0,0,40};
Point(4) = {80,0,40};
Point(5) = {0,0,70};
Point(6) = {80,0,70};
Point(7) = {-80,0,70};
Line(1) = {1,2};
Line(2) = {3,4};
Line(3) = {5,6};
Line(4) = {7,5};",
    );
    assert_eq!((l.lines.len(), l.beams.len(), l.points.len()), (4, 6, 7));
    assert_eq!(l.joined, 2);
    assert_eq!(l.notes.len(), 1);
    assert!(l.notes[0].starts_with("In 2 places") && l.notes[0].contains("joined"));
    assert_eq!(path(&l, 1).len(), 4);
    let mut many: Vec<usize> = at_points(&l).into_values().collect();
    many.sort_unstable();
    assert_eq!(many, [1, 1, 1, 1, 1, 3, 4]);
    let mut s = Session::new(Project::new("t"));
    let step = StepFile::new("l.step", vec![1]);
    s.apply(l.add_frame("Frame", step, vec![])).unwrap();
}

#[test]
fn an_end_just_beside_an_end_makes_no_tiny_beam_and_small_gaps_are_told() {
    if !gmsh() {
        return;
    }
    // A stem that ends 0.015 below the top of a post.
    let l = lines(
        "Point(1) = {0,0,0};
Point(2) = {0,0,100};
Point(3) = {0,0,99.985};
Point(4) = {80,0,99.985};
Line(1) = {1,2};
Line(2) = {3,4};",
    );
    assert_eq!((l.beams.len(), l.points.len(), l.joined), (2, 3, 0));
    assert_eq!(l.notes.len(), 1);
    assert!(l.notes[0].contains("up to 0.015 mm apart"), "{:?}", l.notes);
    assert!((total(&l) - 180.0).abs() < 1e-3);
    // 0.5 lower it is a joint of its own.
    let l = lines(
        "Point(1) = {0,0,0};
Point(2) = {0,0,100};
Point(3) = {0,0,99.5};
Point(4) = {80,0,99.5};
Line(1) = {1,2};
Line(2) = {3,4};",
    );
    assert_eq!((l.beams.len(), l.joined, l.notes.len()), (3, 1, 1));
    // Three bars that miss the post by 0.02, 0.3 and 5.
    let l = lines(
        "Point(1) = {0,0,0};
Point(2) = {0,0,100};
Point(3) = {0.02,0,20};
Point(4) = {80,0,20};
Point(5) = {0.3,0,50};
Point(6) = {80,0,50};
Point(7) = {5,0,70};
Point(8) = {80,0,70};
Line(1) = {1,2};
Line(2) = {3,4};
Line(3) = {5,6};
Line(4) = {7,8};",
    );
    assert_eq!((l.beams.len(), l.joined), (4, 0));
    assert_eq!(l.notes.len(), 1);
    assert!(l.notes[0].starts_with("In 2 places a line ends close to another"));
    assert!(
        l.notes[0].contains("largest gap is 0.3 mm"),
        "{:?}",
        l.notes
    );
}

#[test]
fn an_end_on_an_arc_is_joined_on_the_arc_itself() {
    if !gmsh() {
        return;
    }
    // A brace that ends on a quarter circle of radius 100 at 41°, between the points of an even
    // division, where the straight pieces are 0.2 off.
    let (y, x) = 41.0_f64.to_radians().sin_cos();
    let l = lines(&format!(
        "Circle(1) = {{0,0,0, 100, 0, Pi/2}};
Point(10) = {{0,0,0}};
Point(11) = {{{:.12},{:.12},0}};
Line(2) = {{10,11}};",
        100.0 * x,
        100.0 * y
    ));
    assert_eq!(l.joined, 1);
    let arc = path(&l, 1);
    let there = arc
        .iter()
        .position(|p| (p[0] - 100.0 * x).hypot(p[1] - 100.0 * y) < 1e-6);
    assert!(there.is_some(), "{arc:?}");
    // 41° and 49° in pieces of at most 7.5°.
    assert_eq!(arc.len(), 6 + 7 + 1);
    assert_eq!(at_points(&l).into_values().max(), Some(3));
}

#[test]
fn lines_that_only_cross_are_told_and_not_joined() {
    if !gmsh() {
        return;
    }
    let l = lines(
        "Point(1) = {0,0,0};
Point(2) = {100,100,0};
Point(3) = {0,100,0};
Point(4) = {100,0,0};
Line(1) = {1,2};
Line(2) = {3,4};
Circle(3) = {50,50,0, 30, -0.3, 0.3};
Line(4) = {1,4};",
    );
    // The arc spans 17° each side of the X axis: it does not reach the diagonals.
    assert_eq!((l.beams.len(), l.joined), (2 + 1 + 5, 0));
    assert_eq!(l.notes.len(), 1);
    assert!(
        l.notes[0].starts_with("In 1 place lines cross"),
        "{:?}",
        l.notes
    );
    // A line through a circle crosses it twice.
    let l = lines(
        "Circle(1) = {0,0,0, 50, 0, 2*Pi};
Point(10) = {-80,13,0};
Point(11) = {80,13,0};
Line(2) = {10,11};",
    );
    assert_eq!(l.joined, 0);
    assert!(
        l.notes[0].starts_with("In 2 places lines cross"),
        "{:?}",
        l.notes
    );
}

#[test]
fn double_lines_give_one_beam() {
    if !gmsh() {
        return;
    }
    // The same line twice (once backwards), and the same arc twice.
    let l = lines(
        "Point(1) = {0,0,0};
Point(2) = {100,0,0};
Point(3) = {100,0,0};
Point(4) = {0,0,0};
Line(1) = {1,2};
Line(2) = {3,4};
Circle(3) = {0,50,0, 50, -Pi/2, 0};
Circle(4) = {0,50,0, 50, -Pi/2, 0};",
    );
    assert_eq!((l.lines.len(), l.beams.len()), (2, 1 + 12));
    assert_eq!(l.notes.len(), 1);
    assert!(
        l.notes[0].starts_with("2 lines lie on other lines"),
        "{:?}",
        l.notes
    );
    // 0 to 60 and 40 to 100: together 100 long, in three beams.
    let l = lines(
        "Point(1) = {0,0,0};
Point(2) = {60,0,0};
Point(3) = {40,0,0};
Point(4) = {100,0,0};
Line(1) = {1,2};
Line(2) = {3,4};",
    );
    assert_eq!(l.beams.len(), 3);
    assert!((total(&l) - 100.0).abs() < 1e-9);
    assert!(
        l.notes.iter().any(|n| n.starts_with("A part of 1 line")),
        "{:?}",
        l.notes
    );
    // A short one on the middle of a long one.
    let l = lines(
        "Point(1) = {0,0,0};
Point(2) = {100,0,0};
Point(3) = {40,0,0};
Point(4) = {60,0,0};
Line(1) = {3,4};
Line(2) = {1,2};",
    );
    assert_eq!((l.lines.len(), l.joined), (1, 0));
    assert!((total(&l) - 100.0).abs() < 1e-9);
}

#[test]
fn bad_surfaces_do_not_keep_the_solid_and_the_lines_out() {
    if !gmsh() {
        return;
    }
    // A cone with its tip and a wall on the middle of a plate cannot be read together.
    let script = "Box(1) = {200,0,0, 10,20,30};
Cone(2) = {0,0,0, 0,0,40, 30, 0};
Delete { Volume{2}; }
Rectangle(100) = {-100,-100,0, 80,60};
Rectangle(101) = {-60,-100,0, 30,60};
Rotate { {0,1,0}, {-60,0,0}, -Pi/2 } { Surface{101}; }
Point(100) = {0,0,90};
Point(101) = {30,0,90};
Line(100) = {100,101};";
    let f = read(script, "step");
    println!("{:?}", f.notes);
    assert_eq!(
        kinds(&f),
        [(CadItemKind::Solid(0), true), (CadItemKind::Lines, false)]
    );
    assert_eq!(f.bodies[0].part.faces.len(), 6);
    assert_eq!(f.notes.len(), 1);
    assert!(f.notes[0].starts_with("The surfaces of this file could not be read"));
    // Alone, the reason is the error.
    let alone: Vec<&str> = (script.lines())
        .filter(|l| !l.starts_with("Box") && !l.contains("{100,101}") && !l.starts_with("Point"))
        .collect();
    let bytes = cad_of_script(&alone.join("\n"), "step").unwrap();
    let e = read_cad("file.step", &bytes).unwrap_err().to_string();
    assert!(e.contains("run into the middle"), "{e}");
}

#[test]
fn a_solid_with_loose_lines_is_read_and_meshed_as_before() {
    if !gmsh() {
        return;
    }
    let alone = "Box(1) = {0,0,0, 10,20,30};";
    let with = format!(
        "{alone}\nPoint(100) = {{50,0,0}};\nPoint(101) = {{80,0,5}};\nLine(100) = {{100,101}};"
    );
    let bytes = cad_of_script(&with, "step").unwrap();
    let f = read_cad("part.step", &bytes).unwrap();
    assert!(f.lines.is_some());
    // The same facts and numbers as the reader of before gives, and no body number.
    assert_eq!(f.bodies[0].part, import_cad("part.step", &bytes).unwrap());
    let new = new_bodies(&Project::new("t"), "part.step", &f.bodies, &[0]);
    assert!(new[0].body.is_none());
    // So the part is the one that a file without a list of bodies gave, and is meshed the same.
    let mut s = Session::new(Project::new("t"));
    s.apply(Command::AddBodies {
        bodies: new,
        step: StepFile::new("part.step", bytes),
        studies: vec![],
    })
    .unwrap();
    let p = &s.project().parts[0];
    let m = mesh_part(p, &MeshSettings::default(), &run::RunControl::default()).unwrap();
    let volume: f64 = (m.tets.iter()).map(|t| run::tet_volume(&m.nodes, t)).sum();
    assert!((volume - 6000.0).abs() < 1e-6);
}

/// Every part of a file as the import window makes them: the bodies, then the surfaces with 2 mm.
fn parts(script: &str, ext: &str) -> Vec<Part> {
    let file = format!("file.{ext}");
    let bytes = cad_of_script(script, ext).unwrap();
    let cad = read_cad(&file, &bytes).unwrap();
    let step = StepFile::new(file.clone(), bytes);
    let mut s = Session::new(Project::new("t"));
    let ticked: Vec<u32> = cad.bodies.iter().map(|b| b.index).collect();
    if !ticked.is_empty() {
        let bodies = new_bodies(&Project::new("t"), &file, &cad.bodies, &ticked);
        s.apply(Command::AddBodies {
            bodies,
            step: step.clone(),
            studies: vec![],
        })
        .unwrap();
    }
    if let Some(surfaces) = &cad.surfaces {
        s.apply(surfaces.add_part("Sheets", step, vec![])).unwrap();
    }
    let mut parts = s.project().parts.to_vec();
    for f in (parts.iter_mut())
        .filter_map(|p| p.shell.as_mut())
        .flat_map(|x| &mut x.faces)
    {
        f.typed = Some(2.0);
    }
    parts
}

/// Loose lines, also long ones, change nothing about the solids and sheets beside them: not the mesh, and not
/// what is known of their faces and edges.
#[test]
fn loose_lines_change_no_mesh() {
    if !gmsh() {
        return;
    }
    let plate = "Box(1) = {0,0,0, 60,40,3};";
    let bodies = "Box(1) = {0,0,0, 10,20,30}; Box(2) = {40,0,0, 15,15,15};";
    let sheets = "Rectangle(20) = {50,0,0, 100,40}; Rectangle(21) = {50,40,0, 100,25};";
    let lines = "Point(900) = {0,0,50}; Point(901) = {400,0,90}; Point(902) = {400,300,0};
Line(900) = {900,901}; Line(901) = {901,902}; Point(903) = {-500,0,0};";
    let control = run::RunControl::default();
    for (what, script, ext) in [
        ("one solid", plate.to_string(), "step"),
        ("one solid", plate.to_string(), "igs"),
        ("two solids", bodies.to_string(), "step"),
        ("sheets", sheets.to_string(), "step"),
        ("a solid and sheets", format!("{plate}\n{sheets}"), "step"),
    ] {
        let alone = parts(&script, ext);
        let with = parts(&format!("{script}\n{lines}"), ext);
        assert_eq!(alone.len(), with.len(), "{what} {ext}");
        for (a, b) in alone.iter().zip(&with) {
            // (Their fingerprints are rounded by the size of the file, with the lines.)
            let known = |p: &Part| {
                let faces = p.faces.iter().map(|f| (f.id, f.kind, f.area, f.centroid));
                let edges = p.edges.iter().map(|e| (e.id, e.length, e.midpoint));
                (faces.collect::<Vec<_>>(), edges.collect::<Vec<_>>())
            };
            assert_eq!(known(a), known(b), "{what} {ext}");
            let auto = MeshSettings::default();
            let [m, n] = [a, b].map(|p| mesh_part(p, &auto, &control).unwrap());
            println!(
                "{what} {ext}: {} and {} nodes",
                m.nodes.len(),
                n.nodes.len()
            );
            assert_eq!(m, n, "{what} {ext}");
        }
        // The outside of a solid as a shell.
        if let ([a], [b], "step") = (alone.as_slice(), with.as_slice(), ext)
            && a.shell.is_none()
        {
            let sheet = |p: &Part| {
                let up = |f: &&Face| f.normal.is_some_and(|n| n.z > 0.9);
                let top = p.faces.iter().find(up).unwrap().id;
                let picked = pick_shell(p, &[top], DisplayUnits::default(), &control).unwrap();
                let mut p = p.clone();
                p.shell = Some(Shell {
                    source: ShellSource::SolidFaces,
                    faces: picked.faces,
                    edges: picked.edges,
                });
                mesh_shell(&p, &MeshSettings::default(), None, &control).unwrap()
            };
            assert_eq!(sheet(a), sheet(b), "{what} as a shell");
        }
    }
}

#[test]
fn two_surfaces_on_each_other_are_no_solid() {
    if !gmsh() {
        return;
    }
    let script = "Rectangle(1) = {0,0,0, 60,40};\nRectangle(2) = {0,0,0, 60,40};";
    for ext in ["step", "iges"] {
        let f = read(script, ext);
        println!("{:?} {:?}", f.items(), f.notes);
        assert_eq!(kinds(&f), [(CadItemKind::Surfaces, true)]);
        assert_eq!(f.notes.len(), 1);
        assert!(f.notes[0].contains("lie on each other: 1 and 2"));
        let bytes = cad_of_script(script, ext).unwrap();
        assert!(read_bodies(&format!("f.{ext}"), &bytes).is_err());
    }
}

#[test]
fn a_large_plate_with_tiny_roundings_is_read_in_seconds() {
    if !gmsh() {
        return;
    }
    // It took two minutes and gave 2.4 million triangles for the drawing.
    let script = "Box(1) = {0,0,0, 100,100,2};\nFillet{1}{1:12}{0.5}";
    let bytes = cad_of_script(script, "step").unwrap();
    let start = std::time::Instant::now();
    let p = import_cad("plate.step", &bytes).unwrap();
    println!(
        "{} triangles in {:?}",
        p.display.triangles.len(),
        start.elapsed()
    );
    assert_eq!(p.faces.len(), 26);
    assert!(p.display.triangles.len() < 600_000);
    assert!(start.elapsed().as_secs() < 40);
}

/// Adds the lines to a project as the import window does, which checks them, and gives the frame.
fn accepted(l: &CadLines, what: &str) -> BeamFrame {
    let mut s = Session::new(Project::new("t"));
    let step = StepFile::new("l.step", vec![1]);
    let done = s.apply(l.add_frame("Frame", step, vec![]));
    assert!(done.is_ok(), "{what}: {:?}, {:?}", done.err(), l.notes);
    let f = s.project().frames[0].clone();
    let m = mesh_frames(&[&f], &BTreeMap::new());
    assert!(m.is_ok(), "{what}: {:?}", m.err());
    f
}

#[test]
fn short_lines_and_close_joints_leave_no_tiny_beams() {
    if !gmsh() {
        return;
    }
    // A stub on the end of a post.
    let l = lines(
        "Point(1) = {0,0,0};
Point(2) = {0,0,100};
Point(3) = {0,0,99.92};
Point(4) = {0,0,100};
Line(1) = {1,2};
Line(2) = {3,4};",
    );
    assert_eq!((l.beams.len(), l.lines.len(), l.points.len()), (1, 1, 2));
    assert!(
        l.notes
            .iter()
            .any(|n| n.starts_with("1 line shorter than 0.1 mm"))
    );
    accepted(&l, "stub");
    // A stub by itself, or with one end on a post, has no joints that were made one.
    for place in [
        "Point(3) = {50,0,0}; Point(4) = {50,0,0.05};",
        "Point(3) = {0,0,50}; Point(4) = {0.05,0,50};",
    ] {
        let l = lines(&format!(
            "Point(1) = {{0,0,0}};
Point(2) = {{0,0,100}};
{place}
Line(1) = {{1,2}};
Line(2) = {{3,4}};"
        ));
        assert_eq!(l.lines.len(), 1);
        assert_eq!(l.notes, ["1 line shorter than 0.1 mm was left out."]);
        accepted(&l, "stub by itself");
    }
    // A stub beside the end of a post, drawn before or after it: the post keeps its real end.
    for post_first in [true, false] {
        let (post, stub) = if post_first { (1, 2) } else { (2, 1) };
        let l = lines(&format!(
            "Point(1) = {{0,0,0}};
Point(2) = {{0,0,100}};
Point(3) = {{0,0,99.92}};
Point(4) = {{0.06,0,99.92}};
Line({post}) = {{1,2}};
Line({stub}) = {{3,4}};"
        ));
        assert_eq!((l.beams.len(), l.points.len()), (1, 2), "{:?}", l.notes);
        let z: Vec<f64> = l.points.iter().map(|p| p.position.z).collect();
        assert_eq!(z.iter().copied().fold(0.0, f64::max), 100.0, "{z:?}");
        accepted(&l, "stub beside the end");
    }
    // Two stems 0.015 apart on the middle of a post.
    let l = lines(
        "Point(1) = {0,0,0};
Point(2) = {0,0,100};
Point(3) = {0,0,50};
Point(4) = {80,0,50};
Point(5) = {0,0,50.015};
Point(6) = {-80,0,50.015};
Line(1) = {1,2};
Line(2) = {3,4};
Line(3) = {5,6};",
    );
    assert_eq!((l.beams.len(), l.points.len(), l.joined), (4, 5, 1));
    assert!(
        l.notes.iter().any(|n| n.contains("up to 0.015 mm apart")),
        "{:?}",
        l.notes
    );
    accepted(&l, "stems");
    // Two bars 0.05 apart between the same two posts: the joints become one, and so do the bars.
    let l = lines(
        "Point(1) = {0,0,0};
Point(2) = {0,0,100};
Point(3) = {80,0,0};
Point(4) = {80,0,100};
Point(5) = {0,0,50};
Point(6) = {80,0,50};
Point(7) = {0,0,50.05};
Point(8) = {80,0,50.05};
Line(1) = {1,2};
Line(2) = {3,4};
Line(3) = {5,6};
Line(4) = {7,8};",
    );
    assert_eq!((l.beams.len(), l.points.len()), (5, 6));
    assert!(
        l.notes.iter().any(|n| n.contains("twice as stiff")),
        "{:?}",
        l.notes
    );
    accepted(&l, "bars");
    // A line that ran through the point that moved stays joined there.
    let l = lines(
        "Point(1) = {0,0,0};
Point(2) = {0,0,100};
Point(3) = {0,0,50};
Point(4) = {80,0,50};
Point(5) = {0,0,50.05};
Point(6) = {-80,0,50.05};
Point(7) = {0,-60,50.05};
Point(8) = {0,60,50.05};
Line(1) = {1,2};
Line(2) = {3,4};
Line(3) = {5,6};
Line(4) = {7,8};",
    );
    assert_eq!((l.beams.len(), l.points.len()), (6, 7));
    accepted(&l, "cross");
    // A row of three joints at the end of a post, 0.06 apart: the post keeps its end, the near one goes
    // there, and the far one stays, as no point moves by more than 0.1. In every order of the file.
    for order in [[1, 2, 3], [3, 2, 1], [2, 3, 1]] {
        let [post, near, far] = order;
        let l = lines(&format!(
            "Point(1) = {{0,0,0}};
Point(2) = {{0,0,100}};
Point(3) = {{0,0,99.94}};
Point(4) = {{80,0,99.94}};
Point(5) = {{0,0,99.88}};
Point(6) = {{-90,0,99.88}};
Line({post}) = {{1,2}};
Line({near}) = {{3,4}};
Line({far}) = {{5,6}};"
        ));
        let mut z: Vec<f64> = (l.points.iter())
            .filter(|p| p.position.x == 0.0)
            .map(|p| p.position.z)
            .collect();
        z.sort_by(f64::total_cmp);
        assert_eq!(z, [0.0, 99.88, 100.0], "{:?}", l.notes);
        assert!(l.notes.iter().any(|n| n.contains("up to 0.06 mm apart")));
        accepted(&l, "row");
    }
    // A gap of 0.2 in a frame of 5.
    let l = lines(
        "Point(1) = {0,0,0};
Point(2) = {0,0,5};
Point(3) = {0.2,0,2};
Point(4) = {3,0,2};
Line(1) = {1,2};
Line(2) = {3,4};",
    );
    assert!(
        l.notes.iter().any(|n| n.contains("largest gap is 0.2 mm")),
        "{:?}",
        l.notes
    );
}

#[test]
fn a_file_with_tiny_lines_only_says_so() {
    if !gmsh() {
        return;
    }
    let script = "Point(1) = {0,0,0};
Point(2) = {0.09,0,0};
Point(3) = {50,0,0};
Point(4) = {50,0.09,0};
Line(1) = {1,2};
Line(2) = {3,4};";
    let why = read_cad("tiny.step", &cad_of_script(script, "step").unwrap()).unwrap_err();
    assert!(why.to_string().contains("too short"), "{why}");
}

#[test]
fn a_project_takes_every_frame_that_is_read() {
    if !gmsh() {
        return;
    }
    // Lines and arcs between a few places that miss each other by a little, along the lines and
    // across them. Always the same ones: a small random generator with a fixed start.
    let mut state = 20_261_223_u64;
    let mut next = |n: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963);
        (state >> 33) as usize % n
    };
    let off = [0.0, 0.0, 0.0, 0.004, 0.011, 0.015, 0.05, 0.08, 0.12, 0.3];
    let mut frames = 0;
    for case in 0..150 {
        // Large, usual, small and tiny frames.
        let size = [2000.0, 100.0, 5.0, 0.4][case % 4];
        let mut script = String::new();
        for i in 0..3 + next(8) {
            let mut place = |k: usize| {
                let c: Vec<String> = (0..3)
                    .map(|_| format!("{:.6}", size * next(3) as f64 / 2.0 + off[next(off.len())]))
                    .collect();
                format!("Point({}) = {{{}}};\n", 10 * i + k, c.join(","))
            };
            script += &place(1);
            script += &place(2);
            if next(5) == 0 {
                let r = [0.01, 0.05, 0.5, size / 3.0][next(4)];
                let turn = [0.3, 1.0, 2.0][next(3)];
                script += &format!("Circle({}) = {{0,0,0, {r}, 0, {turn}*Pi}};\n", i + 1);
            } else {
                let (a, b) = (10 * i + 1, 10 * i + 2);
                script += &format!("Line({}) = {{{a},{b}}};\n", i + 1);
            }
        }
        // Two equal points make no line; Gmsh or the reader says so, and there is no frame.
        let Ok(bytes) = cad_of_script(&script, "step") else {
            continue;
        };
        let Ok(CadFile { lines: Some(l), .. }) = read_cad("l.step", &bytes) else {
            continue;
        };
        let f = accepted(&l, &script);
        assert!(!f.beams.is_empty());
        frames += 1;
    }
    println!("{frames} frames");
    assert!(frames > 100);
}
