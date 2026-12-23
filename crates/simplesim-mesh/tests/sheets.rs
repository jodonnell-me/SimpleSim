//! The thickness of thin solids below picked faces, where more than one sheet comes together
//! (issue #363, review). All reference values are the sizes of the shapes drawn here.
#![allow(clippy::unwrap_used, clippy::expect_used)]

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

fn solid(script: &str) -> Part {
    let bytes = cad_of_script(script, "step").unwrap();
    let bodies = read_bodies("part.step", &bytes).unwrap();
    let mut s = Session::new(Project::new("t"));
    s.apply(Command::AddBodies {
        step: StepFile::new("part.step", bytes),
        bodies: new_bodies(s.project(), "part.step", &bodies, &[0]),
        studies: vec![],
    })
    .unwrap();
    s.project().parts[0].clone()
}

/// The flat faces with this normal and this place along it.
fn flat(p: &Part, normal: [f64; 3], at: f64) -> Vec<FaceId> {
    let n = Vec3::new(normal[0], normal[1], normal[2]);
    let found: Vec<FaceId> = (p.faces.iter())
        .filter(|f| f.normal.is_some_and(|m| m.dot(n) > 0.999))
        .filter(|f| (f.centroid.dot(n) - at).abs() < 1e-6)
        .map(|f| f.id)
        .collect();
    assert!(!found.is_empty(), "{normal:?} {at}: {:#?}", p.faces);
    found
}

const UP: [f64; 3] = [0.0, 0.0, 1.0];

fn thickness(p: &Part, f: FaceId) -> FaceThickness {
    let m = measure_thickness(p, &[f], &run::RunControl::default())
        .unwrap()
        .remove(0);
    println!("{m:?}");
    m
}

fn pick(p: &Part, faces: &[FaceId]) -> Result<PickedShell, String> {
    let r = pick_shell(
        p,
        faces,
        DisplayUnits::default(),
        &run::RunControl::default(),
    )
    .map_err(|e| e.to_string());
    println!("{:?}", r.as_ref().map(|x| (&x.faces, &x.notes)));
    r
}

/// Two boxes joined.
fn union(a: &str, b: &str) -> Part {
    solid(&format!(
        "{a}\n{b}\nBooleanUnion{{ Volume{{1}}; Delete; }}{{ Volume{{2}}; Delete; }}"
    ))
}

#[test]
fn thicker_parts_of_a_sheet_are_never_called_constant() {
    if !gmsh() {
        return;
    }
    let plate = "Box(1) = {0,0,0, 100,100,2};";
    for (what, more, largest) in [
        ("step", "Box(2) = {80,0,-4, 20,100,4};", 6.0),
        ("boss", "Box(2) = {30,30,-10, 45,45,10};", 12.0),
        ("pad", "Box(2) = {40,0,-4, 20,100,4};", 6.0),
        ("round boss", "Cylinder(2) = {50,50,0, 0,0,-8, 12};", 10.0),
        // Between the points of the grid of 16 × 16.
        (
            "small pad",
            "Box(2) = {46.95,46.95,-0.5, 6.1,6.1,0.5};",
            2.5,
        ),
    ] {
        let p = union(plate, more);
        let top = flat(&p, UP, 2.0)[0];
        println!("{what}");
        let SheetThickness::Varies(lo, hi) = thickness(&p, top).found else {
            panic!("{what} is called constant");
        };
        assert!((lo - 2.0).abs() < 1e-9 && (hi - largest).abs() < 1e-9);
        let picked = pick(&p, &[top]).unwrap();
        assert_eq!(picked.faces[0].thickness(), None);
        assert_eq!(picked.notes.len(), 1);
    }
}

#[test]
fn a_small_pocket_in_the_back_is_found_and_a_chamfer_is_none() {
    if !gmsh() {
        return;
    }
    let p = solid(
        "Box(1) = {0,0,0, 100,100,2};
Cylinder(2) = {50,50,-1, 0,0,1.5, 2};
BooleanDifference{ Volume{1}; Delete; }{ Volume{2}; Delete; }",
    );
    let found = thickness(&p, flat(&p, UP, 2.0)[0]).found;
    let SheetThickness::Varies(lo, hi) = found else {
        panic!("{found:?}");
    };
    assert!((lo - 1.5).abs() < 1e-9 && (hi - 2.0).abs() < 1e-9);
    // The lower edges of a plate with a 0.5 × 45° chamfer.
    let p = solid(
        "Point(1) = {0.5,0,0};
Point(2) = {99.5,0,0};
Point(3) = {100,0,0.5};
Point(4) = {100,0,2};
Point(5) = {0,0,2};
Point(6) = {0,0,0.5};
Line(1) = {1,2};
Line(2) = {2,3};
Line(3) = {3,4};
Line(4) = {4,5};
Line(5) = {5,6};
Line(6) = {6,1};
Curve Loop(1) = {1,2,3,4,5,6};
Plane Surface(1) = {1};
Extrude {0,60,0} { Surface{1}; }
Recursive Delete { Surface{1}; }",
    );
    let found = thickness(&p, flat(&p, UP, 2.0)[0]);
    assert!((found.constant().unwrap() - 2.0).abs() < 1e-9);
}

#[test]
fn a_rib_is_told_and_not_when_it_is_picked_too() {
    if !gmsh() {
        return;
    }
    let p = union(
        "Box(1) = {0,0,0, 100,100,2};",
        "Box(2) = {48,0,-30, 3,100,30};",
    );
    let top = flat(&p, UP, 2.0)[0];
    let m = thickness(&p, top);
    assert!((m.constant().unwrap() - 2.0).abs() < 1e-9);
    // The rib covers 3 % and lies between the columns of the grid.
    let side = flat(&p, [1.0, 0.0, 0.0], 51.0)[0];
    let picked = pick(&p, &[top]).unwrap();
    assert_eq!(picked.notes.len(), 1, "{:?}", picked.notes);
    assert!(picked.notes[0].contains("wall or rib stands behind"));
    let both = pick(&p, &[top, side]).unwrap();
    assert!(both.notes.is_empty(), "{:?}", both.notes);
    assert!((both.faces[1].thickness().unwrap() - 3.0).abs() < 1e-9);
}

#[test]
fn boxes_tubes_and_channels_have_the_thickness_of_their_walls() {
    if !gmsh() {
        return;
    }
    let cut = |inner: &str| {
        solid(&format!(
            "{inner}\nBooleanDifference{{ Volume{{1}}; Delete; }}{{ Volume{{2}}; Delete; }}"
        ))
    };
    let x = [1.0, 0.0, 0.0];
    for (what, p, t, outside, inside) in [
        (
            "cube",
            cut("Box(1) = {0,0,0, 24,24,24};\nBox(2) = {3,3,3, 18,18,18};"),
            3.0,
            vec![(UP, 24.0), (x, 24.0), ([0.0, -1.0, 0.0], 0.0)],
            vec![(UP, 3.0), ([-1.0, 0.0, 0.0], -21.0)],
        ),
        (
            "square tube",
            cut("Box(1) = {0,0,0, 20,20,100};\nBox(2) = {3.5,3.5,0, 13,13,100};"),
            3.5,
            vec![(x, 20.0), ([0.0, 1.0, 0.0], 20.0)],
            vec![([-1.0, 0.0, 0.0], -16.5)],
        ),
        (
            "channel",
            cut("Box(1) = {0,0,0, 20,30,100};\nBox(2) = {3,3,0, 14,27,100};"),
            3.0,
            vec![(x, 20.0), ([0.0, -1.0, 0.0], 0.0)],
            vec![([0.0, 1.0, 0.0], 3.0)],
        ),
    ] {
        println!("{what}");
        for (n, at) in outside.iter().chain(&inside) {
            let f = flat(&p, *n, *at)[0];
            let found = thickness(&p, f).constant();
            assert!((found.unwrap() - t).abs() < 1e-9, "{what} {n:?}: {found:?}");
        }
        // All outside faces together leave nothing out.
        let all: Vec<FaceId> = outside.iter().map(|(n, at)| flat(&p, *n, *at)[0]).collect();
        let picked = pick(&p, &all).unwrap();
        println!("{:?}", picked.notes);
    }
}

#[test]
fn a_solid_cube_is_too_thick_and_no_rim() {
    if !gmsh() {
        return;
    }
    let p = solid("Box(1) = {0,0,0, 20,20,20};");
    let e = pick(&p, &[flat(&p, UP, 20.0)[0]]).unwrap_err();
    assert!(e.contains("too thick") && !e.contains("rim"), "{e}");
}

#[test]
fn the_long_narrow_rim_of_a_large_bent_sheet_is_a_rim() {
    if !gmsh() {
        return;
    }
    let p = union(
        "Box(1) = {0,0,0, 500,500,2};",
        "Box(2) = {0,0,0, 2,500,500};",
    );
    let rim = flat(&p, [0.0, -1.0, 0.0], 0.0)[0];
    assert_eq!(thickness(&p, rim).found, SheetThickness::Rim);
}

const L: &str = "Box(1) = {0,0,0, 60,40,2};
Box(2) = {0,0,0, 2,40,50};
BooleanUnion{ Volume{1}; Delete; }{ Volume{2}; Delete; }";

#[test]
fn the_two_arms_of_a_bracket_must_be_picked_on_one_side() {
    if !gmsh() {
        return;
    }
    let p = solid(L);
    let down = [0.0, 0.0, -1.0];
    let left = [-1.0, 0.0, 0.0];
    let right = [1.0, 0.0, 0.0];
    let (under, on_top) = (flat(&p, down, 0.0)[0], flat(&p, UP, 2.0)[0]);
    let (outer, inner) = (flat(&p, left, 0.0)[0], flat(&p, right, 2.0)[0]);
    assert!(pick(&p, &[under, outer]).unwrap().notes.is_empty());
    assert!(pick(&p, &[on_top, inner]).unwrap().notes.is_empty());
    for (a, b, instead) in [(under, inner, outer), (on_top, outer, inner)] {
        let e = pick(&p, &[a, b]).unwrap_err();
        let wanted = format!("Pick face {} instead of face {}", instead.0, b.0);
        assert!(e.contains("different sides") && e.contains(&wanted), "{e}");
    }
    // A plate with a wall in the middle: its back and a side of the wall belong together.
    let tee = union("Box(1) = {0,0,0, 60,40,2};", "Box(2) = {30,0,0, 2,40,50};");
    let both = [flat(&tee, down, 0.0)[0], flat(&tee, right, 32.0)[0]];
    assert!(pick(&tee, &both).unwrap().notes.is_empty());
}

/// A plate with many copies of a box joined to it.
fn many(plate: &str, boxes: &[[f64; 6]], cut: bool) -> Part {
    let mut script = format!("Box(1) = {{{plate}}};\n");
    for (i, b) in boxes.iter().enumerate() {
        let list: Vec<String> = b.iter().map(|x| format!("{x}")).collect();
        script += &format!("Box({}) = {{{}}};\n", i + 2, list.join(","));
    }
    let last = boxes.len() + 1;
    let what = if cut { "Difference" } else { "Union" };
    script += &format!("Boolean{what}{{ Volume{{1}}; Delete; }}{{ Volume{{2:{last}}}; Delete; }}");
    solid(&script)
}

/// The words when walls or ribs cover most of a face, with the two values.
fn covered(p: &Part, f: FaceId, lo: f64, hi: f64) {
    let m = thickness(p, f);
    let SheetThickness::Varies(a, b) = m.found else {
        panic!("{m:?}");
    };
    assert!((a - lo).abs() < 1e-9 && (b - hi).abs() < 1e-9, "{m:?}");
    let picked = pick(p, &[f]).unwrap();
    assert_eq!(picked.faces[0].thickness(), None);
    assert!(
        picked.notes[0].contains("cover most of face"),
        "{:?}",
        picked.notes
    );
}

#[test]
fn faces_covered_by_ribs_or_walls_get_no_number() {
    if !gmsh() {
        return;
    }
    // Eight grooves, 2 wide and 6 deep, in a plate of 10.
    let grooves: Vec<[f64; 6]> = (0..8)
        .map(|i| [10.0 + 11.0 * f64::from(i), 0.0, 0.0, 2.0, 100.0, 6.0])
        .collect();
    let p = many("0,0,0, 100,100,10", &grooves, true);
    covered(&p, flat(&p, UP, 10.0)[0], 4.0, 10.0);
    // Ribs 5 wide with gaps of 1 on a plate of 2.
    let ribs: Vec<[f64; 6]> = (0..10)
        .map(|i| [1.0 + 6.0 * f64::from(i), 0.0, -10.0, 5.0, 60.0, 10.0])
        .collect();
    let p = many("0,0,0, 61,60,2", &ribs, false);
    covered(&p, flat(&p, UP, 2.0)[0], 2.0, 12.0);
    // Ribs 3 wide with gaps of 2.5 cover only 48 %, but the gaps are narrower than the ribs.
    let ribs: Vec<[f64; 6]> = (0..8)
        .map(|i| [6.0 + 5.5 * f64::from(i), 0.0, -10.0, 3.0, 60.0, 10.0])
        .collect();
    let p = many("0,0,0, 50,60,2", &ribs, false);
    covered(&p, flat(&p, UP, 2.0)[0], 2.0, 12.0);
    // A tube of 20 with walls of 9.2, and a cube of 20 with walls of 3: 51 % are side walls.
    let tube = many(
        "0,0,0, 20,20,100",
        &[[9.2, 9.2, 0.0, 1.6, 1.6, 100.0]],
        true,
    );
    covered(&tube, flat(&tube, [1.0, 0.0, 0.0], 20.0)[0], 9.2, 20.0);
    let cube = many(
        "0,0,0, 20,20,20",
        &[[3.0, 3.0, 3.0, 14.0, 14.0, 14.0]],
        true,
    );
    covered(&cube, flat(&cube, UP, 20.0)[0], 3.0, 20.0);
}

#[test]
fn the_share_that_is_left_out_is_an_area() {
    if !gmsh() {
        return;
    }
    // A pad of 5.9, a cross of two ribs of 4, and one of 1.
    for (what, boxes, share) in [
        (
            "pad",
            vec![[20.0, 20.0, -5.0, 24.3, 5.9, 5.0]],
            24.3 * 5.9 / 1e4,
        ),
        (
            "cross",
            vec![
                [48.0, 0.0, -10.0, 4.0, 100.0, 10.0],
                [0.0, 48.0, -10.0, 100.0, 4.0, 10.0],
            ],
            (800.0 - 16.0) / 1e4,
        ),
        ("thin rib", vec![[50.2, 0.0, -10.0, 1.0, 100.0, 10.0]], 0.01),
    ] {
        let p = many("0,0,0, 100,100,2", &boxes, false);
        let m = thickness(&p, flat(&p, UP, 2.0)[0]);
        assert!((m.constant().unwrap() - 2.0).abs() < 1e-9);
        let found: f64 = m.extra.iter().map(|w| w.share).sum();
        println!("{what}: {found:.4} of {share:.4}");
        assert!((found - share).abs() < 0.004);
        assert!((m.share + found - 1.0).abs() < 1e-9);
    }
}

#[test]
fn a_waffle_of_ribs_and_countersunk_holes_have_a_thickness() {
    if !gmsh() {
        return;
    }
    // Ribs twice as wide as the plate is thick, 20 apart: they cover 36 %.
    let mut ribs = Vec::new();
    for i in 0..5 {
        let at = 8.0 + 20.0 * f64::from(i);
        ribs.push([at, 0.0, -8.0, 4.0, 100.0, 8.0]);
        ribs.push([0.0, at, -8.0, 100.0, 4.0, 8.0]);
    }
    let p = many("0,0,0, 100,100,2", &ribs, false);
    let m = thickness(&p, flat(&p, UP, 2.0)[0]);
    assert!((m.constant().unwrap() - 2.0).abs() < 1e-9);
    assert!((m.covered - 0.36).abs() < 0.01, "{}", m.covered);

    // The same nearer together, 45 % covered, at other places.
    let mut ribs = Vec::new();
    for i in 0..9 {
        let at = 5.0 + 16.0 * f64::from(i);
        ribs.push([at, 0.0, -8.0, 4.0, 144.0, 8.0]);
        ribs.push([0.0, at, -8.0, 144.0, 4.0, 8.0]);
    }
    let p = many("0,0,0, 144,144,2", &ribs, false);
    let m = thickness(&p, flat(&p, UP, 2.0)[0]);
    assert!((m.constant().unwrap() - 2.0).abs() < 1e-9);

    // Four holes of 4 with a countersink of 90° up to 7.4 on the back: 1.7 deep.
    let mut script = "Box(1) = {0,0,0, 80,60,2};\n".to_string();
    for (i, (x, y)) in [(15, 15), (65, 15), (15, 45), (65, 45)].iter().enumerate() {
        script += &format!(
            "Cylinder({}) = {{{x},{y},-1, 0,0,4, 2}};\nCone({}) = {{{x},{y},0, 0,0,1.7, 3.7, 2}};\n",
            2 + 2 * i,
            3 + 2 * i
        );
    }
    script += "BooleanDifference{ Volume{1}; Delete; }{ Volume{2:9}; Delete; }";
    let p = solid(&script);
    let top = flat(&p, UP, 2.0)[0];
    let m = thickness(&p, top);
    assert!((m.constant().unwrap() - 2.0).abs() < 1e-9);
    let pi = std::f64::consts::PI;
    let share = 4.0 * pi * (3.7 * 3.7 - 4.0) / (4800.0 - 16.0 * pi);
    assert!((m.thinner - share).abs() < 0.003, "{} {share}", m.thinner);
    let picked = pick(&p, &[top]).unwrap();
    assert!(
        picked.notes[0].contains("countersink"),
        "{:?}",
        picked.notes
    );

    // A flat counterbore is a thinner place and no countersink.
    let p = solid(
        "Box(1) = {0,0,0, 80,60,2};
Cylinder(2) = {40,30,-1, 0,0,4, 2};
Cylinder(3) = {40,30,-1, 0,0,2, 4};
BooleanDifference{ Volume{1}; Delete; }{ Volume{2,3}; Delete; }",
    );
    let m = thickness(&p, flat(&p, UP, 2.0)[0]);
    assert!(matches!(m.found, SheetThickness::Varies(a, b) if a < 1.001 && b > 1.999));
}

#[test]
fn many_details_take_seconds_and_cancel_works() {
    if !gmsh() {
        return;
    }
    let grid = |n: i32, step: f64, first: f64| {
        (0..n).flat_map(move |i| {
            (0..n).map(move |j| (first + step * f64::from(i), first + step * f64::from(j)))
        })
    };
    let bosses: Vec<[f64; 6]> = grid(6, 10.0, 3.0)
        .map(|(x, y)| [x, y, -6.0, 4.0, 4.0, 6.0])
        .collect();
    let bosses = many("0,0,0, 60,60,2", &bosses, false);
    let mut ribs = Vec::new();
    for i in 0..6 {
        let at = 7.0 + 16.0 * f64::from(i);
        ribs.push([at, 0.0, -8.0, 3.0, 96.0, 8.0]);
        ribs.push([0.0, at, -8.0, 96.0, 3.0, 8.0]);
    }
    let waffle = many("0,0,0, 96,96,2", &ribs, false);
    for (what, p) in [("bosses", &bosses), ("waffle", &waffle)] {
        let top = flat(p, UP, 2.0)[0];
        let start = std::time::Instant::now();
        let m = thickness(p, top);
        println!("{what}: {} faces in {:?}", p.faces.len(), start.elapsed());
        assert!((m.constant().unwrap() - 2.0).abs() < 1e-9);
        // With 100 bosses or 12 × 12 ribs it took minutes before; the limit is wide for slow computers.
        assert!(start.elapsed().as_secs() < 20);
        let control = run::RunControl::default();
        control.cancel();
        assert_eq!(
            measure_thickness(p, &[top], &control),
            Err(MeshError::Cancelled)
        );
        let units = DisplayUnits::default();
        assert_eq!(
            pick_shell(p, &[top], units, &control),
            Err(MeshError::Cancelled)
        );
    }
}

#[test]
fn two_arms_without_their_bend_are_told() {
    if !gmsh() {
        return;
    }
    let p = solid(
        "Point(1) = {60,0,0};
Point(2) = {0,0,0};
Point(3) = {0,0,5};
Point(4) = {-5,0,5};
Point(5) = {-5,0,55};
Point(6) = {-3,0,55};
Point(7) = {-3,0,5};
Point(8) = {0,0,2};
Point(9) = {60,0,2};
Line(1) = {1,2};
Circle(2) = {2,3,4};
Line(3) = {4,5};
Line(4) = {5,6};
Line(5) = {6,7};
Circle(6) = {7,3,8};
Line(7) = {8,9};
Line(8) = {9,1};
Curve Loop(1) = {1,2,3,4,5,6,7,8};
Plane Surface(1) = {1};
Extrude {0,40,0} { Surface{1}; }
Recursive Delete { Surface{1}; }",
    );
    let under = flat(&p, [0.0, 0.0, -1.0], 0.0)[0];
    let outer = flat(&p, [-1.0, 0.0, 0.0], 5.0)[0];
    let bend = (p.faces.iter())
        .find(|f| f.radius.is_some_and(|r| (r - 5.0).abs() < 1e-9))
        .unwrap()
        .id;
    let picked = pick(&p, &[under, outer]).unwrap();
    assert_eq!(picked.notes.len(), 1);
    assert!(picked.notes[0].contains(&format!("pick face {} too", bend.0)));
    assert!(pick(&p, &[under, bend, outer]).unwrap().notes.is_empty());
}
