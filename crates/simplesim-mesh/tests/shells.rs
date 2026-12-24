//! Shells from picked faces and from surface files, and their mesh (issue #363), on real CAD
//! files. All reference values are closed forms of the shapes drawn here.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::f64::consts::PI;

use simplesim_core::adaptive::{AssemblyToMesh, StudyToMesh};
use simplesim_core::run::{FeMesh, Point, RunControl};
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

fn new_study(s: &mut Session) -> StudyId {
    let new = Command::NewStudy {
        name: "Static".into(),
        dimension: Dimension::Solid3d,
        part: None,
        section: None,
    };
    StudyId(s.apply(new).unwrap().created[0])
}

/// Adds everything in a file: its solids, or its surfaces when `surfaces`.
fn add(s: &mut Session, study: StudyId, name: &str, script: &str, surfaces: bool) -> Vec<PartId> {
    let ext = if name.ends_with("iges") {
        "iges"
    } else {
        "step"
    };
    let bytes = cad_of_script(script, ext).unwrap();
    let step = StepFile::new(name, bytes.clone());
    let file = read_cad(name, &bytes).unwrap();
    let command = if surfaces {
        (file.surfaces.unwrap()).add_part(name, step, vec![study])
    } else {
        let ticked: Vec<u32> = file.bodies.iter().map(|b| b.index).collect();
        Command::AddBodies {
            step,
            bodies: new_bodies(s.project(), name, &file.bodies, &ticked),
            studies: vec![study],
        }
    };
    (s.apply(command).unwrap().created.into_iter())
        .map(PartId)
        .filter(|id| s.project().part(*id).is_some())
        .collect()
}

fn part(name: &str, script: &str, surfaces: bool) -> Part {
    let mut s = Session::new(Project::new("t"));
    let study = new_study(&mut s);
    let id = add(&mut s, study, name, script, surfaces)[0];
    s.project().part(id).unwrap().clone()
}

/// The solid of a script.
fn solid(script: &str) -> Part {
    part("part.step", script, false)
}

fn faces(p: &Part, pick: impl Fn(&Face) -> bool) -> Vec<FaceId> {
    let found: Vec<FaceId> = p.faces.iter().filter(|f| pick(f)).map(|f| f.id).collect();
    assert!(!found.is_empty(), "{:#?}", p.faces);
    found
}

fn face(p: &Part, id: FaceId) -> &Face {
    p.faces.iter().find(|f| f.id == id).unwrap()
}

/// The part with its shell made of picked faces.
fn shell_of(mut p: Part, faces: &[FaceId]) -> Part {
    let picked = pick_shell(
        &p,
        faces,
        DisplayUnits::default(),
        &run::RunControl::default(),
    )
    .unwrap();
    assert!(picked.notes.is_empty(), "{:?}", picked.notes);
    p.shell = Some(Shell {
        source: ShellSource::SolidFaces,
        faces: picked.faces,
        edges: picked.edges,
    });
    p
}

/// A surface part with this thickness on every face.
fn thick(mut p: Part, t: f64) -> Part {
    for f in &mut p.shell.as_mut().unwrap().faces {
        f.typed = Some(t);
    }
    p
}

fn settings(size: Option<f64>) -> MeshSettings {
    MeshSettings {
        size: size.map_or(MeshSize::Auto, |size| MeshSize::Value { size }),
        ..MeshSettings::default()
    }
}

fn mesh(p: &Part, s: &MeshSettings) -> FeMesh {
    mesh_shell(p, s, None, &RunControl::default()).unwrap()
}

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] - b[k])
}
fn dot(a: Point, b: Point) -> f64 {
    (0..3).map(|k| a[k] * b[k]).sum()
}
fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm(a: Point) -> f64 {
    dot(a, a).sqrt()
}
fn times(a: Point, s: f64) -> Point {
    a.map(|x| x * s)
}
fn unit(a: Point) -> Point {
    times(a, 1.0 / norm(a))
}

/// Largest distance of a node on an edge from halfway, as a share of the edge.
fn slip(m: &FeMesh) -> f64 {
    let mut worst = 0.0_f64;
    for e in 0..m.shells.tri_mid.len() {
        let n = m
            .shells
            .nodes_of(e)
            .iter()
            .map(|i| m.nodes[*i])
            .collect::<Vec<_>>();
        for (a, b, c) in [(0, 1, 3), (1, 2, 4), (2, 0, 5)] {
            let (a, b, c) = (n[a], n[b], n[c]);
            let off = (norm(sub(c, a)) - norm(sub(c, b))) / (2.0 * norm(sub(b, a)));
            worst = worst.max(off.abs());
        }
    }
    worst
}

/// Area of the elements at the middle of the sheet, with their curved shape.
fn middle_area(m: &FeMesh) -> f64 {
    // Gauss's rule with 6 × 6 points on a square folded into the triangle.
    let g = [
        (0.238_619_186_083_196_9, 0.467_913_934_572_691),
        (0.661_209_386_466_264_5, 0.360_761_573_048_138_6),
        (0.932_469_514_203_152, 0.171_324_492_379_170_35),
    ];
    let line: Vec<(f64, f64)> = (g.iter())
        .flat_map(|(x, w)| [((1.0 + x) / 2.0, w / 2.0), ((1.0 - x) / 2.0, w / 2.0)])
        .collect();
    let mut area = 0.0;
    for e in 0..m.shells.tris.len() {
        let p = m.shells.middle_of(e, &m.nodes).unwrap();
        if p.len() == 3 {
            area += norm(cross(sub(p[1], p[0]), sub(p[2], p[0]))) / 2.0;
            continue;
        }
        for (u, wu) in &line {
            for (v, wv) in &line {
                let (r, s, w) = (*u, v * (1.0 - u), wu * wv * (1.0 - u));
                let l = 1.0 - r - s;
                let dr = [
                    1.0 - 4.0 * l,
                    4.0 * r - 1.0,
                    0.0,
                    4.0 * (l - r),
                    4.0 * s,
                    -4.0 * s,
                ];
                let ds = [
                    1.0 - 4.0 * l,
                    0.0,
                    4.0 * s - 1.0,
                    -4.0 * r,
                    4.0 * r,
                    4.0 * (l - s),
                ];
                let along = |d: [f64; 6]| -> Point {
                    std::array::from_fn(|k| (0..6).map(|i| d[i] * p[i][k]).sum())
                };
                area += w * norm(cross(along(dr), along(ds)));
            }
        }
    }
    area
}

/// The length of the edges that only one element has. Every other one must have two elements
/// that run along it in opposite directions: no slit, and one side on top.
fn free_length(m: &FeMesh) -> f64 {
    let mut uses: BTreeMap<(usize, usize), i32> = BTreeMap::new();
    for t in &m.shells.tris {
        for i in 0..3 {
            let new = uses.insert((t[i], t[(i + 1) % 3]), 1);
            assert!(new.is_none(), "two elements run the same way along an edge");
        }
    }
    let free = uses.keys().filter(|(a, b)| !uses.contains_key(&(*b, *a)));
    free.map(|(a, b)| norm(sub(m.nodes[*a], m.nodes[*b]))).sum()
}

/// The largest angle (degrees) of the normals from those that `exact` gives for the place of
/// a node on a face, and the largest distance of the sheet's middle from where `exact` has it.
fn check_normals(m: &FeMesh, exact: impl Fn(FaceId, Point) -> (Point, Point)) -> (f64, f64) {
    let (mut angle, mut off) = (0.0_f64, 0.0_f64);
    for e in 0..m.shells.tris.len() {
        let face = m.shells.face_of(e).unwrap().face;
        let middle = m.shells.middle_of(e, &m.nodes).unwrap();
        let nodes = m.shells.nodes_of(e);
        for ((n, v), mid) in nodes.iter().zip(m.shells.normals_of(e)).zip(middle) {
            let (normal, at) = exact(face, m.nodes[*n]);
            angle = angle.max(norm(cross(v, normal)).atan2(dot(v, normal)).to_degrees());
            off = off.max(norm(sub(mid, at)));
        }
    }
    (angle, off)
}

fn say(what: &str, m: &FeMesh, area: f64, exact: f64, n: (f64, f64)) {
    println!(
        "{what}: {} elements, area {area:.6} of {exact:.6} ({:+.2e}), normals {:.1e}°, middle \
         {:.1e} mm, slip {:.1e}, notes {:?}",
        m.shells.tris.len(),
        area / exact - 1.0,
        n.0,
        n.1,
        slip(m),
        m.notes
    );
}

/// An L of sheet metal, 2 mm thick, 40 wide, with straight arms of 60 (along X) and 50
/// (along Z) and an inside radius `ri`.
fn bracket(ri: f64) -> Part {
    angle(ri, [60.0, 50.0], 40.0)
}

/// The same with other arms and another width.
fn angle(ri: f64, arms: [f64; 2], width: f64) -> Part {
    let (t, ro) = (2.0, ri + 2.0);
    // The centre of the bend is (0, 0, ro); the arms start there.
    solid(&format!(
        "Point(1) = {{{x},0,0}};
Point(2) = {{0,0,0}};
Point(3) = {{0,0,{ro}}};
Point(4) = {{-{ro},0,{ro}}};
Point(5) = {{-{ro},0,{z}}};
Point(6) = {{-{ri},0,{z}}};
Point(7) = {{-{ri},0,{ro}}};
Point(8) = {{0,0,{t}}};
Point(9) = {{{x},0,{t}}};
Line(1) = {{1,2}};
Circle(2) = {{2,3,4}};
Line(3) = {{4,5}};
Line(4) = {{5,6}};
Line(5) = {{6,7}};
Circle(6) = {{7,3,8}};
Line(7) = {{8,9}};
Line(8) = {{9,1}};
Curve Loop(1) = {{1,2,3,4,5,6,7,8}};
Plane Surface(1) = {{1}};
Extrude {{0,{width},0}} {{ Surface{{1}}; }}
Recursive Delete {{ Surface{{1}}; }}",
        x = arms[0],
        z = ro + arms[1]
    ))
}

fn bracket_side(p: &Part, ri: f64, outside: bool) -> Vec<FaceId> {
    let ro = ri + 2.0;
    let r = if outside { ro } else { ri };
    faces(p, |f| match f.kind {
        FaceKind::Cylinder => (f.radius.unwrap() - r).abs() < 1e-9,
        _ => {
            let (n, c) = (f.normal.unwrap(), f.centroid);
            let up = if outside { -1.0 } else { 1.0 };
            (n.z * up > 0.9 && c.z < 3.0) || (n.x * up > 0.9 && c.x < 0.0)
        }
    })
}

#[test]
fn a_bent_bracket_from_its_inside_and_its_outside() {
    if !gmsh() {
        return;
    }
    let ri = 3.0;
    for outside in [false, true] {
        let p = bracket(ri);
        let picked = bracket_side(&p, ri, outside);
        assert_eq!(picked.len(), 3);
        for m in measure_thickness(&p, &picked, &run::RunControl::default()).unwrap() {
            println!("bracket: {m:?}");
            assert!((m.constant().unwrap() - 2.0).abs() < 1e-9);
        }
        let p = shell_of(p, &picked);
        let m = mesh(&p, &settings(None));
        // Whichever side is picked, the middle is the same surface.
        let rm = ri + 1.0;
        let exact = 40.0 * (60.0 + 50.0 + rm * PI / 2.0);
        let n = check_normals(&m, |f, q| {
            let k = if outside { 1.0 } else { -1.0 };
            let (bend, normal) = match face(&p, f).kind {
                FaceKind::Cylinder => {
                    let out = unit([q[0], 0.0, q[2] - (ri + 2.0)]);
                    (true, times(out, k))
                }
                _ => (false, face(&p, f).normal.unwrap().to_array()),
            };
            let at = if bend {
                let out = times(normal, k * rm);
                [out[0], q[1], ri + 2.0 + out[2]]
            } else if normal[2].abs() > 0.5 {
                [q[0], q[1], 1.0]
            } else {
                [-rm, q[1], q[2]]
            };
            (normal, at)
        });
        let area = middle_area(&m);
        say("bracket", &m, area, exact, n);
        assert!((area / exact - 1.0).abs() < 1e-4);
        assert!(n.0 < 1e-6 && n.1 < 1e-9, "{n:?}");
        assert!(slip(&m) < SLIP);
        // The border: two ends and two long sides, on the picked side.
        let r = if outside { ri + 2.0 } else { ri };
        let border = 2.0 * (40.0 + 60.0 + 50.0 + r * PI / 2.0);
        assert!((free_length(&m) / border - 1.0).abs() < 2e-3);
        assert_eq!(m.face_tris.len(), 3);
        assert!(m.notes.is_empty(), "{:?}", m.notes);
    }
}

#[test]
fn a_rim_or_both_sides_of_a_sheet_are_refused_in_words() {
    if !gmsh() {
        return;
    }
    let p = bracket(3.0);
    let units = DisplayUnits::default();
    let mut both = bracket_side(&p, 3.0, true);
    both.extend(bracket_side(&p, 3.0, false));
    let e = pick_shell(&p, &both, units, &run::RunControl::default())
        .unwrap_err()
        .to_string();
    assert!(e.contains("two sides of the same sheet"), "{e}");
    // The four rims: two ends and the two sides along the bend.
    let wide = both;
    for f in p.faces.iter().filter(|f| !wide.contains(&f.id)) {
        let e = pick_shell(&p, &[f.id], units, &run::RunControl::default())
            .unwrap_err()
            .to_string();
        assert!(e.contains("narrow rim"), "face {}: {e}", f.id.0);
    }
}

#[test]
fn tubes_balls_and_cones_have_their_thickness_and_middle() {
    if !gmsh() {
        return;
    }
    // Tube, radius 50 outside, 48 inside, 120 long.
    let tube = "Cylinder(1) = {0,0,0, 0,0,120, 50};
Cylinder(2) = {0,0,0, 0,0,120, 48};
BooleanDifference{ Volume{1}; Delete; }{ Volume{2}; Delete; }";
    let ball = "Sphere(1) = {0,0,0, 50};
Sphere(2) = {0,0,0, 49};
BooleanDifference{ Volume{1}; Delete; }{ Volume{2}; Delete; }";
    for (what, script, t, r, area) in [
        ("tube", tube, 2.0, 50.0, 2.0 * PI * 49.0 * 120.0),
        ("tube inside", tube, 2.0, 48.0, 2.0 * PI * 49.0 * 120.0),
        ("ball", ball, 1.0, 50.0, 4.0 * PI * 49.5 * 49.5),
        ("ball inside", ball, 1.0, 49.0, 4.0 * PI * 49.5 * 49.5),
    ] {
        let p = solid(script);
        let round = faces(&p, |f| {
            f.kind != FaceKind::Plane && (f.radius.unwrap() - r).abs() < 1e-9
        });
        let got = measure_thickness(&p, &round, &run::RunControl::default()).unwrap();
        println!("{what}: {got:?}");
        assert!((got[0].constant().unwrap() - t).abs() < 1e-9);
        let p = shell_of(p, &round);
        let m = mesh(&p, &settings(None));
        let is_ball = what.starts_with("ball");
        let k = if what.ends_with("inside") { -1.0 } else { 1.0 };
        let rm = r - k * t / 2.0;
        let n = check_normals(&m, |_, q| {
            let z = if is_ball { q[2] } else { 0.0 };
            let out = unit([q[0], q[1], z]);
            let mut at = times(out, rm);
            if !is_ball {
                at[2] = q[2];
            }
            (times(out, k), at)
        });
        let found = middle_area(&m);
        say(what, &m, found, area, n);
        assert!((found / area - 1.0).abs() < 5e-4);
        assert!(n.0 < 1e-5 && n.1 < 1e-6, "{n:?}");
        assert!(slip(&m) < SLIP);
        let border = if is_ball { 0.0 } else { 4.0 * PI * r };
        assert!((free_length(&m) - border).abs() <= 0.02 * border);
    }
}

#[test]
fn a_cone_with_its_tip() {
    if !gmsh() {
        return;
    }
    // A surface: radius 30 at the bottom, 40 high, slant 50, with its tip.
    let p = part(
        "cone.step",
        "Cone(1) = {0,0,0, 0,0,40, 30, 0};
Delete { Volume{1}; }
Recursive Delete { Surface{2}; }",
        true,
    );
    let p = thick(p, 1.0);
    let m = mesh(&p, &settings(None));
    // The normal leans up by the slope 30/40: (0.8, 0.6) in (r, z). Not checked at the tip.
    let sign = m.shells.normals[0][0][2].signum();
    let n = check_normals(&m, |_, q| {
        let r = q[0].hypot(q[1]);
        if r < 1e-6 {
            // The tip: the lean of the normals there is checked below.
            return ([f64::NAN; 3], q);
        }
        (
            [sign * 0.8 * q[0] / r, sign * 0.8 * q[1] / r, sign * 0.6],
            q,
        )
    });
    let area = middle_area(&m);
    let exact = PI * 30.0 * 50.0;
    say("cone", &m, area, exact, n);
    assert_eq!(m.notes, [TIP_NOTE]);
    let mut tips = 0;
    for (t, n) in m.shells.tris.iter().zip(&m.shells.normals) {
        for (i, v) in t.iter().zip(n) {
            let p = m.nodes[*i];
            if p[0].hypot(p[1]) < 1e-6 {
                // At the tip every element has the direction of its own middle.
                let q: Point = std::array::from_fn(|k| t.iter().map(|i| m.nodes[*i][k]).sum());
                let r = q[0].hypot(q[1]);
                let own = [0.8 * q[0] / r, 0.8 * q[1] / r, 0.6].map(|x| x * sign);
                assert!(norm(sub(*v, own)) < 1e-4, "{v:?} {own:?}");
                tips += 1;
            }
            assert!(
                (v[2] * sign - 0.6).abs() < 1e-6,
                "{v:?} at {:?}",
                m.nodes[*i]
            );
        }
    }
    assert!(tips > 3);
    assert!((area / exact - 1.0).abs() < 1e-3);
    assert!(n.0 < 1e-5, "{n:?}");
    assert!(slip(&m) < SLIP);
}

#[test]
fn a_ring_and_a_free_form_surface_have_their_nodes_halfway() {
    if !gmsh() {
        return;
    }
    let ring = "Torus(1) = {0,0,0, 40, 10};
Delete { Volume{1}; }";
    let wave = "Point(1) = {0,0,0};
Point(2) = {30,0,25};
Point(3) = {60,0,-20};
Point(4) = {100,0,10};
Point(5) = {0,80,10};
Point(6) = {45,80,-15};
Point(7) = {70,80,30};
Point(8) = {100,80,0};
Point(9) = {-10,40,20};
Point(10) = {110,40,-10};
BSpline(1) = {1,2,3,4};
BSpline(2) = {5,6,7,8};
BSpline(3) = {1,9,5};
BSpline(4) = {4,10,8};
Curve Loop(1) = {1,4,-2,-3};
Surface(1) = {1};";
    for (what, script) in [("ring", ring), ("free form", wave)] {
        let p = thick(part("s.step", script, true), 0.5);
        let m = mesh(&p, &settings(None));
        let area = middle_area(&m);
        let exact: f64 = p.faces.iter().map(|f| f.area).sum();
        say(what, &m, area, exact, (0.0, 0.0));
        assert!((area / exact - 1.0).abs() < 2e-3);
        assert!(slip(&m) < SLIP);
        if what == "ring" {
            assert!((exact / (4.0 * PI * PI * 400.0) - 1.0).abs() < 1e-6);
            let k = m.shells.normals[0][0];
            let q = m.nodes[m.shells.tris[0][0]];
            let out = |q: Point| {
                let r = q[0].hypot(q[1]);
                unit([q[0] - 40.0 * q[0] / r, q[1] - 40.0 * q[1] / r, q[2]])
            };
            // A closed surface has its top outside.
            assert!(dot(k, out(q)) > 0.0);
            let n = check_normals(&m, |_, q| (out(q), q));
            println!("ring normals {n:?}");
            assert!(n.0 < 1e-5);
            assert_eq!(free_length(&m), 0.0);
        }
    }
}

/// A closed box of thin walls, 1.5 thick, 100 × 60 × 40 outside, open at the top.
const TRAY: &str = "Box(1) = {0,0,0, 100,60,40};
Box(2) = {1.5,1.5,1.5, 97,57,40};
BooleanDifference{ Volume{1}; Delete; }{ Volume{2}; Delete; }";

#[test]
fn a_box_of_thin_walls_keeps_its_folds() {
    if !gmsh() {
        return;
    }
    let p = solid(TRAY);
    let outside = faces(&p, |f| {
        let (c, n) = (f.centroid, f.normal.unwrap());
        let on = [
            c.x.abs() < 1e-9,
            (c.x - 100.0).abs() < 1e-9,
            c.y.abs() < 1e-9,
        ]
        .into_iter()
        .chain([(c.y - 60.0).abs() < 1e-9, c.z.abs() < 1e-9]);
        on.into_iter().any(|x| x) && n.z < 0.5
    });
    assert_eq!(outside.len(), 5);
    for m in measure_thickness(&p, &outside, &run::RunControl::default()).unwrap() {
        println!("tray: {m:?}");
        assert!((m.constant().unwrap() - 1.5).abs() < 1e-9);
    }
    let p = shell_of(p, &outside);
    let m = mesh(&p, &settings(None));
    let n = check_normals(&m, |f, q| {
        let n = face(&p, f).normal.unwrap().to_array();
        (n, std::array::from_fn(|k| q[k] - 0.75 * n[k]))
    });
    let area = middle_area(&m);
    let exact = 100.0 * 60.0 + 2.0 * 160.0 * 40.0;
    say("tray", &m, area, exact, n);
    assert!((area / exact - 1.0).abs() < 1e-9);
    assert!(n.0 < 1e-6 && n.1 < 1e-9);
    // Open at the top only.
    assert!((free_length(&m) - 320.0).abs() < 1e-6);
    assert_eq!(m.edge_lines.len(), 12);
}

#[test]
fn a_plate_with_holes_and_one_with_a_rib() {
    if !gmsh() {
        return;
    }
    let p = solid(
        "Box(1) = {0,0,0, 120,80,3};
Cylinder(2) = {30,40,-1, 0,0,5, 10};
Cylinder(3) = {80,40,-1, 0,0,5, 15};
BooleanDifference{ Volume{1}; Delete; }{ Volume{2,3}; Delete; }",
    );
    let top = faces(&p, |f| f.normal.is_some_and(|n| n.z > 0.9));
    let p = shell_of(p, &top);
    let m = mesh(&p, &settings(None));
    let area = middle_area(&m);
    let exact = 120.0 * 80.0 - PI * 325.0;
    say("plate", &m, area, exact, (0.0, 0.0));
    assert!((area / exact - 1.0).abs() < 1e-4);
    assert!(slip(&m) < SLIP);
    // The edge of a hole is a rim, not a side.
    let hole = faces(&p, |f| f.kind == FaceKind::Cylinder);
    let e = pick_shell(
        &p,
        &hole[..1],
        DisplayUnits::default(),
        &run::RunControl::default(),
    )
    .unwrap_err();
    println!("{e}");

    // A rib of 5 below a plate of 3: the plate is still 3 thick; the back carried on says so.
    let ribbed = solid(
        "Box(1) = {0,0,0, 120,80,3};
Box(2) = {55,0,-20, 5,80,20};
BooleanUnion{ Volume{1}; Delete; }{ Volume{2}; Delete; }",
    );
    let top = faces(&ribbed, |f| {
        f.normal.is_some_and(|n| n.z > 0.9) && f.centroid.z > 2.9
    });
    let found = measure_thickness(&ribbed, &top, &run::RunControl::default()).unwrap();
    println!("ribbed: {found:?}");
    assert!((found[0].constant().unwrap() - 3.0).abs() < 1e-9);
}

#[test]
fn an_uneven_sheet_and_a_solid_ball_give_no_thickness() {
    if !gmsh() {
        return;
    }
    // A wedge from 2 to 4 over 100 (seen square to its flat bottom).
    let p = solid(
        "Point(1) = {0,0,0};
Point(2) = {100,0,0};
Point(3) = {100,0,4};
Point(4) = {0,0,2};
Line(1) = {1,2};
Line(2) = {2,3};
Line(3) = {3,4};
Line(4) = {4,1};
Curve Loop(1) = {1,2,3,4};
Plane Surface(1) = {1};
Extrude {0,50,0} { Surface{1}; }
Recursive Delete { Surface{1}; }",
    );
    let bottom = faces(&p, |f| f.normal.is_some_and(|n| n.z < -0.99));
    let found = &measure_thickness(&p, &bottom, &run::RunControl::default()).unwrap()[0];
    println!("wedge: {found:?}");
    let SheetThickness::Varies(lo, hi) = found.found else {
        panic!("{found:?}");
    };
    // The first and last of 16 points in cells of equal width: 1/32 from the ends.
    assert!(
        (2.0..2.2).contains(&lo) && (3.8..=4.0).contains(&hi),
        "{lo} {hi}"
    );
    let picked = pick_shell(
        &p,
        &bottom,
        DisplayUnits::default(),
        &run::RunControl::default(),
    )
    .unwrap();
    assert_eq!(picked.faces[0].thickness(), None);
    assert!(
        picked.notes[0].contains("not equally thick"),
        "{:?}",
        picked.notes
    );

    let ball = solid("Sphere(1) = {0,0,0, 20};");
    let found =
        &measure_thickness(&ball, &faces(&ball, |_| true), &run::RunControl::default()).unwrap()[0];
    assert_eq!(found.found, SheetThickness::NoOpposite);
    let halves = solid(
        "Point(1) = {5,0,0};
Point(2) = {0,0,0};
Point(3) = {-5,0,0};
Circle(1) = {1,2,3};
Circle(2) = {3,2,1};
Curve Loop(1) = {1,2};
Plane Surface(1) = {1};
Extrude {0,0,100} { Surface{1}; }
Recursive Delete { Surface{1}; }",
    );
    for f in measure_thickness(
        &halves,
        &faces(&halves, |f| f.kind == FaceKind::Cylinder),
        &run::RunControl::default(),
    )
    .unwrap()
    {
        println!("bar: {f:?}");
        assert_eq!(f.found, SheetThickness::NoOpposite);
    }
    let bar = solid("Cylinder(1) = {0,0,0, 0,0,100, 5};");
    let round = faces(&bar, |f| f.kind == FaceKind::Cylinder);
    let found = &measure_thickness(&bar, &round, &run::RunControl::default()).unwrap()[0];
    assert_eq!(found.found, SheetThickness::NoOpposite);
}

#[test]
fn a_tight_bend_is_meshed_from_the_inside_and_refused_when_it_folds_over() {
    if !gmsh() {
        return;
    }
    // Inside radius 0.4 with 2 mm sheet: below half the thickness.
    let ri = 0.4;
    for outside in [false, true] {
        let p = bracket(ri);
        let picked = bracket_side(&p, ri, outside);
        let p = shell_of(p, &picked);
        let m = mesh(&p, &settings(None));
        let exact = 40.0 * (60.0 + 50.0 + (ri + 1.0) * PI / 2.0);
        let area = middle_area(&m);
        say("tight bend", &m, area, exact, (0.0, 0.0));
        assert!((area / exact - 1.0).abs() < 1e-3);
        assert!(slip(&m) < SLIP);
        if outside {
            // A typed thickness above the outside radius of 2.4 turns the inside over.
            let mut p = p;
            for f in &mut p.shell.as_mut().unwrap().faces {
                f.typed = Some(3.0);
            }
            let e = mesh_shell(&p, &settings(None), None, &RunControl::default()).unwrap_err();
            assert!(e.to_string().contains("fold over itself"), "{e}");
        }
    }
}

/// Surfaces of a bent sheet, drawn so that their own normals do not agree: a floor, a wall
/// and a quarter of a tube between other walls.
const LOOSE_SHEET: &str = "Rectangle(1) = {0,0,0, 60,40};
Rectangle(2) = {0,0,0, 30,40};
Rotate { {0,1,0}, {0,0,0}, -Pi/2 } { Surface{2}; }
Point(100) = {60,0,0};
Point(101) = {60,0,20};
Point(102) = {80,0,20};
Circle(100) = {100,101,102};
Extrude {0,40,0} { Curve{100}; }";

#[test]
fn surface_files_are_sewn_with_one_side_on_top() {
    if !gmsh() {
        return;
    }
    for name in ["sheet.step", "sheet.iges"] {
        let p = thick(part(name, LOOSE_SHEET, true), 1.0);
        println!(
            "{name}: {:?}",
            p.faces.iter().map(|f| f.normal).collect::<Vec<_>>()
        );
        assert_eq!(p.faces.len(), 3);
        // Three rectangles have 12 sides; two are shared.
        assert_eq!(p.edges.len(), 10);
        let m = mesh(&p, &settings(None));
        let exact = 40.0 * (60.0 + 30.0 + 10.0 * PI);
        let area = middle_area(&m);
        say(name, &m, area, exact, (0.0, 0.0));
        assert!((area / exact - 1.0).abs() < 1e-4);
        let border = 2.0 * (40.0 + 60.0 + 30.0 + 10.0 * PI);
        assert!((free_length(&m) / border - 1.0).abs() < 2e-3);
        assert!(slip(&m) < SLIP);
        // The normals of the flat faces in the project are those of the mesh.
        for f in &m.shells.faces {
            if let Some(n) = face(&p, f.face).normal {
                let first = m.shells.normals[f.elements.start][0];
                assert!(dot(first, n.to_array()) > 0.999_999);
            }
        }
        // Moved in the project, the mesh moves along.
        let place = Placement {
            offset: Vec3::new(10.0, 20.0, 30.0),
            angles_deg: [0.0; 3],
        };
        let mut s = Session::new(Project::new("t"));
        let study = new_study(&mut s);
        let id = add(&mut s, study, name, LOOSE_SHEET, true)[0];
        s.apply(Command::SetPartPlacement {
            part: id,
            placement: Some(place),
        })
        .unwrap();
        let moved = thick(s.project().part(id).unwrap().clone(), 1.0);
        let n = mesh(&moved, &settings(None));
        assert!((middle_area(&n) / middle_area(&m) - 1.0).abs() < 1e-6);
        let low = |m: &FeMesh, k: usize| m.nodes.iter().map(|p| p[k]).fold(f64::MAX, f64::min);
        for (k, by) in [10.0, 20.0, 30.0].into_iter().enumerate() {
            assert!((low(&n, k) - low(&m, k) - by).abs() < 1e-6);
        }
        assert_eq!(
            simplesim_mesh::split::import_part(&moved)
                .unwrap()
                .faces
                .len(),
            3
        );
    }
}

/// Tanks of surfaces: a cylinder of radius 30 and length 50 with half balls on both ends, in
/// one piece and with the cylinder and the caps in halves the other way round, and a cone.
#[test]
fn surfaces_with_tips_and_three_at_an_edge_are_joined() {
    if !gmsh() {
        return;
    }
    let tank = "Cylinder(1) = {0,0,-50, 0,0,50, 30};
Sphere(2) = {0,0,0, 30, 0, Pi/2};
Sphere(3) = {0,0,-50, 30, -Pi/2, 0};
Delete { Volume{1,2,3}; }
Recursive Delete { Surface{2,3,5,7}; }";
    let halves = "Cylinder(1) = {0,0,-50, 0,0,50, 30, Pi};
Cylinder(2) = {0,0,-50, 0,0,50, 30, Pi};
Rotate { {0,0,1}, {0,0,0}, Pi } { Volume{2}; }
Sphere(3) = {0,0,0, 30, 0, Pi/2};
Delete { Volume{1,2,3}; }
Recursive Delete { Surface{2,3,4,5,7,8,9,10,12}; }";
    // Three plates on one edge.
    let star = "Rectangle(1) = {0,0,0, 60,40};
Rectangle(2) = {0,0,0, 60,40};
Rectangle(3) = {0,0,0, 60,40};
Rotate { {0,1,0}, {0,0,0}, 2*Pi/3 } { Surface{2}; }
Rotate { {0,1,0}, {0,0,0}, 4*Pi/3 } { Surface{3}; }";
    let side = 2.0 * PI * 30.0 * 50.0;
    let cap = 2.0 * PI * 900.0;
    for (what, script, n, area, free) in [
        ("tank", tank, 3, side + 2.0 * cap, 0.0),
        ("halves", halves, 3, side + cap, 60.0 * PI),
        ("star", star, 3, 7200.0, 3.0 * 160.0),
    ] {
        for ext in ["step", "iges"] {
            let name = format!("{what}.{ext}");
            let p = thick(part(&name, script, true), 1.0);
            assert_eq!(p.faces.len(), n, "{name}: {:#?}", p.faces);
            let m = mesh(&p, &settings(None));
            let found = middle_area(&m);
            if what == "star" {
                assert_eq!(m.notes, [UNCLEAR_SIDES_NOTE]);
                // Then the surfaces can only be the middle of the sheets.
                let mut p = p.clone();
                p.shell.as_mut().unwrap().faces[1].position = Some(SurfacePosition::Top);
                let e = mesh_shell(&p, &settings(None), None, &RunControl::default());
                assert!(e.unwrap_err().to_string().contains("must be the middle"));
                // The common edge is one row of nodes.
                let on_edge = m.nodes.iter().filter(|p| p[0].hypot(p[2]) < 1e-9).count();
                let on_side = m
                    .nodes
                    .iter()
                    .filter(|p| (p[0] - 60.0).abs() < 1e-9)
                    .count();
                assert!(on_edge <= on_side + 2, "{on_edge} {on_side}");
                continue;
            }
            say(&name, &m, found, area, (0.0, 0.0));
            assert!((found / area - 1.0).abs() < 5e-4);
            assert!(slip(&m) < SLIP);
            assert!((free_length(&m) - free).abs() <= 2e-2 * free, "{name}");
            let out = check_normals(&m, |_, q| {
                let z = q[2] - q[2].clamp(-50.0, 0.0);
                (unit([q[0], q[1], z]), q)
            });
            println!("normals {out:?}");
            assert!(out.0 < 1e-4 || out.0 > 180.0 - 1e-4, "{out:?}");
        }
    }
}

/// Edges with a gap below the tolerance are joined, and those with a larger one are not.
#[test]
fn small_gaps_are_closed() {
    if !gmsh() {
        return;
    }
    for ext in ["step", "iges"] {
        for (gap, joined) in [(0.005, true), (0.05, false)] {
            let script = format!(
                "Rectangle(1) = {{0,0,0, 60,40}};
Rectangle(2) = {{{},0,0, 30,40}};",
                60.0 + gap
            );
            let p = thick(part(&format!("gap.{ext}"), &script, true), 1.0);
            let m = mesh(&p, &settings(None));
            let border = if joined { 260.0 } else { 340.0 };
            assert!(
                (free_length(&m) - border).abs() < 0.1,
                "{gap} {}",
                free_length(&m)
            );
            let n = check_normals(&m, |f, q| (face(&p, f).normal.unwrap().to_array(), q));
            assert!(n.0 < 1e-6, "{n:?}");
        }
    }
}

#[test]
fn sizes_draft_and_controls() {
    if !gmsh() {
        return;
    }
    let tube = thick(
        part(
            "t.step",
            "Cylinder(1) = {0,0,0, 0,0,120, 50};
Delete { Volume{1}; }
Recursive Delete { Surface{2,3}; }",
            true,
        ),
        1.0,
    );
    assert_eq!(tube.faces.len(), 1);
    let widest = |m: &FeMesh| {
        let turn = |a: Point, b: Point| norm(cross(a, b)).atan2(dot(a, b)).to_degrees();
        (m.shells.normals.iter())
            .flat_map(|n| [turn(n[0], n[1]), turn(n[1], n[2]), turn(n[2], n[0])])
            .fold(0.0, f64::max)
    };
    let m = mesh(&tube, &settings(Some(60.0)));
    println!("coarse tube: turn {} notes {:?}", widest(&m), m.notes);
    assert!(widest(&m) <= 40.0 && m.notes.is_empty());
    // The mesher of a part gives the shell of a shell, not a solid.
    let same = mesh_part(&tube, &settings(Some(60.0)), &RunControl::default()).unwrap();
    assert_eq!(same, m);
    let fine = MeshSettings {
        curvature: Some(32),
        ..settings(Some(60.0))
    };
    let f = mesh(&tube, &fine);
    println!("fine tube: turn {}", widest(&f));
    assert!(widest(&f) <= 20.0);

    let draft = MeshSettings {
        draft_shells: true,
        ..settings(None)
    };
    let d = mesh(&tube, &draft);
    assert!(d.shells.tri_mid.is_empty() && !d.is_quadratic());
    assert_eq!(d.notes, [FLAT_ELEMENTS_NOTE]);

    let control = MeshSettings {
        controls: vec![MeshControl {
            region: MeshRegion::Sphere {
                centre: Vec3::new(50.0, 0.0, 60.0),
                radius: 10.0,
            },
            size: 1.0,
            growth: 1.4,
        }],
        ..settings(Some(20.0))
    };
    let c = mesh(&tube, &control);
    let near = |m: &FeMesh| {
        let q = [50.0, 0.0, 60.0];
        m.nodes.iter().filter(|p| norm(sub(**p, q)) < 10.0).count()
    };
    assert!(near(&c) > 300, "{}", near(&c));
}

#[test]
fn shells_solids_and_frames_in_one_mesh() {
    if !gmsh() {
        return;
    }
    let mut s = Session::new(Project::new("t"));
    let study = new_study(&mut s);
    let sheet = add(&mut s, study, "sheet.step", LOOSE_SHEET, true)[0];
    let block = "Box(1) = {0,0,-20, 60,40,15};";
    let one = add(&mut s, study, "one.step", block, false)[0];
    let far = "Box(1) = {0,100,0, 30,30,30};";
    let two = add(&mut s, study, "two.step", far, false)[0];
    let points = [[0.0, 0.0, 50.0], [100.0, 0.0, 50.0], [100.0, 80.0, 50.0]];
    let point = |i: u32| BeamPoint {
        id: BeamPointId(i),
        position: {
            let [x, y, z] = points[i as usize - 1];
            Vec3::new(x, y, z)
        },
    };
    let beam = |i, a, b| Beam::new(BeamId(i), BeamPointId(a), BeamPointId(b));
    let frame = Command::AddFrame {
        name: "Frame".into(),
        points: (1..=3).map(point).collect(),
        beams: vec![beam(1, 1, 2), beam(2, 2, 3)],
        source: None,
        studies: vec![study],
    };
    let frame = FrameId(s.apply(frame).unwrap().created[0]);
    let mut project = s.project().clone();
    for p in &mut project.parts {
        if p.id == sheet {
            *p = thick(p.clone(), 1.0);
        }
    }
    let mut job = StudyToMesh::of(&project, study).unwrap();
    job.beam_elements.insert((frame, BeamId(2)), 4);
    let settings = MeshSettings {
        controls: vec![
            MeshControl {
                region: MeshRegion::Target {
                    target: Target::Faces {
                        part: sheet,
                        faces: vec![FaceId(1)],
                    },
                },
                size: 2.0,
                growth: 1.5,
            },
            MeshControl {
                region: MeshRegion::Target {
                    target: Target::Faces {
                        part: one,
                        faces: vec![FaceId(1)],
                    },
                },
                size: 500.0,
                growth: 1.5,
            },
        ],
        ..settings(None)
    };
    let control = RunControl::default();
    let m = mesh_study(&job, &settings, None, &control).unwrap();
    println!("{:?} {:?}", m.notes, m.parts);
    // The number of the control is the user's, not that among those of the part.
    assert!(
        m.notes.iter().any(|n| n.contains("Mesh control 2 asks")),
        "{:?}",
        m.notes
    );
    let order: Vec<PartId> = m.parts.iter().map(|p| p.keys.part).collect();
    assert_eq!(order, [sheet, one, two]);
    let volume: f64 = (m.tets.iter()).map(|t| run::tet_volume(&m.nodes, t)).sum();
    assert!((volume - (60.0 * 40.0 * 15.0 + 27_000.0)).abs() < 1e-6 * volume);
    // Every face of every part is there under its key, on its own nodes.
    for p in &m.parts {
        let part = project.part(p.keys.part).unwrap();
        for f in part.faces.iter() {
            let tris = &m.face_tris[&m.face_key(part.id, f.id).unwrap()];
            assert!(tris.iter().flatten().all(|n| p.nodes.contains(n)));
            let area: f64 = (tris.iter())
                .map(|t| {
                    let [a, b, c] = t.map(|i| m.nodes[i]);
                    norm(cross(sub(b, a), sub(c, a))) / 2.0
                })
                .sum();
            assert!((area / f.area - 1.0).abs() < 0.01);
        }
        for e in part.edges.iter() {
            let lines = &m.edge_lines[&m.edge_key(part.id, e.id).unwrap()];
            assert!(lines.iter().flatten().all(|n| p.nodes.contains(n)));
        }
    }
    assert_eq!(m.shells.parts[0].part, sheet);
    let shell_nodes = m.shells.parts[0].nodes.clone();
    assert!(
        (0..m.shells.tris.len())
            .all(|e| { m.shells.nodes_of(e).iter().all(|n| shell_nodes.contains(n)) })
    );
    let of = &m.beams.frames[0];
    assert_eq!(of.nodes.end, m.nodes.len());
    assert_eq!(m.nodes[of.points[&BeamPointId(3)]], points[2]);
    assert_eq!(m.beams.elements_of(frame, BeamId(1)).unwrap().len(), 1);
    let four = m.beams.elements_of(frame, BeamId(2)).unwrap();
    assert_eq!(four.len(), 4);
    assert_eq!(
        m.nodes[m.beams.elements[four.start][1]],
        [100.0, 20.0, 50.0]
    );
    assert_eq!(
        m.beams.elements[four.start][0], m.beams.elements[0][1],
        "the beams share the node at their point"
    );
}

#[test]
fn a_study_with_solids_only_gets_exactly_the_mesh_it_had() {
    if !gmsh() {
        return;
    }
    let mut s = Session::new(Project::new("t"));
    let study = new_study(&mut s);
    let control = RunControl::default();
    let set = settings(Some(8.0));
    let one = add(
        &mut s,
        study,
        "one.step",
        "Box(1) = {0,0,0, 60,40,15};",
        false,
    )[0];
    let alone = mesh_part(s.project().part(one).unwrap(), &set, &control).unwrap();
    let job = StudyToMesh::of(s.project(), study).unwrap();
    assert_eq!(mesh_study(&job, &set, None, &control).unwrap(), alone);
    add(
        &mut s,
        study,
        "two.step",
        "Box(1) = {0,0,15, 30,40,10};",
        false,
    );
    apply_with_joints(&mut s, vec![]).unwrap();
    let job = AssemblyToMesh::of(s.project(), study).unwrap();
    assert_eq!(job.joints.len(), 1);
    let old = AssemblyToMesh::of(s.project(), study).unwrap();
    let old = mesh_assembly(&old, &set, None, &control).unwrap();
    let job = StudyToMesh::of(s.project(), study).unwrap();
    let new = mesh_study(&job, &set, None, &control).unwrap();
    assert_eq!(new, old);
    assert!(new.shells.tris.is_empty() && new.beams.elements.is_empty());
}

/// The normal at the first corner of every face.
fn tops(m: &FeMesh) -> Vec<Point> {
    (m.shells.faces.iter())
        .map(|f| m.shells.normals[f.elements.start][0])
        .collect()
}

#[test]
fn walls_between_faces_do_not_part_the_sides_of_a_sheet() {
    if !gmsh() {
        return;
    }
    // A plate in two halves drawn in opposite directions, with a wall on the line between.
    let halves = "Rectangle(1) = {0,0,0, 50,40};
Rectangle(2) = {50,-40,0, 50,40};
Rotate { {1,0,0}, {50,0,0}, Pi } { Surface{2}; }
Rectangle(3) = {50,0,0, 30,40};
Rotate { {0,1,0}, {50,0,0}, -Pi/2 } { Surface{3}; }";
    for ext in ["step", "iges"] {
        let p = thick(part(&format!("halves.{ext}"), halves, true), 1.0);
        let m = mesh(&p, &settings(None));
        let n = tops(&m);
        println!("{n:?} {:?}", m.notes);
        assert!(n[0][2] > 0.999 && n[1][2] > 0.999, "{n:?}");
        assert!(m.notes.is_empty());
        // The project says the same as the mesh.
        assert!(p.faces[..2].iter().all(|f| f.normal.unwrap().z > 0.999));
        // So "top" puts the middle below both halves.
        let mut p = p;
        for f in &mut p.shell.as_mut().unwrap().faces {
            f.position = Some(SurfacePosition::Top);
        }
        let m = mesh(&p, &settings(None));
        for f in &m.shells.faces[..2] {
            let e = f.elements.start;
            assert!((m.shells.middle_of(e, &m.nodes).unwrap()[0][2] + 0.5).abs() < 1e-9);
        }
    }
    // A box in two cells: the skin has its top outside all the way round.
    let cells = "Box(1) = {0,0,0, 50,40,30};
Box(2) = {50,0,0, 50,40,30};
BooleanFragments{ Volume{1}; Delete; }{ Volume{2}; Delete; }
Delete { Volume{1,2}; }";
    let p = thick(part("cells.step", cells, true), 1.0);
    assert_eq!(p.faces.len(), 11);
    let m = mesh(&p, &settings(None));
    assert!(m.notes.is_empty(), "{:?}", m.notes);
    for (f, n) in m.shells.faces.iter().zip(tops(&m)) {
        let c = face(&p, f.face).centroid.to_array();
        let out = sub(c, [50.0, 20.0, 15.0]);
        let baffle = (c[0] - 50.0).abs() < 1e-6 && (c[1] - 20.0).abs() < 1e-6 && c[2] == 15.0;
        assert!(baffle || dot(out, n) > 0.0, "face {}: {n:?}", f.face.0);
    }
}

#[test]
fn very_tight_bends_keep_the_mesh_small_and_the_middle_right() {
    if !gmsh() {
        return;
    }
    for ri in [0.2, 0.05] {
        for outside in [false, true] {
            let p = angle(ri, [500.0, 500.0], 500.0);
            let ro = ri + 2.0;
            let r = if outside { ro } else { ri };
            let picked = faces(&p, |f| match f.kind {
                FaceKind::Cylinder => (f.radius.unwrap() - r).abs() < 1e-9,
                _ => {
                    let (n, c) = (f.normal.unwrap(), f.centroid);
                    let k = if outside { -1.0 } else { 1.0 };
                    (n.z * k > 0.9 && c.z < 3.0) || (n.x * k > 0.9 && c.x < 0.0)
                }
            });
            let p = shell_of(p, &picked);
            let start = std::time::Instant::now();
            let m = mesh(&p, &settings(None));
            let time = start.elapsed();
            let exact = 500.0 * (1000.0 + (ri + 1.0) * PI / 2.0);
            let area = middle_area(&m);
            // The bend itself, and how far its middle is from the exact arc.
            let bend = m
                .shells
                .faces
                .iter()
                .find(|f| face(&p, f.face).kind == FaceKind::Cylinder);
            let mut off = 0.0_f64;
            let mut bent = 0.0;
            for e in bend.unwrap().elements.clone() {
                let q = m.shells.middle_of(e, &m.nodes).unwrap();
                for x in &q {
                    off = off.max((x[0].hypot(x[2] - ro) - (ri + 1.0)).abs());
                }
                // Halfway along each edge the curved element is at (3a + 6m - b) / 8.
                for (a, b, c) in [(0, 1, 3), (1, 2, 4), (2, 0, 5)] {
                    for (a, b) in [(a, b), (b, a)] {
                        let x: Point = std::array::from_fn(|k| {
                            (3.0 * q[a][k] + 6.0 * q[c][k] - q[b][k]) / 8.0
                        });
                        bent = f64::max(bent, (x[0].hypot(x[2] - ro) - (ri + 1.0)).abs());
                    }
                }
            }
            println!(
                "ri {ri} outside {outside}: {} elements in {time:?}, area {:+.1e}, middle of the \
                 bend off by {off:.1e} at nodes and {bent:.1e} between, slip {:.1e}, {:?}",
                m.shells.tris.len(),
                area / exact - 1.0,
                slip(&m),
                m.notes
            );
            assert!((m.shells.tris.len() as f64) < 1.1 * MOST_ELEMENTS);
            assert!((area / exact - 1.0).abs() < 1e-4);
            assert!(off < 1e-9 && bent < 0.02 * 2.0);
            assert_eq!(m.notes, [TIGHT_BENDS_NOTE]);
        }
    }
    // A foil of 0.02 is thin in the same bend: there the limit makes the elements coarser.
    let foil = "Point(1) = {500,0,0};
Point(2) = {0,0,0};
Point(3) = {0,0,0.2};
Point(4) = {-0.2,0,0.2};
Point(5) = {-0.2,0,500};
Line(1) = {1,2};
Circle(2) = {2,3,4};
Line(3) = {4,5};
Extrude {0,500,0} { Curve{1,2,3}; }";
    let p = thick(part("foil.step", foil, true), 0.02);
    let start = std::time::Instant::now();
    let m = mesh(&p, &settings(None));
    println!(
        "foil: {} elements in {:?}, slip {:.1e}, {:?}",
        m.shells.tris.len(),
        start.elapsed(),
        slip(&m),
        m.notes
    );
    assert!((m.shells.tris.len() as f64) < 1.1 * MOST_ELEMENTS);
    assert_eq!(m.notes, [COARSE_BENDS_NOTE]);

    // A coarse control on a flat face does not switch the limit off, also not a fine one on a
    // small spot.
    let bend = (p.faces.iter())
        .find(|f| f.kind == FaceKind::Cylinder)
        .unwrap()
        .id;
    let flat = p.faces.iter().find(|f| f.id != bend).unwrap().id;
    let with = |region: MeshRegion, size: f64| MeshSettings {
        controls: vec![MeshControl {
            region,
            size,
            growth: 1.4,
        }],
        ..settings(None)
    };
    let on = |face: FaceId| MeshRegion::Target {
        target: Target::Faces {
            part: p.id,
            faces: vec![face],
        },
    };
    let c = mesh(&p, &with(on(flat), 20.0));
    println!("control of 20: {} {:?}", c.shells.tris.len(), c.notes);
    assert!((c.shells.tris.len() as f64) < 1.5 * MOST_ELEMENTS);
    assert_eq!(c.notes, [COARSE_BENDS_NOTE]);
    let spot = MeshRegion::Sphere {
        centre: Vec3::new(250.0, 250.0, 0.0),
        radius: 2.0,
    };
    let c = mesh(&p, &with(spot, 0.1));
    println!("spot of 0.1: {} {:?}", c.shells.tris.len(), c.notes);
    let near = |p: &&Point| norm(sub(**p, [250.0, 250.0, 0.0])) < 2.0;
    assert!(c.nodes.iter().filter(near).count() > 1500);
    assert!((c.shells.tris.len() as f64) < 2.0 * MOST_ELEMENTS);
    // A control on the bend does what the note says, and the size of the mesh is told.
    let c = mesh(&p, &with(on(bend), 0.08));
    println!("bend of 0.08: {} {:?}", c.shells.tris.len(), c.notes);
    if cfg!(windows) {
        // 6 250 elements along the bend are more than Gmsh can do on Windows, see `MOST_ALONG`.
        assert!(c.notes.iter().any(|n| n.contains(LONG_AND_THIN_NOTE)));
    } else {
        assert_eq!(c.notes.len(), 1);
        let count = c.shells.tris.len();
        assert!(c.notes[0].contains(&format!("has {count} elements")));
    }
    // A size that both can do.
    let c = mesh(&p, &with(on(bend), 0.13));
    println!("bend of 0.13: {} {:?}", c.shells.tris.len(), c.notes);
    assert!(!c.notes.iter().any(|n| n.contains(LONG_AND_THIN_NOTE)));
    assert!(!c.notes.contains(&COARSE_BENDS_NOTE.to_string()));
}

#[test]
fn a_long_thin_tube_gets_enough_elements_round_it() {
    if !gmsh() {
        return;
    }
    let tube = "Cylinder(1) = {0,0,0, 0,0,3000, 0.5};
Delete { Volume{1}; }
Recursive Delete { Surface{2,3}; }";
    let p = thick(part("tube.step", tube, true), 0.02);
    let m = mesh(&p, &settings(None));
    let area = middle_area(&m);
    println!("{} elements, {:?}", m.shells.tris.len(), m.notes);
    assert!((area / (PI * 3000.0) - 1.0).abs() < 1e-2);
    assert!(slip(&m) < SLIP);
}

#[test]
fn a_narrow_strip_that_folds_over_is_no_tip() {
    if !gmsh() {
        return;
    }
    // A bend of radius 1.2 and 1 wide, typed 4 thick.
    let p = angle(0.2, [20.0, 20.0], 1.0);
    let bend = faces(&p, |f| f.radius.is_some_and(|r| (r - 2.2).abs() < 1e-9));
    let mut p = p;
    p.shell = Some(Shell {
        source: ShellSource::SolidFaces,
        faces: vec![ShellFace {
            typed: Some(4.0),
            ..ShellFace::new(bend[0])
        }],
        edges: vec![],
    });
    let e = mesh_shell(&p, &settings(None), None, &RunControl::default()).unwrap_err();
    assert!(e.to_string().contains("fold over itself"), "{e}");
}

/// The sizes that a pass of adaptive meshing asks for are those of the next mesh, also where the sheet
/// is curved; and the mesh knows the angles of the sheet at its corners.
#[test]
fn the_sizes_of_a_pass_and_the_angles_at_corners() {
    use simplesim_core::adaptive::SizeField;
    use std::sync::Arc;

    if !gmsh() {
        return;
    }
    let run = |p: &Part, s: &MeshSettings, sizes: Option<&SizeField>| {
        mesh_shell(p, s, sizes, &RunControl::new()).unwrap()
    };
    let adaptive = |size: f64| MeshSettings {
        adaptive: Some(AdaptiveSettings::default()),
        ..settings(Some(size))
    };
    let dist = |a: Point, b: Point| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt();
    // A tube, finer towards one end, and a plate.
    let tube = "Circle(1) = {0,0,0, 30, 0, 2*Pi};
Extrude {0,0,90} { Curve{1}; }";
    let plate = "Rectangle(1) = {0,0,0, 60,90, 0};
Rotate { {1,0,0}, {0,0,0}, Pi/2 } { Surface{1}; }";
    for script in [tube, plate] {
        let p = thick(part("sheet.step", script, true), 1.0);
        let first = run(&p, &adaptive(12.0), None);
        let wanted = |z: f64| 2.0 + 0.06 * z;
        let field = SizeField {
            node_size: first.nodes.iter().map(|x| wanted(x[2])).collect(),
            mesh: Arc::new(first),
            coarsest: 1.5,
        };
        let next = run(&p, &adaptive(12.0), Some(&field));
        for band in 0..3 {
            let (lo, hi) = (30.0 * f64::from(band), 30.0 * f64::from(band + 1));
            let (mut sum, mut want, mut n) = (0.0, 0.0, 0.0);
            for t in &next.shells.tris {
                for (i, j) in [(0, 1), (1, 2), (2, 0)] {
                    let (a, b) = (next.nodes[t[i]], next.nodes[t[j]]);
                    let z = 0.5 * (a[2] + b[2]);
                    if (lo..hi).contains(&z) {
                        sum += dist(a, b);
                        want += wanted(z);
                        n += 1.0;
                    }
                }
            }
            println!("{lo} to {hi}: {:.2} of {:.2}", sum / n, want / n);
            assert!((sum / want - 1.0).abs() < 0.15);
        }
        // Where little happens, up to 1.5 times the size of the first mesh.
        let wide = SizeField {
            node_size: vec![100.0; field.mesh.nodes.len()],
            ..field.clone()
        };
        let coarse = run(&p, &adaptive(6.0), Some(&wide));
        let usual = run(&p, &adaptive(6.0), None);
        let share = coarse.shells.tris.len() as f64 / usual.shells.tris.len() as f64;
        println!("coarser: {share:.2} of the elements");
        assert!((0.35..0.7).contains(&share));
    }

    // An L with a rounding of 5 in its corner and a flap folded up at its end.
    let script = "Point(1) = {0,0,0};
Point(2) = {60,0,0};
Point(3) = {60,30,0};
Point(4) = {35,30,0};
Point(5) = {35,35,0};
Point(6) = {30,35,0};
Point(7) = {30,60,0};
Point(8) = {0,60,0};
Line(1) = {1,2};
Line(2) = {2,3};
Line(3) = {3,4};
Circle(4) = {4,5,6};
Line(5) = {6,7};
Line(6) = {7,8};
Line(7) = {8,1};
Curve Loop(1) = {1:7};
Plane Surface(1) = {1};
Extrude {0,0,20} { Curve{2}; }";
    let p = thick(part("sheet.step", script, true), 1.0);
    let mesh = run(&p, &adaptive(20.0), None);
    let at = |x: Point| {
        let n = (0..mesh.nodes.len()).find(|n| dist(mesh.nodes[*n], x) < 1e-6);
        mesh.cad_angles.corners[&n.unwrap()]
    };
    for (x, want) in [
        ([0.0, 0.0, 0.0], 90.0),
        // Where the rounding meets its neighbours, whatever the elements look like.
        ([35.0, 30.0, 0.0], 180.0),
        ([30.0, 35.0, 0.0], 180.0),
        // Both sides of the fold together.
        ([60.0, 0.0, 0.0], 180.0),
        ([60.0, 0.0, 20.0], 90.0),
    ] {
        assert!((at(x) - want).abs() < 1e-6, "{x:?}: {}", at(x));
    }
    assert!(
        run(&p, &settings(Some(20.0)), None)
            .cad_angles
            .corners
            .is_empty()
    );
}
