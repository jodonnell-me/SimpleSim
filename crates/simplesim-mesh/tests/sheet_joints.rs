//! Where sheets and beams touch (0.9.6, issue #366). Every expected length, area and distance
//! follows from the sizes of the shapes. Needs Gmsh; skipped without it unless
//! `SIMPLESIM_REQUIRE_GMSH=1`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use simplesim_core::cross_section::SectionShape;
use simplesim_core::shell::SurfacePosition;
use simplesim_core::*;
use simplesim_mesh::testing::cad_of_script;
use simplesim_mesh::{apply_with_joints, is_available, new_bodies, pick_shell, read_cad};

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

struct Shop {
    s: Session,
    study: StudyId,
}

type P = [f64; 3];

impl Shop {
    fn new() -> Self {
        let mut s = Session::new(Project::new("t"));
        let new = Command::NewStudy {
            name: "Static".into(),
            dimension: Dimension::Solid3d,
            part: None,
            section: None,
        };
        let study = StudyId(s.apply(new).unwrap().created[0]);
        Self { s, study }
    }

    fn ok(&mut self, c: Command) -> Vec<u64> {
        let (out, problems) = apply_with_joints(&mut self.s, vec![c]).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        assert!(self.s.project().validate().is_empty());
        out.into_iter().flat_map(|o| o.created).collect()
    }

    fn part(&mut self, c: Command) -> PartId {
        let created = self.ok(c);
        let p = self.s.project();
        let is = |id: &u64| p.part(PartId(*id)).is_some();
        PartId(created.into_iter().find(is).unwrap())
    }

    fn solid(&mut self, name: &str, script: &str) -> PartId {
        let file = format!("{name}.step");
        let bytes = cad_of_script(script, "step").unwrap();
        let cad = read_cad(&file, &bytes).unwrap();
        assert_eq!(cad.bodies.len(), 1);
        let bodies = new_bodies(self.s.project(), &file, &cad.bodies, &[cad.bodies[0].index]);
        self.part(Command::AddBodies {
            step: StepFile::new(file, bytes),
            bodies,
            studies: vec![self.study],
        })
    }

    /// Surfaces as a shell; the CAD face is the middle.
    fn surface(&mut self, name: &str, script: &str, thickness: f64) -> PartId {
        let file = format!("{name}.step");
        let bytes = cad_of_script(script, "step").unwrap();
        let cad = read_cad(&file, &bytes).unwrap();
        let step = StepFile::new(file, bytes);
        let part = self.part(cad.surfaces.unwrap().add_part(name, step, vec![self.study]));
        self.sheet(part, |f| f.typed = Some(thickness));
        part
    }

    fn sheet(&mut self, part: PartId, change: impl Fn(&mut ShellFace)) {
        let mut shell = self.get(part).shell.clone().unwrap();
        shell.faces.iter_mut().for_each(change);
        self.ok(Command::SetPartShell {
            part,
            faces: shell.faces,
            edges: shell.edges,
        });
    }

    fn get(&self, part: PartId) -> &Part {
        self.s.project().part(part).unwrap()
    }

    /// The flat face with this outward normal and a point on it.
    fn face(&self, part: PartId, normal: P, at: P) -> FaceId {
        let dot = |a: P, b: P| (0..3).map(|k| a[k] * b[k]).sum::<f64>();
        let faces = self.get(part).faces.iter();
        let mut on: Vec<_> = faces
            .filter(|f| {
                let c = f.centroid.to_array();
                f.normal.is_some_and(|n| dot(n.to_array(), normal) > 0.999)
                    && (dot(c, normal) - dot(at, normal)).abs() < 1e-6
            })
            .collect();
        let far = |f: &&Face| {
            let c = f.centroid.to_array();
            (0..3).map(|k| (c[k] - at[k]).powi(2)).sum::<f64>()
        };
        on.sort_by(|a, b| far(a).total_cmp(&far(b)));
        on.first().unwrap().id
    }

    /// Makes a shell of faces of a thin solid.
    fn picked(&mut self, part: PartId, faces: &[FaceId]) {
        let picked = pick_shell(
            self.get(part),
            faces,
            DisplayUnits::default(),
            &simplesim_core::run::RunControl::default(),
        )
        .unwrap();
        self.ok(Command::SetPartShell {
            part,
            faces: picked.faces,
            edges: picked.edges,
        });
    }

    /// The same for faces on different sides of the sheet, which the picker does not take.
    fn picked_on_both_sides(&mut self, part: PartId, faces: &[(FaceId, f64)]) {
        let faces = faces.iter().map(|(f, t)| {
            let mut f = ShellFace::new(*f);
            f.measured = Some(*t);
            f
        });
        self.ok(Command::SetPartShell {
            part,
            faces: faces.collect(),
            edges: Vec::new(),
        });
    }

    fn joints(&self) -> Vec<Joint> {
        self.s
            .project()
            .study(self.study)
            .unwrap()
            .assembly
            .joints
            .clone()
    }

    fn section(&mut self, shape: SectionShape) -> CrossSectionId {
        let name = "Section".into();
        CrossSectionId(self.ok(Command::AddCrossSection { name, shape })[0])
    }

    fn frame(&mut self, points: &[P], beams: &[(u32, u32)], section: CrossSectionId) -> FrameId {
        let points = points.iter().zip(1..).map(|(p, id)| BeamPoint {
            id: BeamPointId(id),
            position: Vec3::new(p[0], p[1], p[2]),
        });
        let beams = beams.iter().zip(1..).map(|((a, b), id)| Beam {
            id: BeamId(id),
            a: BeamPointId(*a),
            b: BeamPointId(*b),
            section: Some(section),
            direction: None,
            hinge_a: false,
            hinge_b: false,
            line: None,
        });
        FrameId(
            self.ok(Command::AddFrame {
                name: "Frame".into(),
                points: points.collect(),
                beams: beams.collect(),
                source: None,
                studies: vec![self.study],
            })[0],
        )
    }
}

fn kind(t: &Target) -> (&'static str, usize) {
    match t {
        Target::Faces { faces, .. } => ("faces", faces.len()),
        Target::PartEdges { edges, .. } => ("edges", edges.len()),
        Target::Beams { beams, .. } => ("beams", beams.len()),
        Target::BeamPoints { points, .. } => ("points", points.len()),
        _ => ("?", 0),
    }
}

/// One joint: its sides, its length (above zero) or area (below), the distance.
#[track_caller]
fn is(
    j: &Joint,
    a: (&str, usize),
    b: (&str, usize),
    length: Option<f64>,
    area: f64,
    distance: f64,
) {
    let f = j.facts.expect("measured");
    println!("{}: {:?} {:?} {f:?}", j.name, kind(&j.a), kind(&j.b));
    assert_eq!((kind(&j.a), kind(&j.b)), (a, b));
    match length {
        Some(l) => {
            let got = f.length.expect("a length");
            assert!((got - l).abs() <= 0.03 * l, "length {got}, not {l}");
            assert_eq!(f.area, 0.0);
        }
        None => {
            assert_eq!(f.length, None);
            assert!(
                (f.area - area).abs() <= 0.03 * area,
                "area {}, not {area}",
                f.area
            );
        }
    }
    let got = f.distance.expect("a distance");
    assert!(
        (got - distance).abs() < 1e-3,
        "distance {got}, not {distance}"
    );
    assert!(f.gap < 3e-3);
}

/// A wall (3 thick) that stands on the middle of a plate (5 thick), in every way that a user can
/// have it: two thin solids, one solid, two surface files, one surface file.
#[test]
fn a_wall_on_a_plate() {
    if !gmsh() {
        return;
    }
    let plate = "Box(1) = {-50,0,-5, 100,80,5};";
    let wall = "Box(1) = {-1.5,0,0, 3,80,40};";
    let far = (2.5_f64, 1.5_f64); // half the plate, half the wall
    // Two solids, for every pick of sides: the distance is always half the plate.
    for (up, right) in [(true, true), (true, false), (false, true), (false, false)] {
        let mut w = Shop::new();
        let p = w.solid("Plate", plate);
        let q = w.solid("Wall", wall);
        assert_eq!(w.joints().len(), 1, "two solids");
        let f = w.face(
            p,
            [0.0, 0.0, if up { 1.0 } else { -1.0 }],
            [0.0, 40.0, if up { 0.0 } else { -5.0 }],
        );
        w.picked(p, &[f]);
        // The solid wall stands on the face of the plate.
        let j = w.joints();
        assert_eq!(j.len(), 1);
        is(&j[0], ("faces", 1), ("faces", 1), None, 240.0, far.0);
        let s = if right { 1.0 } else { -1.0 };
        let f = w.face(q, [s, 0.0, 0.0], [1.5 * s, 40.0, 20.0]);
        w.picked(q, &[f]);
        let j = w.joints();
        assert_eq!(j.len(), 1);
        is(&j[0], ("edges", 1), ("faces", 1), Some(80.0), 0.0, far.0);
    }
    // One solid. The bottom of the plate and one side of the wall share no edge.
    let mut w = Shop::new();
    let whole = "Box(1) = {-50,0,-5, 100,80,5};
Box(2) = {-1.5,0,0, 3,80,40};
BooleanUnion{ Volume{1}; Delete; }{ Volume{2}; Delete; }";
    let p = w.solid("Tee", whole);
    let bottom = w.face(p, [0.0, 0.0, -1.0], [0.0, 40.0, -5.0]);
    let side = w.face(p, [1.0, 0.0, 0.0], [1.5, 40.0, 20.0]);
    w.picked(p, &[bottom, side]);
    let j = w.joints();
    assert_eq!(j.len(), 1);
    is(&j[0], ("edges", 1), ("faces", 1), Some(80.0), 0.0, far.0);
    // The upper sides instead: the wall is joined to one half by its mesh, and the other half goes
    // on below the wall into the first.
    let left = w.face(p, [0.0, 0.0, 1.0], [-25.0, 40.0, 0.0]);
    let right = w.face(p, [0.0, 0.0, 1.0], [25.0, 40.0, 0.0]);
    w.picked_on_both_sides(p, &[(left, 5.0), (right, 5.0), (side, 3.0)]);
    let j = w.joints();
    assert_eq!(j.len(), 1);
    is(&j[0], ("edges", 1), ("faces", 1), Some(80.0), 0.0, 3.0);
    // Surfaces, drawn with their true sizes and with the wall going down to the middle.
    for (start, distance) in [(2.5, 2.5), (0.0, 0.0)] {
        let plate = "Rectangle(1) = {-50,0,0, 100,80};";
        let wall = format!("Point(1) = {{0,0,{start}}}; Point(2) = {{0,80,{start}}}; Point(3) = {{0,80,40}}; Point(4) = {{0,0,40}};
Line(1) = {{1,2}}; Line(2) = {{2,3}}; Line(3) = {{3,4}}; Line(4) = {{4,1}};
Curve Loop(1) = {{1,2,3,4}}; Plane Surface(7) = {{1}};");
        let mut w = Shop::new();
        w.surface("Plate", plate, 5.0);
        w.surface("Wall", &wall, 3.0);
        let j = w.joints();
        assert_eq!(j.len(), 1);
        is(&j[0], ("edges", 1), ("faces", 1), Some(80.0), 0.0, distance);
        // Both in one file: the wall stands in the middle of the other surface.
        let mut w = Shop::new();
        let both = format!("{wall}\n{}", plate.replace("(1)", "(20)"));
        let one = w.surface("Both", &both, 5.0);
        let j = w.joints();
        assert_eq!(j.len(), 1, "start {start}: {j:?}");
        is(&j[0], ("edges", 1), ("faces", 1), Some(80.0), 0.0, distance);
        assert_eq!(j[0].parts(), Some((one, one)));
    }
}

/// Corners and butt joints.
#[test]
fn sheets_that_meet_at_their_ends() {
    if !gmsh() {
        return;
    }
    let flat =
        |p: P, a: f64, b: f64| format!("Rectangle(1) = {{{},{},{}, {a},{b}}};", p[0], p[1], p[2]);
    // Butt joint: 60 of the 80 touch, and the sheets have different thickness.
    let mut w = Shop::new();
    w.surface("A", &flat([0.0, 0.0, 0.0], 50.0, 80.0), 4.0);
    w.surface("B", &flat([50.0, 20.0, 1.0], 50.0, 90.0), 2.0);
    let j = w.joints();
    assert_eq!(j.len(), 1);
    is(&j[0], ("edges", 1), ("edges", 1), Some(60.0), 0.0, 1.0);
    // Two boards as solids, the end of one on the side of the other, flush at the bottom.
    let mut w = Shop::new();
    let a = w.solid("A", "Box(1) = {0,0,0, 60,80,4};");
    let b = w.solid("B", "Box(1) = {-6,0,0, 6,80,50};");
    let f = w.face(a, [0.0, 0.0, 1.0], [30.0, 40.0, 4.0]);
    w.picked(a, &[f]);
    let f = w.face(b, [-1.0, 0.0, 0.0], [-6.0, 40.0, 25.0]);
    w.picked(b, &[f]);
    let j = w.joints();
    assert_eq!(j.len(), 1);
    is(&j[0], ("edges", 1), ("faces", 1), Some(80.0), 0.0, 3.0);
    // The same moved down by 4: they touch along a line only.
    w.ok(Command::SetPartPlacement {
        part: a,
        placement: Some(Placement {
            offset: Vec3::new(0.0, 0.0, -4.0),
            angles_deg: [0.0; 3],
        }),
    });
    assert!(w.joints().is_empty());
    // One bent solid with picks on different sides of the sheet.
    let mut w = Shop::new();
    let ell = "Box(1) = {0,0,0, 60,80,4};
Box(2) = {0,0,0, 6,80,50};
BooleanUnion{ Volume{1}; Delete; }{ Volume{2}; Delete; }";
    let p = w.solid("Ell", ell);
    let bottom = w.face(p, [0.0, 0.0, -1.0], [30.0, 40.0, 0.0]);
    let inside = w.face(p, [1.0, 0.0, 0.0], [6.0, 40.0, 27.0]);
    w.picked_on_both_sides(p, &[(bottom, 4.0), (inside, 6.0)]);
    let j = w.joints();
    assert_eq!(j.len(), 1);
    is(&j[0], ("edges", 1), ("faces", 1), Some(80.0), 0.0, 2.0);
    // Mitred at 45°, as two solids; the picks are the outer sides.
    let mut w = Shop::new();
    let a = w.solid(
        "A",
        "Point(1) = {0,0,0}; Point(2) = {60,0,0}; Point(3) = {60,0,4}; Point(4) = {4,0,4};
Line(1) = {1,2}; Line(2) = {2,3}; Line(3) = {3,4}; Line(4) = {4,1};
Curve Loop(1) = {1,2,3,4}; Plane Surface(1) = {1};
Extrude {0,80,0} { Surface{1}; }",
    );
    let b = w.solid(
        "B",
        "Point(1) = {0,0,0}; Point(2) = {0,0,60}; Point(3) = {4,0,60}; Point(4) = {4,0,4};
Line(1) = {1,2}; Line(2) = {2,3}; Line(3) = {3,4}; Line(4) = {4,1};
Curve Loop(1) = {1,2,3,4}; Plane Surface(1) = {1};
Extrude {0,80,0} { Surface{1}; }",
    );
    for (part, n, at) in [
        (a, [0.0, 0.0, -1.0], [30.0, 40.0, 0.0]),
        (b, [-1.0, 0.0, 0.0], [0.0, 40.0, 30.0]),
    ] {
        let f = w.face(part, n, at);
        // The slanted end makes the thickness uneven, so it is typed.
        w.picked_on_both_sides(part, &[(f, 4.0)]);
    }
    let j = w.joints();
    assert_eq!(j.len(), 1);
    assert_eq!(
        j[0].facts
            .unwrap()
            .length
            .map(|l| (l / 80.0 * 20.0).round()),
        Some(20.0)
    );
}

/// Sheets on top of each other, and on a solid; curved ones.
#[test]
fn sheets_that_lie_on_each_other() {
    if !gmsh() {
        return;
    }
    // A lap of 20 × 80, drawn as the middles of a 4 and a 2 mm sheet.
    let mut w = Shop::new();
    w.surface("A", "Rectangle(1) = {0,0,0, 100,80};", 4.0);
    let b = w.surface("B", "Rectangle(1) = {80,0,3, 300,80};", 2.0);
    let j = w.joints();
    assert_eq!(j.len(), 1);
    is(&j[0], ("faces", 1), ("faces", 1), None, 1600.0, 3.0);
    // Thinner: they do not touch any more. As the bottom of the sheet: a gap of 1.
    w.sheet(b, |f| f.typed = Some(1.5));
    assert!(w.joints().is_empty());
    w.sheet(b, |f| f.typed = Some(2.0));
    let (study, limit) = (w.study, Some(1.1));
    w.sheet(b, |f| f.position = Some(SurfacePosition::Bottom));
    assert!(w.joints().is_empty());
    w.ok(Command::SetGapLimit {
        study,
        gap_limit: limit,
    });
    let f = w.joints()[0].facts.unwrap();
    assert!((f.gap - 1.0).abs() < 1e-3 && (f.distance.unwrap() - 4.0).abs() < 1e-3);
    // A hem: one connected sheet folded back onto itself.
    let mut w = Shop::new();
    let hem = "Rectangle(1) = {0,0,0, 100,50};
Rectangle(2) = {60,0,2, 40,50};
Circle(20) = {100,0,1, 1, -Pi/2, Pi/2};
Rotate { {1,0,0}, {100,0,1}, Pi/2 } { Curve{20}; }
Extrude {0,50,0} { Curve{20}; }
Coherence;";
    let one = w.surface("Hem", hem, 1.998);
    let j = w.joints();
    assert_eq!(j.len(), 1, "{j:?}");
    is(&j[0], ("faces", 1), ("faces", 1), None, 2000.0, 2.0);
    assert_eq!(j[0].parts(), Some((one, one)));
    // A sheet on a block, and the block under a corner of it.
    let mut w = Shop::new();
    w.solid("Block", "Box(1) = {-10,-10,-30, 60,60,30};");
    let s = w.surface("Sheet", "Rectangle(1) = {0,0,1.5, 100,90};", 3.0);
    let j = w.joints();
    assert_eq!(j.len(), 1);
    is(&j[0], ("faces", 1), ("faces", 1), None, 2500.0, 1.5);
    // Drawn on the face of the block instead.
    w.ok(Command::SetPartPlacement {
        part: s,
        placement: Some(Placement {
            offset: Vec3::new(0.0, 0.0, -1.5),
            angles_deg: [0.0; 3],
        }),
    });
    is(
        &w.joints()[0],
        ("faces", 1),
        ("faces", 1),
        None,
        2500.0,
        0.0,
    );
    // A sleeve (3 thick) round a tube (2 thick): 40 of its 60 are on the tube.
    let mut w = Shop::new();
    let tube = |r: f64, z: f64, l: f64| {
        format!("Circle(1) = {{0,0,{z}, {r}, 0, 2*Pi}};\nExtrude {{0,0,{l}}} {{ Curve{{1}}; }}")
    };
    w.surface("Tube", &tube(100.0, 0.0, 200.0), 2.0);
    w.surface("Sleeve", &tube(102.5, 160.0, 60.0), 3.0);
    let j = w.joints();
    assert_eq!(j.len(), 1);
    let area = 2.0 * std::f64::consts::PI * 102.5 * 40.0;
    is(&j[0], ("faces", 1), ("faces", 1), None, area, 2.5);
}

/// The end of a sheet on a solid; a round tube on a plate.
#[test]
fn edges_on_solids_and_round_edges() {
    if !gmsh() {
        return;
    }
    let mut w = Shop::new();
    w.solid("Block", "Box(1) = {-50,-20,-40, 100,120,40};");
    let s = w.solid("Sheet", "Box(1) = {0,0,0, 4,80,60};");
    let f = w.face(s, [1.0, 0.0, 0.0], [4.0, 40.0, 30.0]);
    w.picked(s, &[f]);
    let j = w.joints();
    assert_eq!(j.len(), 1);
    is(&j[0], ("edges", 1), ("faces", 1), Some(80.0), 0.0, 0.0);
    let mut w = Shop::new();
    w.surface("Plate", "Rectangle(1) = {-100,-100,0, 200,200};", 6.0);
    let tube = "Circle(1) = {0,0,3, 40, 0, 2*Pi};\nExtrude {0,0,90} { Curve{1}; }";
    w.surface("Tube", tube, 2.0);
    let j = w.joints();
    assert_eq!(j.len(), 1);
    let round = 2.0 * std::f64::consts::PI * 40.0;
    is(&j[0], ("edges", 1), ("faces", 1), Some(round), 0.0, 3.0);
}

/// A box of four plates as one solid, with the outer sides picked, is one mesh; as four parts it has
/// four seams.
#[test]
fn a_box_of_four_plates() {
    if !gmsh() {
        return;
    }
    let mut w = Shop::new();
    let plates = [
        (
            "Bottom",
            "Box(1) = {0,0,0, 100,300,4};",
            [0.0, 0.0, -1.0],
            [50.0, 150.0, 0.0],
        ),
        (
            "Top",
            "Box(1) = {0,0,56, 100,300,4};",
            [0.0, 0.0, 1.0],
            [50.0, 150.0, 60.0],
        ),
        (
            "Left",
            "Box(1) = {0,0,4, 3,300,52};",
            [-1.0, 0.0, 0.0],
            [0.0, 150.0, 30.0],
        ),
        (
            "Right",
            "Box(1) = {97,0,4, 3,300,52};",
            [1.0, 0.0, 0.0],
            [100.0, 150.0, 30.0],
        ),
    ];
    for (name, script, n, at) in plates {
        let p = w.solid(name, script);
        let f = w.face(p, n, at);
        w.picked(p, &[f]);
    }
    let j = w.joints();
    assert_eq!(j.len(), 4);
    for j in &j {
        is(j, ("edges", 1), ("faces", 1), Some(300.0), 0.0, 2.0);
    }
}

/// A flat sheet with four corners.
fn sheet(corners: [P; 4]) -> String {
    let mut s = String::new();
    for (i, p) in corners.iter().enumerate() {
        s += &format!("Point({}) = {{{},{},{}}};\n", i + 1, p[0], p[1], p[2]);
    }
    s + "Line(1) = {1,2}; Line(2) = {2,3}; Line(3) = {3,4}; Line(4) = {4,1};
Curve Loop(1) = {1:4}; Plane Surface(1) = {1};"
}

/// An edge that goes through another sheet touches it over the thickness of that only. It is no joint beside the
/// real one, but short edges that lie on a sheet are.
#[test]
fn edges_that_cross_and_short_edges() {
    if !gmsh() {
        return;
    }
    // A wall on a plate, from its middle or its side, whose ends are flush with those of the plate.
    let plates = [
        "Rectangle(1) = {-100,0,0, 200,600};",
        "Rectangle(1) = {-100,0,0, 200,200}; Rectangle(2) = {-100,200,0, 200,200}; Rectangle(3) = {-100,400,0, 200,200};
BooleanFragments{ Surface{:}; Delete; }{}",
    ];
    for (plate, faces) in plates.into_iter().zip([1, 3]) {
        for from in [0.0, 2.5] {
            for high in [100.0, 12.0] {
                let mut w = Shop::new();
                w.surface("Plate", plate, 5.0);
                let wall = sheet([
                    [0.0, 0.0, from],
                    [0.0, 600.0, from],
                    [0.0, 600.0, high],
                    [0.0, 0.0, high],
                ]);
                w.surface("Wall", &wall, 5.0);
                let j = w.joints();
                assert_eq!(j.len(), 1, "{j:?}");
                is(
                    &j[0],
                    ("edges", 1),
                    ("faces", faces),
                    Some(600.0),
                    0.0,
                    from,
                );
            }
        }
    }
    // On a block it is on the top only, not on the ends.
    let mut w = Shop::new();
    w.solid("Block", "Box(1) = {-50,0,-40, 100,80,40};");
    let wall = sheet([
        [0.0, 0.0, 0.0],
        [0.0, 80.0, 0.0],
        [0.0, 80.0, 60.0],
        [0.0, 0.0, 60.0],
    ]);
    w.surface("Wall", &wall, 5.0);
    let j = w.joints();
    assert_eq!(j.len(), 1, "{j:?}");
    is(&j[0], ("edges", 1), ("faces", 1), Some(80.0), 0.0, 0.0);
    // A wall that is drawn from the middle of a solid plate is joined to the side that it comes out of.
    let mut w = Shop::new();
    let plate = w.solid("Plate", "Box(1) = {-50,0,-2.5, 100,80,5};");
    w.surface("Wall", &wall, 5.0);
    let j = w.joints();
    assert_eq!(j.len(), 1, "{j:?}");
    is(&j[0], ("edges", 1), ("faces", 1), Some(80.0), 0.0, 2.5);
    let top = w.face(plate, [0.0, 0.0, 1.0], [0.0, 40.0, 2.5]);
    assert!(matches!(&j[0].b, Target::Faces { faces, .. } if faces == &[top]));
    // Drawn through a block to its far side, with ends inside it or flush with it: also to the side it comes out of, once.
    for (from, to) in [(10.0, 70.0), (0.0, 80.0)] {
        for deep in [3.0, 40.0] {
            let mut w = Shop::new();
            let block = w.solid(
                "Block",
                &format!("Box(1) = {{-50,0,{}, 100,80,{deep}}};", -deep),
            );
            let wall = sheet([
                [0.0, from, -deep],
                [0.0, to, -deep],
                [0.0, to, 60.0],
                [0.0, from, 60.0],
            ]);
            w.surface("Wall", &wall, 5.0);
            let j = w.joints();
            assert_eq!(j.len(), 1, "{j:?}");
            is(
                &j[0],
                ("edges", 1),
                ("faces", 1),
                Some(to - from),
                0.0,
                deep,
            );
            let top = w.face(block, [0.0, 0.0, 1.0], [0.0, 40.0, 0.0]);
            assert!(matches!(&j[0].b, Target::Faces { faces, .. } if faces == &[top]));
        }
    }
    // Three sides of a box: a joint at each of the edges that two of them share.
    let mut w = Shop::new();
    w.surface("Floor", "Rectangle(1) = {0,0,0, 60,40};", 4.0);
    w.surface(
        "Side",
        &sheet([
            [0.0, 0.0, 0.0],
            [60.0, 0.0, 0.0],
            [60.0, 0.0, 30.0],
            [0.0, 0.0, 30.0],
        ]),
        4.0,
    );
    w.surface(
        "End",
        &sheet([
            [0.0, 0.0, 0.0],
            [0.0, 40.0, 0.0],
            [0.0, 40.0, 30.0],
            [0.0, 0.0, 30.0],
        ]),
        4.0,
    );
    let j = w.joints();
    assert_eq!(j.len(), 3, "{j:?}");
    for (j, long) in j.iter().zip([60.0, 40.0, 30.0]) {
        is(j, ("edges", 1), ("edges", 1), Some(long), 0.0, 0.0);
    }
    // Tabs that are narrower than they are thick, on a face and at the end of a plate.
    for wide in [3.0, 8.0] {
        let mut w = Shop::new();
        w.surface("Plate", "Rectangle(1) = {0,0,0, 100,80};", 5.0);
        let (a, b) = (50.0, 50.0 + wide);
        w.surface(
            "Up",
            &sheet([
                [a, 40.0, 2.5],
                [b, 40.0, 2.5],
                [b, 40.0, 30.0],
                [a, 40.0, 30.0],
            ]),
            5.0,
        );
        w.surface(
            "Out",
            &sheet([
                [a, 80.0, 0.0],
                [b, 80.0, 0.0],
                [b, 99.0, 0.0],
                [a, 99.0, 0.0],
            ]),
            5.0,
        );
        let j = w.joints();
        assert_eq!(j.len(), 2, "{j:?}");
        is(&j[0], ("edges", 1), ("faces", 1), Some(wide), 0.0, 2.5);
        assert!(matches!(&j[1].a, Target::PartEdges { .. }));
        assert!((j[1].facts.unwrap().length.unwrap() - wide).abs() < 1.0);
    }
    // An upright lug on the end of a thick plate: its edge goes through the plate, and that is all that holds it.
    for (high, joined) in [(16.0, 16.0), (30.0, 20.0)] {
        let mut w = Shop::new();
        w.surface("Plate", "Rectangle(1) = {0,0,0, 100,80};", 20.0);
        let h = high / 2.0;
        w.surface(
            "Lug",
            &sheet([
                [50.0, 80.0, -h],
                [50.0, 110.0, -h],
                [50.0, 110.0, h],
                [50.0, 80.0, h],
            ]),
            5.0,
        );
        let j = w.joints();
        assert_eq!(j.len(), 1, "{j:?}");
        assert_eq!((kind(&j[0].a), kind(&j[0].b)), (("edges", 1), ("faces", 1)));
        assert!((j[0].facts.unwrap().length.unwrap() - joined).abs() < 1.0);
    }
    // A floor of two plates with a wall on one of them: its end touches the edge of the other plate too.
    let mut w = Shop::new();
    w.surface("One", "Rectangle(1) = {-50,0,0, 100,80};", 5.0);
    w.surface("Two", "Rectangle(1) = {-50,80,0, 100,80};", 5.0);
    w.surface(
        "Wall",
        &sheet([
            [0.0, 0.0, 2.5],
            [0.0, 80.0, 2.5],
            [0.0, 80.0, 60.0],
            [0.0, 0.0, 60.0],
        ]),
        5.0,
    );
    let j = w.joints();
    assert_eq!(j.len(), 2, "{j:?}");
    for (j, (b, long, far)) in j.iter().zip([("edges", 100.0, 0.0), ("faces", 80.0, 2.5)]) {
        is(j, ("edges", 1), (b, 1), Some(long), 0.0, far);
    }
    // A sheet that goes through another one: its ends are all that is joined.
    let mut w = Shop::new();
    w.surface("Base", "Rectangle(1) = {-50,0,0, 100,60};", 4.0);
    w.surface(
        "Web",
        &sheet([
            [0.0, 0.0, -10.0],
            [0.0, 60.0, -10.0],
            [0.0, 60.0, 42.0],
            [0.0, 0.0, 42.0],
        ]),
        3.0,
    );
    let j = w.joints();
    println!("{:?}", j.iter().map(|j| &j.name).collect::<Vec<_>>());
    assert_eq!(j.len(), 1, "{j:?}");
}

/// Beams along a sheet, on its edge, and standing on it.
#[test]
fn beams_on_sheets() {
    if !gmsh() {
        return;
    }
    let mut w = Shop::new();
    let p = w.surface(
        "Plate",
        "Rectangle(1) = {0,0,0, 400,200};\nRectangle(2) = {400,0,0, 200,200};\nCoherence;",
        5.0,
    );
    let bar = w.section(SectionShape::Rectangle {
        height: 30.0,
        width: 10.0,
    });
    // A stiffener below the sheet in two pieces, one that hangs 0.2 too low, and a post.
    let z = -17.5;
    let f = w.frame(
        &[
            [50.0, 100.0, z],
            [350.0, 100.0, z],
            [550.0, 100.0, z],
            [50.0, 40.0, z - 0.2],
            [550.0, 40.0, z - 0.2],
            [200.0, 150.0, 2.5],
            [200.0, 150.0, 300.0],
        ],
        &[(1, 2), (2, 3), (4, 5), (6, 7)],
        bar,
    );
    let j = w.joints();
    let names: Vec<_> = j
        .iter()
        .map(|j| (kind(&j.a), kind(&j.b), j.facts))
        .collect();
    assert_eq!(j.len(), 3, "{names:#?}");
    is(&j[0], ("beams", 1), ("faces", 1), Some(300.0), 0.0, 17.5);
    is(&j[1], ("beams", 1), ("faces", 2), Some(200.0), 0.0, 17.5);
    is(&j[2], ("points", 1), ("faces", 1), None, 0.0, 2.5);
    assert_eq!(
        j[2].a,
        Target::BeamPoints {
            frame: f,
            points: vec![BeamPointId(6)]
        }
    );
    // Drawn in the middle of the sheet, and beside its border by less than half its width.
    for (y, distance, count) in [(100.0, 0.0, 1), (-4.0, 4.0, 1), (-6.0, 0.0, 0)] {
        let mut w = Shop::new();
        w.surface("Plate", "Rectangle(1) = {0,0,0, 400,200};", 5.0);
        let bar = w.section(SectionShape::Rectangle {
            height: 30.0,
            width: 10.0,
        });
        w.frame(&[[0.0, y, 0.0], [400.0, y, 0.0]], &[(1, 2)], bar);
        let j = w.joints();
        assert_eq!(j.len(), count, "y = {y}");
        if let Some(j) = j.first() {
            is(j, ("beams", 1), ("faces", 1), Some(400.0), 0.0, distance);
        }
    }
    assert!(w.get(p).shell.is_some());
}

/// Four beams in one line on a plate are one joint, in every order of the list and whatever their numbers are.
#[test]
fn the_order_of_beams_on_a_line() {
    if !gmsh() {
        return;
    }
    let mut w = Shop::new();
    w.surface("Plate", "Rectangle(1) = {0,0,0, 400,200};", 5.0);
    let bar = w.section(SectionShape::Rectangle {
        height: 30.0,
        width: 10.0,
    });
    let points = [0.0, 100.0, 200.0, 300.0, 400.0].map(|x| [x, 100.0, 17.5]);
    let line = [(1, 2), (2, 3), (3, 4), (4, 5)];
    let mut orders: Vec<[usize; 4]> = Vec::new();
    for i in 0..256 {
        let order = [i / 64, i / 16 % 4, i / 4 % 4, i % 4];
        if (0..4).all(|k| order.contains(&k)) {
            orders.push(order);
        }
    }
    assert_eq!(orders.len(), 24);
    let frame = w.frame(&points, &line, bar);
    let first = w.joints();
    assert_eq!(first.len(), 1);
    is(
        &first[0],
        ("beams", 4),
        ("faces", 1),
        Some(400.0),
        0.0,
        17.5,
    );
    let study = w.study;
    for order in orders {
        // The same beams, listed in another order.
        let own = w.s.project().frame(frame).unwrap().clone();
        let mut listed = own.clone();
        listed.beams.sort_by_key(|x| x.id);
        listed.beams = order.map(|k| listed.beams[k]).to_vec();
        let mut project = w.s.project().clone();
        *project.frames.iter_mut().find(|f| f.id == frame).unwrap() = listed;
        let found = simplesim_mesh::find_joints(&project, study)
            .unwrap()
            .unwrap();
        assert_eq!(found.sheets.len(), 1, "{order:?}");
        assert_eq!(
            (
                &found.sheets[0].a,
                &found.sheets[0].b,
                Some(found.sheets[0].facts)
            ),
            (&first[0].a, &first[0].b, first[0].facts),
            "{order:?}"
        );
        // The numbers in that order.
        let mut w = Shop::new();
        w.surface("Plate", "Rectangle(1) = {0,0,0, 400,200};", 5.0);
        let bar = w.section(SectionShape::Rectangle {
            height: 30.0,
            width: 10.0,
        });
        w.frame(&points, &order.map(|k| line[k]), bar);
        let j = w.joints();
        assert_eq!(j.len(), 1, "{order:?}");
        is(&j[0], ("beams", 4), ("faces", 1), Some(400.0), 0.0, 17.5);
    }
}

/// What the user changed stays after a new search, by the picks; a changed thickness makes the
/// joints out of date; joints by hand are measured.
#[test]
fn changes_are_kept() {
    if !gmsh() {
        return;
    }
    let mut w = Shop::new();
    let plate = w.surface("Plate", "Rectangle(1) = {-50,0,0, 100,80};", 5.0);
    let wall =
        "Point(1) = {0,0,2.5}; Point(2) = {0,80,2.5}; Point(3) = {0,80,40}; Point(4) = {0,0,40};
Line(1) = {1,2}; Line(2) = {2,3}; Line(3) = {3,4}; Line(4) = {4,1};
Curve Loop(1) = {1,2,3,4}; Plane Surface(7) = {1};";
    let wall = w.surface("Wall", wall, 3.0);
    let j = w.joints().remove(0);
    let study = w.study;
    w.ok(Command::SetSuppressed {
        id: j.id.0,
        suppressed: true,
    });
    w.ok(Command::Rename {
        id: j.id.0,
        name: "Seam".into(),
    });
    let current = |w: &Shop| assembly::joints_current(w.s.project(), study);
    assert!(current(&w));
    // The thickness changes the distance; the joint stays, switched off, with its name.
    for change in [6.0, 5.0] {
        let mut faces = w.get(plate).shell.clone().unwrap();
        faces.faces[0].typed = Some(change);
        w.s.apply(Command::SetPartShell {
            part: plate,
            faces: faces.faces,
            edges: faces.edges,
        })
        .unwrap();
        assert!(!current(&w));
        let (_, problems) = apply_with_joints(&mut w.s, vec![]).unwrap();
        assert!(problems.is_empty() && current(&w));
        let j = w.joints();
        assert_eq!(
            (j.len(), j[0].name.as_str(), j[0].suppressed),
            (1, "Seam", true)
        );
    }
    let mut faces = w.get(plate).shell.clone().unwrap();
    faces.faces[0].position = Some(SurfacePosition::Bottom);
    w.s.apply(Command::SetPartShell {
        part: plate,
        faces: faces.faces,
        edges: faces.edges,
    })
    .unwrap();
    assert!(!current(&w), "a changed position");
    apply_with_joints(&mut w.s, vec![]).unwrap();
    // The wall now goes 2.5 into the sheet, to its middle.
    is(
        &w.joints()[0],
        ("edges", 1),
        ("faces", 1),
        Some(80.0),
        0.0,
        0.0,
    );
    // One edge by hand, that touches; and one that does not.
    let up = |e: &&PartEdge| e.start.z > 39.0 && e.end.z > 39.0;
    let far = w.get(wall).edges.iter().find(up).unwrap().id;
    let Target::PartEdges { edges, .. } = &j.a else {
        panic!("{j:?}");
    };
    for (edge, touches) in [(edges[0], true), (far, false)] {
        let (a, b) = (
            Target::PartEdges {
                part: wall,
                edges: vec![edge],
            },
            j.b.clone(),
        );
        let id = w.ok(Command::AddJoint {
            study,
            name: String::new(),
            a,
            b,
            kind: JointKind::Bonded,
            gap_limit: None,
        })[0];
        let facts = w.joints().iter().find(|j| j.id.0 == id).unwrap().facts;
        assert_eq!(facts.is_some(), touches);
        let why = assembly::run_problems(w.s.project(), study).join(" ");
        assert_eq!(why.contains("two sides do not touch"), !touches, "{why}");
    }
}

/// A wall with more than one edge inside a solid is joined where it comes out into the open, and not where it goes on into the next
/// solid.
#[test]
fn walls_that_are_cast_into_blocks() {
    if !gmsh() {
        return;
    }
    let block = |y: f64, long: f64| format!("Box(1) = {{-50,{y},-40, 100,{long},40}};");
    let wall = |deep: f64| {
        sheet([
            [0.0, 10.0, -deep],
            [0.0, 90.0, -deep],
            [0.0, 90.0, 60.0],
            [0.0, 10.0, 60.0],
        ])
    };
    // For every joint of the wall the name of the solid, the normal of the face, the length and the depth.
    let found = |solids: &[String], wall: &str| {
        let mut w = Shop::new();
        for (i, s) in solids.iter().enumerate() {
            w.solid(&format!("Block {i}"), s);
        }
        let sheet = w.surface("Wall", wall, 10.0);
        let mut out = Vec::new();
        for j in w.joints() {
            let (Target::PartEdges { part, edges }, Target::Faces { part: on, faces }) =
                (&j.a, &j.b)
            else {
                continue;
            };
            assert_eq!((*part, edges.len(), faces.len()), (sheet, 1, 1), "{j:?}");
            let on = w.get(*on);
            let face = on.faces.iter().find(|f| f.id == faces[0]).unwrap();
            let normal = face.normal.unwrap().to_array().map(|v| v.round() as i32);
            let f = j.facts.unwrap();
            let (long, deep) = (f.length.unwrap().round(), f.distance.unwrap().round());
            out.push((on.name.clone(), normal, long as i32, deep as i32));
        }
        out.sort();
        out
    };
    let same = |found: Vec<(String, [i32; 3], i32, i32)>, want: &[(&str, [i32; 3], i32, i32)]| {
        let near = |a: i32, b: i32| (a - b).abs() <= 2;
        let alike = found.len() == want.len()
            && (found.iter().zip(want))
                .all(|(f, w)| f.0 == w.0 && f.1 == w.1 && near(f.2, w.2) && f.3 == w.3);
        assert!(alike, "{found:?}, not {want:?}");
    };
    let up = [0, 0, 1];
    for deep in [0.0, 5.0, 10.0, 20.0, 35.0] {
        let d = deep as i32;
        let wall = wall(deep);
        same(
            found(&[block(0.0, 100.0)], &wall),
            &[("Block 0", up, 80, d)],
        );
        // The line where two blocks meet is no end of the block, touching or with a small gap.
        for gap in [0.0, 0.01] {
            same(
                found(&[block(0.0, 50.0), block(50.0 + gap, 50.0)], &wall),
                &[("Block 0", up, 40, d), ("Block 1", up, 40, d)],
            );
        }
        // Nor is a line on the face of one block.
        let line = "Box(1) = {-50,0,-40, 100,100,40}; Rectangle(100) = {-50,0,0, 100,50};
BooleanFragments{ Volume{1}; Delete; }{ Surface{100}; Delete; }";
        let mut w = Shop::new();
        w.solid("Block", line);
        w.surface("Wall", &wall, 10.0);
        let j = w.joints();
        assert_eq!(j.len(), 1, "{j:?}");
        is(&j[0], ("edges", 1), ("faces", 2), Some(80.0), 0.0, deep);
        // Where the wall comes out of the end of its block it is held too, over the height that is inside.
        let end = deep >= 10.0;
        let half = [("Block 0", up, 40, d), ("Block 0", [0, 1, 0], d, 40)];
        let mut half = half.to_vec();
        half.sort();
        half.retain(|j| end || j.1 == up);
        same(found(&[block(0.0, 50.0)], &wall), &half);
        let mut apart = vec![
            ("Block 0", up, 30, d),
            ("Block 0", [0, 1, 0], d, 30),
            ("Block 1", up, 30, d),
            ("Block 1", [0, -1, 0], d, 30),
        ];
        apart.sort();
        apart.retain(|j| end || j.1 == up);
        same(found(&[block(0.0, 40.0), block(60.0, 40.0)], &wall), &apart);
    }
    // Through a plate into the block below it: held on the upper side of the plate only, as deep as it goes in all.
    let two = [
        "Box(1) = {-50,0,-45, 100,100,40};".to_string(),
        "Box(1) = {-50,0,-5, 100,100,5};".to_string(),
    ];
    for deep in [15.0, 20.0, 40.0] {
        same(
            found(&two, &wall(deep)),
            &[("Block 1", up, 80, deep as i32)],
        );
    }
    // Only the upright end is inside; and a rib with two and with three edges inside.
    let floor = "Box(1) = {-50,-40,-40, 100,140,40}; Box(2) = {-50,-40,0, 100,40,100};";
    let both = "BooleanUnion{ Volume{1}; Delete; }{ Volume{2}; Delete; }";
    let ceiling = "Box(3) = {-50,-40,60, 100,140,40};";
    let all = "BooleanUnion{ Volume{1}; Delete; }{ Volume{2,3}; Delete; }";
    for deep in [10.0, 20.0] {
        let d = deep as i32;
        let rect = |z: [f64; 2]| {
            sheet([
                [0.0, -deep, z[0]],
                [0.0, 60.0, z[0]],
                [0.0, 60.0, z[1]],
                [0.0, -deep, z[1]],
            ])
        };
        let side = "Box(1) = {-50,-40,0, 100,40,100};".to_string();
        let out = [0, 1, 0];
        same(
            found(&[side], &rect([10.0, 90.0])),
            &[("Block 0", out, 80, d)],
        );
        let corner = format!("{floor}\n{both}");
        same(
            found(&[corner], &rect([-deep, 60.0])),
            &[("Block 0", up, 60, d), ("Block 0", out, 60, d)],
        );
        let slot = format!("{floor}\n{ceiling}\n{all}");
        same(
            found(&[slot], &rect([-deep, 60.0 + deep])),
            &[
                ("Block 0", [0, 0, -1], 60, d),
                ("Block 0", up, 60, d),
                ("Block 0", out, 60, d),
            ],
        );
    }
}
