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
    let m = measure_thickness(p, &[f]).unwrap().remove(0);
    println!("{m:?}");
    m
}

fn pick(p: &Part, faces: &[FaceId]) -> Result<PickedShell, String> {
    let r = pick_shell(p, faces, DisplayUnits::default()).map_err(|e| e.to_string());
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
            cut("Box(1) = {0,0,0, 20,20,20};\nBox(2) = {3,3,3, 14,14,14};"),
            3.0,
            vec![(UP, 20.0), (x, 20.0), ([0.0, -1.0, 0.0], 0.0)],
            vec![(UP, 3.0), ([-1.0, 0.0, 0.0], -17.0)],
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
