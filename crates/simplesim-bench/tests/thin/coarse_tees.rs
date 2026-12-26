//! A sheet that stands on another one, with elements that are too large for the stress at the end of the line (issue #367): how
//! much too little it moves, and the note that tells it. The tables for docs/BENCHMARKS.md, section 19:
//!
//! `cargo test -p simplesim-bench --test thin -- --ignored --nocapture --test-threads=1 coarse_tees`

use super::*;
use simplesim_core::thin_results::CoarseTee;

/// A plate of `wide` × `long`, held at its end y = 0, and a wall `high` along its middle, with their thicknesses. The wall is
/// held only where it meets the plate.
#[derive(Clone, Copy, Debug)]
struct Tee {
    wide: f64,
    high: f64,
    long: f64,
    plate: f64,
    wall: f64,
}

const FIRST: Tee = tee([200.0, 100.0, 600.0], [5.0, 5.0]);

const fn tee([wide, high, long]: [f64; 3], [plate, wall]: [f64; 2]) -> Tee {
    Tee {
        wide,
        high,
        long,
        plate,
        wall,
    }
}

/// How the mesh is made: one size, or small at the end of the wall.
#[derive(Clone, Copy, Debug)]
enum Mesh {
    Auto,
    Even(f64),
    Draft(f64),
    /// The size elsewhere and at the end.
    Fine([f64; 2]),
}

/// What the T is loaded with.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pushed {
    Weight,
    /// A force down at the free end of the wall.
    Down,
    /// Sideways along the top of the wall.
    Aside,
    /// The free end of the wall is moved down by 1 mm.
    Moved,
}

fn mesh(m: &Model, how: Mesh, at: Point) {
    m.mesh(|s| match how {
        Mesh::Auto => {}
        Mesh::Even(size) => s.size = MeshSize::Value { size },
        Mesh::Draft(size) => {
            s.size = MeshSize::Value { size };
            s.draft_shells = true;
        }
        Mesh::Fine([size, fine]) => {
            s.size = MeshSize::Value { size };
            s.element = ElementOrder::Quadratic;
            s.controls = [(fine, 4.0 * fine), (4.0 * fine, 24.0 * fine)]
                .into_iter()
                .filter(|(own, _)| *own < size)
                .map(|(own, far)| MeshControl {
                    region: MeshRegion::Box {
                        min: Vec3::new(at[0] - far, -1.0, at[2] - far),
                        max: Vec3::new(at[0] + far, far, at[2] + far),
                    },
                    size: own,
                    growth: 1.35,
                })
                .collect();
        }
    });
}

fn energy(r: &RunResults) -> f64 {
    r.error_estimate
        .as_ref()
        .unwrap()
        .element_energy
        .iter()
        .sum()
}

impl Tee {
    fn sheets(&self, two: bool, wall_held: bool, load: Pushed, how: Mesh) -> RunResults {
        let Tee {
            wide,
            high,
            long,
            plate,
            wall,
        } = *self;
        let m = Model::new();
        mesh(&m, how, [0.0; 3]);
        let flat = format!("Rectangle(1) = {{{},0,0, {wide},{long}}};\n", -wide / 2.0);
        let upright = format!(
            "Point(101) = {{0,0,0}}; Point(102) = {{0,{long},0}}; Line(101) = {{101,102}};
w() = Extrude {{0,0,{high}}} {{ Curve{{101}}; }};\n"
        );
        let (base, web) = if two {
            let base = m.surface("Plate", &flat, plate);
            (base, m.surface("Wall", &upright, wall))
        } else {
            let both = format!("{flat}{upright}BooleanFragments{{ Surface{{:}}; Delete; }}{{}}");
            let p = m.surface("Tee", &both, plate);
            let project = m.project();
            let faces = &project.part(p).unwrap().faces;
            m.sheet(p, |f| {
                let face = faces.iter().find(|x| x.id == f.face).unwrap();
                f.typed = Some(if face.centroid.z > 1e-6 { wall } else { plate });
            });
            (p, p)
        };
        let end = |x: Point| x[1].abs() < 1e-3;
        m.fix(
            m.edges(base, |x| end(x) && x[2].abs() < 1e-3),
            FixtureKind::Fixed,
        );
        if wall_held {
            m.fix(
                m.edges(web, |x| end(x) && x[0].abs() < 1e-3),
                FixtureKind::Fixed,
            );
        }
        match load {
            Pushed::Weight => weight(&m),
            Pushed::Down => {
                let far = m.edges(web, |x| (x[1] - long).abs() < 1e-3 && x[0].abs() < 1e-3);
                m.force(far, [0.0, 0.0, -100.0]);
            }
            Pushed::Moved => {
                // A run needs a load.
                let acceleration = Vec3::new(0.0, 0.0, -1.0);
                m.load(Target::Body, LoadKind::Gravity { acceleration });
                let far = m.edges(web, |x| (x[1] - long).abs() < 1e-3 && x[0].abs() < 1e-3);
                m.fix(far, moved_down(-1.0));
            }
            Pushed::Aside => {
                m.force(
                    m.edges(web, |x| (x[2] - high).abs() < 1e-3),
                    [100.0, 0.0, 0.0],
                );
            }
        }
        m.run()
    }

    /// As one solid, with the middles of its sheets at the same places: how far the free end goes down.
    fn solid(&self, sizes: [f64; 2]) -> f64 {
        let Tee {
            wide,
            high,
            long,
            plate,
            wall,
        } = *self;
        let half = plate / 2.0;
        let m = Model::new();
        mesh(&m, Mesh::Fine(sizes), [0.0, 0.0, half]);
        let script = format!(
            "Geometry.OCCUnionUnify = 0;
Box(1) = {{{},0,{}, {wide},{long},{plate}}};
Box(2) = {{{},0,{}, {wall},{long},{}}};
BooleanUnion{{ Volume{{1}}; Delete; }}{{ Volume{{2}}; Delete; }}",
            -wide / 2.0,
            -half,
            -wall / 2.0,
            half,
            high - half
        );
        let p = m.solid("Tee", &script);
        let end = m.faces(p, |f| f.centroid.y.abs() < 1e-3 && f.centroid.z < half);
        m.fix(end, FixtureKind::Fixed);
        weight(&m);
        let r = m.try_run().unwrap();
        println!("{} nodes", r.mesh.nodes.len());
        self.end(&r)
    }

    fn end(&self, r: &RunResults) -> f64 {
        -r.displacement[nearest(r, [0.0, self.long, 0.0])][2]
    }
}

fn moved_down(z: f64) -> FixtureKind {
    FixtureKind::Displacement {
        x: None,
        y: None,
        z: Some(z),
        system: None,
    }
}

fn weight(m: &Model) {
    let acceleration = Vec3::new(0.0, 0.0, -9806.65);
    m.load(Target::Body, LoadKind::Gravity { acceleration });
}

fn note(r: &RunResults) -> Option<CoarseTee> {
    let all = &thin(r).coarse_tees;
    assert!(all.len() < 2);
    for t in all {
        assert!(r.mesh.notes.contains(&t.text));
        assert!(thin(r).simple_mode_warnings().contains(&t.text.as_str()));
    }
    all.first().cloned()
}

/// Ts, and the work of their own weight with elements of 0.12 mm at the end of the wall and 10 mm elsewhere, by which the
/// movement at the load goes (N·mm; `table_of_small_elements`; 0.5 mm gives 0.03 to 0.2 % less).
const TEES: [(Tee, f64); 4] = [
    (FIRST, 17.624),
    (tee([100.0, 50.0, 300.0], [3.0, 3.0]), 0.49225),
    (tee([300.0, 60.0, 500.0], [4.0, 8.0]), 15.192),
    (tee([120.0, 150.0, 400.0], [8.0, 4.0]), 1.5772),
];

#[test]
#[ignore = "the numbers of `TEES`, and solids; minutes"]
fn table_of_small_elements() {
    if !gmsh() {
        return;
    }
    for (t, _) in TEES {
        for fine in [2.0, 0.5, 0.12] {
            let r = t.sheets(false, false, Pushed::Weight, Mesh::Fine([10.0, fine]));
            println!(
                "{t:?}, {fine} at the end: work {:.6}, end {:.6}",
                energy(&r),
                t.end(&r)
            );
        }
        let bulk = 1.6 * t.plate.min(t.wall).max(4.0);
        for sizes in [[bulk, 3.0], [bulk, 1.5], [bulk, 0.8]] {
            println!("{t:?} as a solid, {sizes:?}: end {:.6}", t.solid(sizes));
        }
    }
    for size in [5.5, 4.0] {
        println!("{size}: solid end {:.6}", FIRST.solid([size, 0.6]));
    }
}

#[test]
#[ignore = "the table of docs/BENCHMARKS.md"]
fn table_of_sizes() {
    if !gmsh() {
        return;
    }
    for (t, want) in TEES {
        for two in [false, true] {
            let sizes = [8.0, 15.0, 20.0, 30.0, 40.0, 60.0, 80.0];
            let even = sizes.map(Mesh::Even);
            for how in [Mesh::Auto]
                .into_iter()
                .chain(even)
                .chain([Mesh::Draft(10.0)])
            {
                let r = t.sheets(two, false, Pushed::Weight, how);
                println!(
                    "{t:?}, two parts {two}, {how:?}: {:+.1} %, says {:.1?}",
                    100.0 * (want / energy(&r) - 1.0),
                    note(&r).map(|n| 100.0 * n.share)
                );
            }
        }
    }
}

/// One part: the note is there where the movement is clearly more than 10 % too small, with a number that fits.
#[test]
fn large_elements_at_a_tee() {
    if !gmsh() {
        return;
    }
    let mut wrong = Vec::new();
    for ((t, want), size) in [
        (TEES[0], 40.0),
        (TEES[1], 20.0),
        (TEES[1], 30.0),
        (TEES[2], 30.0),
        (TEES[2], 40.0),
        (TEES[3], 40.0),
    ] {
        let r = t.sheets(false, false, Pushed::Weight, Mesh::Even(size));
        let real = 100.0 * (want / energy(&r) - 1.0);
        let said = note(&r).map(|n| 100.0 * n.share);
        println!("{t:?}, {size}: {real:.1} %, says {said:.1?}");
        let fits = match said {
            Some(said) => real > 10.0 && (said - real).abs() < 0.35 * real,
            None => real < 14.0,
        };
        if !fits {
            wrong.push((t, size, real, said));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
    let first = note(&FIRST.sheets(false, false, Pushed::Down, Mesh::Even(40.0))).unwrap();
    println!("{}", first.text);
    assert!(first.text.starts_with("Part 'Tee': where one sheet stands"));
    assert!(first.text.contains("would give about 15 % more movement"));
}

/// If a fixture gives the movement, smaller elements change the forces and not the movement, and the note says that.
#[test]
fn large_elements_at_a_tee_that_is_moved() {
    if !gmsh() {
        return;
    }
    let run = |two, size: f64| FIRST.sheets(two, false, Pushed::Moved, Mesh::Even(size));
    let force = |r: &RunResults| norm(r.reactions[1].force);
    let (coarse, fine) = (run(false, 40.0), run(false, 8.0));
    let moved = |r: &RunResults| r.displacement.iter().map(|u| norm(*u)).fold(0.0, f64::max);
    near("movement", moved(&fine), moved(&coarse), 0.1);
    let less = 100.0 * (1.0 - force(&fine) / force(&coarse));
    let said = note(&coarse).unwrap();
    println!("forces {less:.1} % less with 8 mm; {}", said.text);
    assert!(less > 9.0);
    assert_eq!(note(&fine), None);
    for text in [said.text, note(&run(true, 40.0)).unwrap().text] {
        assert!(text.contains("the forces that the movement given by a fixture needs"));
        assert!(!text.contains("movement, and") && !text.contains('%'));
    }
}

/// A beam on the plate: its work counts as that of the sheets does. (It counted half.)
#[test]
fn a_beam_beside_a_tee_counts_in_full() {
    if !gmsh() {
        return;
    }
    let m = Model::new();
    mesh(&m, Mesh::Even(60.0), [0.0; 3]);
    let script = "Rectangle(1) = {-100,0,0, 200,600};
Point(101) = {0,0,0}; Point(102) = {0,600,0}; Line(101) = {101,102};
w() = Extrude {0,0,100} { Curve{101}; };
BooleanFragments{ Surface{:}; Delete; }{}";
    let p = m.surface("Tee", script, 5.0);
    m.fix(
        m.edges(p, |x| x[1].abs() < 1e-3 && x[2].abs() < 1e-3),
        FixtureKind::Fixed,
    );
    let far = m.edges(p, |x| (x[1] - 600.0).abs() < 1e-3 && x[0].abs() < 1e-3);
    m.force(far, [0.0, 0.0, -100.0]);
    // Below the plate, pushed at its end.
    let (d, long, push) = (12.0, 200.0, 100.0);
    let bar = m.section("Bar", SectionShape::RoundBar { diameter: d });
    let beam = beam(1, 1, 2, bar);
    let f = m.frame(
        "Post",
        &[[50.0, 400.0, -2.5], [50.0, 400.0, -2.5 - long]],
        vec![beam],
    );
    let end = Target::BeamPoints {
        frame: f,
        points: vec![BeamPointId(2)],
    };
    m.force(end, [push, 0.0, 0.0]);
    let r = m.run();
    // Twice P² l³/(6 E I), as the energies of the estimate are.
    let inertia = std::f64::consts::PI * d.powi(4) / 64.0;
    let bar = push * push * long.powi(3) / (3.0 * E * inertia);
    let error: f64 = (r.error_estimate.as_ref().unwrap())
        .element_error_energy
        .iter()
        .sum();
    let sheets = energy(&r);
    let said = note(&r).unwrap().share * (sheets + bar) / error;
    println!("sheets {sheets:.1}, bar {bar:.1}, error {error:.1}: {said:.3} times");
    assert!(bar > 0.3 * sheets);
    // Between all of the error once and all of it 1.4 times (`MISSED`).
    assert!((1.0..1.4).contains(&said), "{said}");
}

/// Two parts in a joint: the joint can also give way with large elements, so the note has no direction.
#[test]
fn large_elements_at_a_joint() {
    if !gmsh() {
        return;
    }
    let r = FIRST.sheets(true, false, Pushed::Weight, Mesh::Even(40.0));
    let said = note(&r).unwrap();
    println!("{}", said.text);
    assert!(said.text.starts_with("Parts 'Plate' and 'Wall': where one"));
    assert!(said.text.contains("too small or too large"));
    assert_eq!(said.parts.len(), 2);
}

/// No note: small elements, a wall that is held too, and a wall that is pushed sideways.
#[test]
fn tees_without_a_note() {
    if !gmsh() {
        return;
    }
    let quiet = |two, held, load, how| {
        let r = FIRST.sheets(two, held, load, how);
        assert_eq!(note(&r), None, "two {two}, held {held}, {load:?}, {how:?}");
    };
    for two in [false, true] {
        quiet(two, false, Pushed::Weight, Mesh::Even(8.0));
        quiet(two, false, Pushed::Down, Mesh::Even(8.0));
        quiet(two, false, Pushed::Aside, Mesh::Even(40.0));
        quiet(two, true, Pushed::Weight, Mesh::Even(40.0));
    }
}

/// How much of the error the estimate misses in the elements that touch the end of a clamped edge, on plates without a T
/// (`thin/coarse_tees.rs` of the solver): clamped along a part of one side, pulled, pushed along the side and pushed across.
#[test]
#[ignore = "the table of docs/BENCHMARKS.md"]
fn table_of_what_the_estimate_misses() {
    if !gmsh() {
        return;
    }
    for (wide, long, held) in [
        (100.0, 100.0, 50.0),
        (100.0, 200.0, 25.0),
        (200.0, 100.0, 100.0),
    ] {
        for load in [[0.0, 100.0, 0.0], [100.0, 0.0, 0.0], [0.0, 0.0, 5.0]] {
            let run = |how: Mesh| {
                let m = Model::new();
                mesh(&m, how, [held, 0.0, 0.0]);
                let script = format!(
                    "Rectangle(1) = {{0,0,0, {held},{long}}}; Rectangle(2) = {{{held},0,0, {},{long}}};
BooleanFragments{{ Surface{{:}}; Delete; }}{{}}",
                    wide - held
                );
                let p = m.surface("Plate", &script, 4.0);
                let clamped = |x: Point| x[1].abs() < 1e-6 && x[0] < held + 1e-6;
                m.fix(m.edges(p, clamped), FixtureKind::Fixed);
                m.force(m.edges(p, |x| (x[1] - long).abs() < 1e-6), load);
                let r = m.run();
                let tip = nearest(&r, [held, 0.0, 0.0]);
                let error = &r.error_estimate.as_ref().unwrap().element_error_energy;
                let touching = (r.mesh.shells.tris.iter().zip(error))
                    .filter(|(t, _)| t.contains(&tip))
                    .map(|x| x.1);
                (energy(&r), error.iter().sum::<f64>(), touching.sum::<f64>())
            };
            let (fine, left, _) = run(Mesh::Fine([3.0, 0.05]));
            let exact = fine + left;
            for size in [2.5, 5.0, 8.0, 12.0, 20.0, 35.0] {
                for how in [Mesh::Even(size), Mesh::Draft(size)] {
                    let (work, all, tip) = run(how);
                    println!(
                        "{wide} × {long}, {held} held, {load:?}, {how:?}: true {:.2} %, estimated {:.2} %, {:.2} times at the tip",
                        100.0 * (exact - work) / work,
                        100.0 * all / work,
                        (exact - work - all + tip) / tip
                    );
                }
            }
        }
    }
}

/// Large elements make this T too stiff, and its corner on a thick web too soft. Both notes are true together.
#[test]
fn two_errors_against_each_other() {
    if !gmsh() {
        return;
    }
    let (wide, high, long) = (80.0, 60.0, 200.0);
    let run = |size: f64, far: bool| {
        let m = Model::new();
        mesh(&m, Mesh::Even(size), [0.0; 3]);
        let script = format!(
            "Rectangle(1) = {{{},0,0, {wide},{long}}};
Point(101) = {{0,0,0}}; Point(102) = {{0,{long},0}}; Line(101) = {{101,102}};
w() = Extrude {{0,0,{high}}} {{ Curve{{101}}; }};
BooleanFragments{{ Surface{{:}}; Delete; }}{{}}",
            -wide / 2.0
        );
        let p = m.surface("Tee", &script, 5.0);
        let project = m.project();
        let faces = &project.part(p).unwrap().faces;
        m.sheet(p, |f| {
            let face = faces.iter().find(|x| x.id == f.face).unwrap();
            f.typed = Some(if face.centroid.z > 1e-6 { 25.0 } else { 5.0 });
        });
        let end = |x: Point| x[1].abs() < 1e-3 && x[2].abs() < 1e-3;
        m.fix(m.edges(p, end), FixtureKind::Fixed);
        let sides = m.edges(p, |x| x[0].abs() > wide / 2.0 - 1e-3);
        m.force(sides, [0.0, 0.0, -100.0]);
        if far {
            // Not connected with it.
            let other = m.solid("Far", "Box(1) = {900,0,0, 20,20,100};");
            m.fix(m.faces(other, |f| f.centroid.z < 1e-3), FixtureKind::Fixed);
            let top = m.faces(other, |f| f.centroid.z > 99.99);
            m.fix(top.clone(), moved_down(-0.1));
            m.force(
                m.faces(other, |f| f.centroid.x > 919.0),
                [50_000.0, 0.0, 0.0],
            );
        }
        let r = m.run();
        let tee = note(&r).map(|t| t.text);
        let corner = thin(&r).sheet_corners.first().map(|c| c.text.clone());
        for text in tee.iter().chain(&corner) {
            println!("{text}");
            assert!(r.mesh.notes.contains(text));
        }
        (tee, corner)
    };
    let (tee, corner) = run(40.0, false);
    let text = corner.clone().unwrap();
    assert!(
        tee.clone()
            .unwrap()
            .contains("so the calculation is too stiff")
    );
    assert!(text.contains("that alone makes the calculated movement about 15 % too large"));
    assert!(text.contains("the two errors act against each other"));
    assert!(!text.contains("probably"));
    // A block far away that is moved and loaded changes neither of them.
    assert_eq!(run(40.0, true), (tee, corner));
    // With small elements only the corner is left.
    let (tee, corner) = run(5.0, false);
    assert_eq!(tee, None);
    assert!(
        corner
            .unwrap()
            .contains("the calculated movement is probably about")
    );
}

/// The same for a frame of short, thick bars that is joined to such a T.
#[test]
fn a_thick_frame_on_a_tee() {
    if !gmsh() {
        return;
    }
    let run = |size: f64| {
        let m = Model::new();
        mesh(&m, Mesh::Even(size), [0.0; 3]);
        let script = "Rectangle(1) = {-100,0,0, 200,600};
Point(101) = {0,0,0}; Point(102) = {0,600,0}; Line(101) = {101,102};
w() = Extrude {0,0,100} { Curve{101}; };
BooleanFragments{ Surface{:}; Delete; }{}";
        let p = m.surface("Tee", script, 5.0);
        let end = |x: Point| x[1].abs() < 1e-3 && x[2].abs() < 1e-3;
        m.fix(m.edges(p, end), FixtureKind::Fixed);
        let far = m.edges(p, |x| (x[1] - 600.0).abs() < 1e-3 && x[0].abs() < 1e-3);
        m.force(far, [0.0, 0.0, -100.0]);
        let bar = m.section("Bar", SectionShape::RoundBar { diameter: 30.0 });
        let (y, z) = (400.0, -2.5);
        let at = [
            [50.0, y, z],
            [50.0, y, z - 100.0],
            [50.0, y + 100.0, z - 100.0],
        ];
        let f = m.frame("Frame", &at, vec![beam(1, 1, 2, bar), beam(2, 2, 3, bar)]);
        let points = vec![BeamPointId(3)];
        m.force(Target::BeamPoints { frame: f, points }, [0.0, 0.0, -10.0]);
        let r = m.run();
        assert!(m.joints().iter().any(|j| j.holds()));
        let text = thin(&r).soft_corners.first().map(|c| c.text.clone());
        println!("{:?}\n{text:?}", note(&r).map(|n| n.share));
        (note(&r).is_some(), text.unwrap())
    };
    let (tee, text) = run(40.0);
    assert!(tee && text.contains("that alone makes the calculated movement about"));
    assert!(text.contains("act against each other") && !text.contains("probably"));
    let (tee, text) = run(10.0);
    assert!(!tee && text.contains("the calculated movement is probably about"));
}
