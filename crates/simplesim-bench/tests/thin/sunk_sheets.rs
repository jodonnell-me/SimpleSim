//! Walls that go a little way into a solid block (issue #366): how much too far they move, and the note that tells it. The table for
//! docs/BENCHMARKS.md, section 19:
//!
//! `cargo test -p simplesim-bench --test thin -- --ignored --nocapture --test-threads=1 sunk_sheets`

use super::*;
use simplesim_core::assembly::{ConnectorKind, Spring};

/// A block of 100 × 100, 40 deep, and a wall on it, 80 long, `high` above it and `thick`, pushed sideways at its upper edge.
#[derive(Clone, Copy, Debug)]
struct Wall {
    high: f64,
    thick: f64,
    /// Held below, or at one side.
    below: bool,
}

/// What is calculated.
#[derive(Clone, Copy, Debug, PartialEq)]
enum As {
    /// One solid with elements of this size.
    Fused(f64),
    /// The wall as a sheet, drawn to this many thicknesses below the surface; draft elements or not.
    Sheet(f64, bool),
}

/// How it is loaded.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Push {
    Aside,
    /// Pulled along itself.
    Up,
    /// Moved aside by a fixture.
    Moved,
}

const fn wall(high: f64, thick: f64, below: bool) -> Wall {
    Wall { high, thick, below }
}

/// Walls, and how far the solid moves (mm): Tet10 of 4 mm, 3 for the last one (`table_of_solids`).
const WALLS: [(Wall, f64); 7] = [
    (wall(60.0, 5.0, false), 4.1554e-2),
    (wall(60.0, 5.0, true), 4.1300e-2),
    (wall(30.0, 5.0, true), 0.5508e-2),
    (wall(100.0, 5.0, true), 18.8584e-2),
    (wall(60.0, 10.0, true), 0.5786e-2),
    (wall(100.0, 10.0, true), 2.5207e-2),
    (wall(60.0, 3.0, true), 18.5278e-2),
];

impl Wall {
    fn run(&self, made: As, push: Push) -> RunResults {
        let Wall { high, thick, below } = *self;
        let m = Model::new();
        m.mesh(|s| {
            s.element = ElementOrder::Quadratic;
            s.size = MeshSize::Value { size: 8.0 };
            match made {
                As::Fused(size) => s.size = MeshSize::Value { size },
                As::Sheet(_, draft) => s.draft_shells = draft,
            }
        });
        let block = "Box(1) = {-50,0,-40, 100,100,40};";
        let (block, top) = match made {
            As::Fused(_) => {
                let both = format!(
                    "{block}\nBox(2) = {{{},10,0, {thick},80,{high}}};
BooleanUnion{{ Volume{{1}}; Delete; }}{{ Volume{{2}}; Delete; }}",
                    -thick / 2.0
                );
                let p = m.solid("Block", &both);
                (p, m.faces(p, |f| f.centroid.z > high - 1e-3))
            }
            As::Sheet(deep, _) => {
                let p = m.solid("Block", block);
                let from = -deep * thick;
                let script = format!(
                    "Point(1) = {{0,10,{from}}}; Point(2) = {{0,90,{from}}}; Line(1) = {{1,2}};
Extrude {{0,0,{}}} {{ Curve{{1}}; }}",
                    high - from
                );
                let w = m.surface("Wall", &script, thick);
                (p, m.edges(w, |x| x[2] > high - 1e-3))
            }
        };
        let end = m.faces(block, |f| {
            if below {
                f.centroid.z < -39.99
            } else {
                f.centroid.x < -49.99
            }
        });
        m.fix(end, FixtureKind::Fixed);
        match push {
            Push::Aside => {
                m.force(top, [100.0, 0.0, 0.0]);
            }
            Push::Up => {
                m.force(top, [0.0, 0.0, 100.0]);
            }
            Push::Moved => {
                let kind = FixtureKind::Displacement {
                    x: Some(0.1),
                    y: None,
                    z: None,
                    system: None,
                };
                m.fix(top, kind);
                let acceleration = Vec3::new(0.0, 0.0, -1.0);
                m.load(Target::Body, LoadKind::Gravity { acceleration });
            }
        }
        m.run()
    }

    fn moved(&self, r: &RunResults) -> f64 {
        let on: Vec<f64> = (r.mesh.nodes.iter().zip(&r.displacement))
            .filter(|(x, _)| x[2] > self.high - 1e-3)
            .map(|(_, u)| u[0])
            .collect();
        on.iter().sum::<f64>() / on.len() as f64
    }
}

fn said(r: &RunResults) -> Option<f64> {
    let all = &thin(r).sunk_sheets;
    assert!(all.len() < 2);
    for t in all {
        assert!(r.mesh.notes.contains(&t.text));
        assert!(thin(r).simple_mode_warnings().contains(&t.text.as_str()));
    }
    all.first().map(|t| 100.0 * t.share)
}

#[test]
#[ignore = "the solids of `WALLS`, minutes"]
fn table_of_solids() {
    if !gmsh() {
        return;
    }
    for (w, _) in WALLS {
        let size = if w.thick < 4.0 { 3.0 } else { 4.0 };
        let r = w.run(As::Fused(size), Push::Aside);
        println!("{w:?}: {:.4}e-2", 100.0 * w.moved(&r));
    }
}

/// The note at every depth: there where the wall moves clearly more than 10 % too far, with a number that fits, and nowhere else.
/// At the surface and from 1.5 thicknesses on, as the note advises, high-quality sheets are within 7 % of the solid.
#[test]
fn walls_at_every_depth() {
    if !gmsh() {
        return;
    }
    let mut wrong = Vec::new();
    for (w, solid) in WALLS {
        for draft in [false, true] {
            let at_surface = w.moved(&w.run(As::Sheet(0.0, draft), Push::Aside));
            for deep in [0.0, 0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0] {
                let r = w.run(As::Sheet(deep, draft), Push::Aside);
                let real = 100.0 * (w.moved(&r) / solid - 1.0);
                let said = said(&r);
                println!("SUNK {w:?}, {deep} deep, draft {draft}: {real:+.1} %, says {said:.1?}");
                // A known gap: draft elements in a sheet that is held above its edge. There they bend too little, so nothing
                // is said.
                let known = draft && deep > 0.5;
                // What the strip adds. This wall moves 5 % too little on the surface, so its whole error is less.
                let strip = 100.0 * (w.moved(&r) / at_surface - 1.0);
                let fits = match said {
                    Some(said) => strip > 9.0 && (said - strip).abs() < 0.3 * strip,
                    None => real < 11.0 && strip < 11.0 || known,
                };
                // What the note advises.
                let advised = deep == 0.0 || deep >= 1.5;
                if !fits || advised && (said.is_some() || !draft && real.abs() > 7.0) {
                    wrong.push((w, deep, draft, real, said));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// What the note says, also if a fixture gives the movement; none if nothing bends.
#[test]
fn the_text_on_a_sunk_wall() {
    if !gmsh() {
        return;
    }
    let w = WALLS[4].0;
    let text = |push| {
        let r = w.run(As::Sheet(1.0, false), push);
        said(&r);
        thin(&r).sunk_sheets.first().map(|s| s.text.clone())
    };
    let loads = text(Push::Aside).unwrap();
    println!("{loads}");
    assert!(loads.starts_with("Part 'Wall': a sheet goes only a little way into a solid."));
    assert!(loads.contains("% too large") && loads.contains("or at least 1.5 times"));
    let moved = text(Push::Moved).unwrap();
    println!("{moved}");
    assert!(moved.contains("A fixture gives a movement here") && !moved.contains('%'));
    assert_eq!(text(Push::Up), None);
    let draft = w.run(As::Sheet(0.5, true), Push::Aside);
    let draft = &thin(&draft).sunk_sheets[0].text;
    assert!(draft.contains("only to the surface of the solid.") && !draft.contains("1.5"));
}

/// A wall of 80 on the block of [`Wall`], held below, that leans over by `lean` degrees; `high`: along itself.
#[derive(Clone, Copy, Debug)]
struct Leaning {
    lean: f64,
    high: f64,
    thick: f64,
}

impl Leaning {
    fn way(&self) -> Point {
        let (s, c) = self.lean.to_radians().sin_cos();
        [s, 0.0, c]
    }

    /// Pushed along X with 100 N at its upper edge: how far that moves, and the results.
    fn run(&self, made: As) -> (f64, RunResults) {
        let Leaning { lean, high, thick } = *self;
        let o = self.way();
        let m = Model::new();
        m.mesh(|s| {
            s.element = ElementOrder::Quadratic;
            s.size = MeshSize::Value { size: 8.0 };
            match made {
                As::Fused(size) => s.size = MeshSize::Value { size },
                As::Sheet(_, draft) => s.draft_shells = draft,
            }
        });
        let block = "Box(1) = {-100,0,-40, 200,100,40};";
        // Not the edge of the block.
        let end = |x: Point| dot3(x, o) > high - 1e-3 && x[2] > 10.0;
        let (block, top) = match made {
            As::Fused(_) => {
                let both = format!(
                    "{block}\nBox(2) = {{{},10,-20, {thick},80,{}}};
Rotate {{ {{0,1,0}}, {{0,0,0}}, {lean}*Pi/180 }} {{ Volume{{2}}; }}
BooleanUnion{{ Volume{{1}}; Delete; }}{{ Volume{{2}}; Delete; }}",
                    -thick / 2.0,
                    high + 20.0
                );
                let p = m.solid("Block", &both);
                let top = |f: &Face| end([f.centroid.x, f.centroid.y, f.centroid.z]);
                (p, m.faces(p, top))
            }
            As::Sheet(deep, _) => {
                let p = m.solid("Block", block);
                let (a, z) = (o.map(|c| -deep * thick * c), o.map(|c| high * c));
                let script = format!(
                    "Point(1) = {{{},10,{}}}; Point(2) = {{{},10,{}}}; Line(1) = {{1,2}};
Extrude {{0,80,0}} {{ Curve{{1}}; }}",
                    a[0], a[2], z[0], z[2]
                );
                let w = m.surface("Wall", &script, thick);
                (p, m.edges(w, end))
            }
        };
        m.fix(
            m.faces(block, |f| f.centroid.z < -39.99),
            FixtureKind::Fixed,
        );
        m.force(top, [100.0, 0.0, 0.0]);
        let r = m.run();
        let on: Vec<f64> = (r.mesh.nodes.iter().zip(&r.displacement))
            .filter(|(x, _)| end(**x))
            .map(|(_, u)| u[0])
            .collect();
        (on.iter().sum::<f64>() / on.len() as f64, r)
    }
}

fn dot3(a: Point, b: Point) -> f64 {
    (0..3).map(|k| a[k] * b[k]).sum()
}

/// Leaning walls, and how far the solid moves (0.01 mm, Tet10 of 4 mm: `table_of_leaning_walls`).
const LEANING: [(Leaning, f64); 6] = [
    (leaning(30.0, 60.0, 5.0), 3.0248),
    (leaning(45.0, 60.0, 5.0), 1.9399),
    (leaning(59.0, 60.0, 5.0), 0.9575),
    (leaning(-45.0, 60.0, 5.0), 1.9382),
    (leaning(45.0, 40.0, 8.0), 0.1500),
    (leaning(-30.0, 40.0, 8.0), 0.2440),
];

const fn leaning(lean: f64, high: f64, thick: f64) -> Leaning {
    Leaning { lean, high, thick }
}

#[test]
#[ignore = "the solids of `LEANING`"]
fn table_of_leaning_walls() {
    if !gmsh() {
        return;
    }
    for (w, _) in LEANING {
        println!("{w:?}: {:.4}e-2", 100.0 * w.run(As::Fused(4.0)).0);
    }
}

/// The arm of the joint is square to the surface and not along the wall. (Without that the note said 63 % at 45° and 100 % at 59°.) The
/// note tells what the strip in the block adds; a wall that leans moves too much at the surface too.
#[test]
fn walls_that_lean() {
    if !gmsh() {
        return;
    }
    for (w, solid) in LEANING {
        let run = |deep| {
            let (moved, r) = w.run(As::Sheet(deep, false));
            let text = thin(&r).sunk_sheets.first().map(|s| s.text.clone());
            (1e4 * moved / solid, said(&r), text)
        };
        let (at_surface, none, _) = run(0.0);
        assert_eq!(none, None);
        for deep in [0.5, 1.0] {
            let (real, said, text) = run(deep);
            // Against a wall with the same rest of the error, that ends at the surface.
            let strip = 100.0 * (real / at_surface - 1.0);
            let said = said.unwrap();
            println!(
                "LEAN {w:?}, {deep} deep: {:+.1} %, of that the strip {strip:.1}, says {said:.1}",
                real - 100.0
            );
            assert!((said - strip).abs() < 0.3 * strip, "{w:?}: {said}, {strip}");
            assert!(said < real - 100.0);
            assert!(text.unwrap().contains("The sheet leans"));
        }
        assert_eq!(run(1.5).1, None);
    }
}

/// Straight middles of a profile in X and Z, as [x, z] to [x, z].
type Lines = &'static [[[f64; 2]; 2]];

const PROFILES: [(&str, Lines); 5] = [
    (
        "T",
        &[[[-50.0, 0.0], [50.0, 0.0]], [[0.0, 0.0], [0.0, 100.0]]],
    ),
    (
        "U",
        &[
            [[-40.0, 0.0], [40.0, 0.0]],
            [[-40.0, 0.0], [-40.0, 60.0]],
            [[40.0, 0.0], [40.0, 60.0]],
        ],
    ),
    (
        "Ribs",
        &[
            [[-90.0, 0.0], [90.0, 0.0]],
            [[-60.0, 0.0], [-60.0, 30.0]],
            [[0.0, 0.0], [0.0, 30.0]],
            [[60.0, 0.0], [60.0, 30.0]],
        ],
    ),
    (
        "Box",
        &[
            [[-40.0, 0.0], [40.0, 0.0]],
            [[40.0, 0.0], [40.0, 60.0]],
            [[40.0, 60.0], [-40.0, 60.0]],
            [[-40.0, 60.0], [-40.0, 0.0]],
        ],
    ),
    ("Plate", &[[[-50.0, 0.0], [50.0, 0.0]]]),
];

/// A profile of sheets `t` thick, cast into a block at y = 0, `long`, and pushed at its end: the mean movement there that way.
fn cast_profile(
    lines: Lines,
    t: f64,
    long: f64,
    deep: Option<f64>,
    size: f64,
    draft: bool,
    push: Point,
) -> (f64, RunResults) {
    let m = Model::new();
    m.mesh(|s| {
        s.element = ElementOrder::Quadratic;
        s.size = MeshSize::Value { size };
        s.draft_shells = draft;
    });
    let block = "Box(1) = {-130,-40,-60, 260,40,200};";
    let end = |x: Point| x[1] > long - 1e-3;
    let (block, top) = match deep {
        None => {
            let mut script = format!("{block}\n");
            for (i, [a, b]) in lines.iter().enumerate() {
                let lo = [0, 1].map(|k| a[k].min(b[k]) - t / 2.0);
                let w = [0, 1].map(|k| (a[k] - b[k]).abs() + t);
                script += &format!(
                    "Box({}) = {{{},-10,{}, {},{},{}}};\n",
                    i + 2,
                    lo[0],
                    lo[1],
                    w[0],
                    long + 10.0,
                    w[1]
                );
            }
            script += "BooleanUnion{ Volume{1}; Delete; }{ Volume{2:";
            script += &format!("{}}}; Delete; }}", lines.len() + 1);
            let p = m.solid("Block", &script);
            (p, m.faces(p, |f| f.centroid.y > long - 1e-3))
        }
        Some(deep) => {
            let p = m.solid("Block", block);
            let (mut script, mut out) = (String::new(), String::new());
            for (i, [a, b]) in lines.iter().enumerate() {
                let (k, y) = (2 * i, -deep * t);
                script += &format!(
                    "Point({}) = {{{},{y},{}}}; Point({}) = {{{},{y},{}}}; Line({}) = {{{},{}}};\n",
                    k + 1,
                    a[0],
                    a[1],
                    k + 2,
                    b[0],
                    b[1],
                    i + 1,
                    k + 1,
                    k + 2
                );
                out += &format!("Extrude {{0,{},0}} {{ Curve{{{}}}; }}\n", long - y, i + 1);
            }
            script += &out;
            script += "BooleanFragments{ Surface{:}; Delete; }{}";
            let w = m.surface("Profile", &script, t);
            (p, m.edges(w, end))
        }
    };
    m.fix(
        m.faces(block, |f| f.centroid.y < -39.99),
        FixtureKind::Fixed,
    );
    m.force(top, push);
    let r = m.run();
    let size = norm(push);
    let on: Vec<f64> = (r.mesh.nodes.iter().zip(&r.displacement))
        .filter(|(x, _)| end(**x))
        .map(|(_, u)| dot3(*u, push) / size)
        .collect();
    (on.iter().sum::<f64>() / on.len() as f64, r)
}

/// How far the end of the profiles of [`PROFILES`] moves as a solid (µm, Tet10 of 5 mm), 6 thick and 100 long, with 100 N down and
/// sideways: `table_of_profiles`.
const SOLID_PROFILES: [[f64; 2]; 5] = [
    [1.0781, 5.2579],
    [0.9098, 2.6872],
    [1.5181, 0.3440],
    [0.6645, 0.3658],
    [82.311, 0.0],
];

const DOWN: Point = [0.0, 0.0, -100.0];
const SIDEWAYS: Point = [100.0, 0.0, 0.0];

#[test]
#[ignore = "the solids of `SOLID_PROFILES`"]
fn table_of_profiles() {
    if !gmsh() {
        return;
    }
    for (name, lines) in PROFILES {
        for push in [DOWN, SIDEWAYS] {
            let (moved, _) = cast_profile(lines, 6.0, 100.0, None, 5.0, false, push);
            println!("{name} {push:?}: {:.4}", 1e3 * moved);
        }
    }
}

/// Where sheets cross, each stops the other one from bending in the strip, and with large elements the moments along the edge jump. The strip
/// adds 2 to 9 % to these profiles. So there is no note, with elements of any size. (There were some of 17 to 100 %.)
#[test]
fn profiles_that_are_cast_in() {
    if !gmsh() {
        return;
    }
    let mut wrong = Vec::new();
    for ((name, lines), solid) in PROFILES.into_iter().zip(SOLID_PROFILES) {
        // The plate alone only down.
        for (push, solid) in [DOWN, SIDEWAYS]
            .into_iter()
            .zip(solid)
            .filter(|x| x.1 > 0.0)
        {
            for (size, draft) in [
                (50.0, false),
                (25.0, false),
                (12.0, false),
                (8.0, false),
                (50.0, true),
                (12.0, true),
            ] {
                let run = |deep| cast_profile(lines, 6.0, 100.0, Some(deep), size, draft, push);
                let at_surface = run(0.0).0;
                let (moved, r) = run(0.5);
                let strip = 100.0 * (moved / at_surface - 1.0);
                let said = said(&r);
                println!(
                    "PROFILE {name} {push:?}, {size} draft {draft}: {:+.1} %, of that the strip {strip:.1}, says {said:.1?}",
                    100.0 * (1e3 * moved / solid - 1.0)
                );
                if said.is_some() {
                    wrong.push((name, push, size, draft, strip, said));
                }
            }
        }
    }
    for size in [50.0, 35.0, 20.0, 10.0] {
        for draft in [false, true] {
            if let Some(said) = said(&reviewed_tee(size, draft)) {
                wrong.push(("T of the review", DOWN, size, draft, 0.0, Some(said)));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A quarter of a round wall, radius 60, 8 thick and 60 high, pushed at its upper edge.
fn quarter(deep: Option<f64>, faces: usize, size: f64, push: Point) -> (f64, RunResults) {
    let m = Model::new();
    m.mesh(|s| {
        s.element = ElementOrder::Quadratic;
        s.size = MeshSize::Value { size };
        s.curvature = Some(32);
    });
    let block = "Box(1) = {-20,-20,-40, 110,110,40};";
    let top = |z: f64| z > 60.0 - 1e-3;
    let (block, top_of) = match deep {
        None => {
            let p = m.solid("Block", &format!("{block}\nCylinder(2) = {{0,0,-10, 0,0,70, 64, Pi/2}}; Cylinder(3) = {{0,0,-10, 0,0,70, 56, Pi/2}};
BooleanDifference(4) = {{ Volume{{2}}; Delete; }}{{ Volume{{3}}; Delete; }}; BooleanUnion{{ Volume{{1}}; Delete; }}{{ Volume{{4}}; Delete; }}"));
            (p, m.faces(p, |f| top(f.centroid.z)))
        }
        Some(deep) => {
            let p = m.solid("Block", block);
            let z = -8.0 * deep;
            let mut script = String::new();
            for i in 1..=faces {
                let at = |i: usize| i as f64 / faces as f64 * std::f64::consts::FRAC_PI_2;
                script += &format!("Circle({i}) = {{0,0,{z}, 60, {}, {}}};\n", at(i - 1), at(i));
            }
            script += &format!(
                "BooleanFragments{{ Curve{{:}}; Delete; }}{{}}\nExtrude {{0,0,{}}} {{ Curve{{:}}; }}",
                60.0 - z
            );
            let w = m.surface("Wall", &script, 8.0);
            assert_eq!(m.project().part(w).unwrap().faces.len(), faces);
            (p, m.edges(w, |x| top(x[2])))
        }
    };
    m.fix(
        m.faces(block, |f| f.centroid.z < -39.99),
        FixtureKind::Fixed,
    );
    m.force(top_of, push);
    let r = m.run();
    let long = norm(push);
    let on: Vec<f64> = (r.mesh.nodes.iter().zip(&r.displacement))
        .filter(|(x, _)| top(x[2]))
        .map(|(_, u)| dot3(*u, push) / long)
        .collect();
    (on.iter().sum::<f64>() / on.len() as f64, r)
}

/// A round wall carries a push mostly by pull and shear in its plane, which the strip has too. Solids with 4 mm: 2.5455 and 0.5409 µm.
#[test]
fn a_quarter_of_a_round_wall() {
    if !gmsh() {
        return;
    }
    for (push, solid) in [([70.0, 70.0, 0.0], 2.5455), ([70.0, -70.0, 0.0], 0.5409)] {
        for faces in [1, 3, 6] {
            for deep in [0.0, 0.5, 1.0, 1.5] {
                let (moved, r) = quarter(Some(deep), faces, 8.0, push);
                let (real, said) = (100.0 * (1e3 * moved / solid - 1.0), said(&r));
                println!(
                    "QUARTER {push:?}, {faces} faces, {deep} deep: {real:+.1} %, says {said:.1?}"
                );
                match said {
                    Some(said) => assert!((said - real).abs() < 0.25 * real),
                    None => assert!(real < 11.0),
                }
            }
        }
    }
}

#[test]
#[ignore = "the solids of `a_quarter_of_a_round_wall`"]
fn table_of_quarters() {
    if !gmsh() {
        return;
    }
    for push in [[70.0, 70.0, 0.0], [70.0, -70.0, 0.0]] {
        println!("{push:?}: {:.4}", 1e3 * quarter(None, 1, 4.0, push).0);
    }
}

/// The case of the review: a T whose web goes on above the block, 100 N down on the end of the line where its sheets meet.
fn reviewed_tee(size: f64, draft: bool) -> RunResults {
    let m = Model::new();
    m.mesh(|s| {
        s.element = ElementOrder::Quadratic;
        s.size = MeshSize::Value { size };
        s.draft_shells = draft;
    });
    let block = m.solid("Block", "Box(1) = {-110,-40,-30, 220,40,60};");
    let script = "Rectangle(1) = {-50,-6,0, 100,106}; Point(101) = {0,-6,0}; Point(102) = {0,100,0}; Line(101) = {101,102};
Extrude {0,0,100} { Curve{101}; }\nBooleanFragments{ Surface{:}; Delete; }{}";
    let p = m.surface("Tee", script, 6.0);
    m.fix(
        m.faces(block, |f| f.centroid.y < -39.99),
        FixtureKind::Fixed,
    );
    m.force(
        m.edges(p, |x| x[1] > 99.99 && x[0].abs() < 1e-3),
        [0.0, 0.0, -100.0],
    );
    m.run()
}

/// Another block far away that nothing connects with the wall: moved by a fixture, or loaded with far more work than the wall has. The
/// note on the wall stays as it is. A bolt or a joint between them would connect them.
#[test]
fn a_block_far_away_changes_nothing() {
    if !gmsh() {
        return;
    }
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Far {
        None,
        Moved,
        Loaded,
        /// Moved, and connected by a spring.
        Linked,
    }
    let run = |far: Far| {
        let m = Model::new();
        m.size(10.0);
        let block = m.solid("Block", "Box(1) = {-50,0,-40, 100,100,40};");
        let script = "Point(1) = {0,10,-10}; Point(2) = {0,90,-10}; Line(1) = {1,2};\nExtrude {0,0,70} { Curve{1}; }";
        let w = m.surface("Wall", script, 10.0);
        m.fix(
            m.faces(block, |f| f.centroid.z < -39.99),
            FixtureKind::Fixed,
        );
        m.force(m.edges(w, |x| x[2] > 59.99), [100.0, 0.0, 0.0]);
        if far != Far::None {
            let other = m.solid("Far", "Box(1) = {500,0,0, 20,20,100};");
            let moved = |x| FixtureKind::Displacement {
                x: Some(x),
                y: Some(0.0),
                z: Some(0.0),
                system: None,
            };
            // The linked one is moved as a whole.
            let base = m.faces(other, |f| f.centroid.z < 1e-3);
            m.fix(base, moved(if far == Far::Linked { 0.01 } else { 0.0 }));
            let top = m.faces(other, |f| f.centroid.z > 99.99);
            if far == Far::Loaded {
                m.force(top.clone(), [20_000.0, 0.0, 0.0]);
            } else if far == Far::Moved {
                m.fix(top.clone(), moved(1.0));
            }
            if far == Far::Linked {
                m.ok(Command::AddConnector {
                    study: m.study,
                    name: "Spring".into(),
                    kind: ConnectorKind::Spring(Spring {
                        a: top,
                        b: Some(m.faces(block, |f| f.centroid.x > 49.99)),
                        stiffness: 1.0,
                        sideways_stiffness: 0.0,
                        turning_stiffness: 0.0,
                        start_force: 0.0,
                        direction: None,
                    }),
                });
            }
        }
        let r = m.run();
        said(&r);
        thin(&r).sunk_sheets.first().cloned().unwrap()
    };
    let alone = run(Far::None);
    println!("{}", alone.text);
    for far in [Far::Moved, Far::Loaded] {
        let with = run(far);
        println!(
            "FAR {far:?}: {:.6} instead of {:.6}",
            with.share, alone.share
        );
        assert_eq!(with.text, alone.text, "{far:?}");
        // Gmsh makes a slightly different mesh of the block beside another one.
        near("share", with.share, alone.share, 0.5);
    }
    assert!(
        run(Far::Linked)
            .text
            .contains("A fixture gives a movement here")
    );
}

/// The wall of 60 × 10 drawn as several faces side by side is one smooth sheet, so the note is the same. (With six and eight there was
/// none.) High quality one thickness deep, draft elements half a thickness.
#[test]
fn a_wall_of_several_faces() {
    if !gmsh() {
        return;
    }
    let run = |faces: usize, deep: f64, draft: bool| {
        let m = Model::new();
        m.size(8.0);
        m.mesh(|s| s.draft_shells = draft);
        let block = m.solid("Block", "Box(1) = {-50,0,-40, 100,100,40};");
        let (z, long) = (-10.0 * deep, 80.0 / faces as f64);
        let mut script = String::new();
        for i in 0..=faces {
            script += &format!("Point({}) = {{0,{},{z}}};\n", i + 1, 10.0 + i as f64 * long);
        }
        for i in 1..=faces {
            script += &format!("Line({i}) = {{{i},{}}};\n", i + 1);
        }
        script += &format!("Extrude {{0,0,{}}} {{ Curve{{1:{faces}}}; }}", 60.0 - z);
        let w = m.surface("Wall", &script, 10.0);
        assert_eq!(m.project().part(w).unwrap().faces.len(), faces);
        m.fix(
            m.faces(block, |f| f.centroid.z < -39.99),
            FixtureKind::Fixed,
        );
        m.force(m.edges(w, |x| x[2] > 59.99), [100.0, 0.0, 0.0]);
        let r = m.run();
        let top = (r.mesh.nodes.iter().zip(&r.displacement)).filter(|(x, _)| x[2] > 59.99);
        let on: Vec<f64> = top.map(|(_, u)| u[0]).collect();
        (on.iter().sum::<f64>() / on.len() as f64, said(&r))
    };
    let mut wrong = Vec::new();
    for (deep, draft) in [(1.0, false), (0.5, false), (0.5, true)] {
        for faces in [1, 2, 3, 4, 6, 8, 12] {
            let strip = 100.0 * (run(faces, deep, draft).0 / run(faces, 0.0, draft).0 - 1.0);
            let said = run(faces, deep, draft).1;
            println!(
                "FACES {faces}, {deep} deep, draft {draft}: the strip {strip:.1} %, says {said:.1?}"
            );
            if said.is_none_or(|s| (s - strip).abs() > 0.3 * strip) {
                wrong.push((faces, deep, draft, strip, said));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// The wall of 60 × 10 in one block, or in two that touch at y = 50. `free`: without the joints of its upright ends. How far its upper edge
/// moves, and the note.
fn in_blocks(two: bool, free: bool, deep: f64, size: f64, draft: bool) -> (f64, Option<f64>) {
    let m = Model::new();
    m.size(size);
    m.mesh(|s| s.draft_shells = draft);
    let blocks = if two {
        vec![
            m.solid("Left", "Box(1) = {-50,0,-40, 100,50,40};"),
            m.solid("Right", "Box(1) = {-50,50,-40, 100,50,40};"),
        ]
    } else {
        vec![m.solid("Block", "Box(1) = {-50,0,-40, 100,100,40};")]
    };
    let z = -10.0 * deep;
    let script = format!(
        "Point(1) = {{0,10,{z}}}; Point(2) = {{0,90,{z}}}; Line(1) = {{1,2}};
Extrude {{0,0,{}}} {{ Curve{{1}}; }}",
        60.0 - z
    );
    let w = m.surface("Wall", &script, 10.0);
    for b in blocks {
        m.fix(m.faces(b, |f| f.centroid.z < -39.99), FixtureKind::Fixed);
    }
    m.force(m.edges(w, |x| x[2] > 59.99), [100.0, 0.0, 0.0]);
    let mut r = m.run();
    if free {
        let ends = m.joints();
        let ends = ends
            .iter()
            .filter(|j| ["edge 1 ", "edge 3 "].iter().any(|e| j.name.contains(e)));
        for j in ends {
            m.ok(Command::SetSuppressed {
                id: j.id.0,
                suppressed: true,
            });
        }
        r = m.run();
    }
    let top = (r.mesh.nodes.iter().zip(&r.displacement)).filter(|(x, _)| x[2] > 59.99);
    let on: Vec<f64> = top.map(|(_, u)| u[0]).collect();
    (on.iter().sum::<f64>() / on.len() as f64, said(&r))
}

/// Half a thickness deep the note is as for one block. From one thickness on the two upright ends of the wall are joined to the faces
/// where the blocks touch, so the wall moves far too little (a known limit), the strip does not bend, and there is no note. Without
/// these joints all is as with one block.
#[test]
fn a_wall_in_two_blocks() {
    if !gmsh() {
        return;
    }
    let mut wrong = Vec::new();
    for size in [8.0, 25.0] {
        for draft in [false, true] {
            for (deep, free) in [
                (0.5, false),
                (1.0, false),
                (1.0, true),
                (1.5, false),
                (2.0, false),
            ] {
                let one = in_blocks(false, false, deep, size, draft).0;
                let at_surface = in_blocks(true, false, 0.0, size, draft).0;
                let (moved, said) = in_blocks(true, free, deep, size, draft);
                let strip = 100.0 * (moved / at_surface - 1.0);
                let against_one = 100.0 * (moved / one - 1.0);
                println!(
                    "BLOCKS {size}, draft {draft}, {deep} deep, free ends {free}: the strip {strip:+.1} %, against one block {against_one:+.1} %, says {said:.1?}"
                );
                let fits = match said {
                    Some(said) => strip > 9.0 && (said - strip).abs() < 0.3 * strip,
                    // With 25 mm there are too few conditions in each block, and see the text of `super::sunk` on draft elements.
                    None => strip < 11.0 || size > 20.0 || draft && deep > 0.5,
                };
                if !fits || free && !draft && against_one.abs() > 5.0 {
                    wrong.push((size, draft, deep, free, strip, against_one, said));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A U with round corners of the middle radius `radius`, 80 wide and 60 high, cast into a block and pushed at its end.
#[derive(Clone, Copy, Debug)]
struct RoundU {
    radius: f64,
    thick: f64,
    long: f64,
}

impl RoundU {
    fn run(&self, deep: f64, size: f64, draft: bool, push: Point) -> (f64, Option<f64>) {
        let RoundU {
            radius: r,
            thick,
            long,
        } = *self;
        let m = Model::new();
        m.size(size);
        m.mesh(|s| s.draft_shells = draft);
        let block = m.solid("Block", "Box(1) = {-130,-40,-60, 260,40,200};");
        let (y, l) = (-deep * thick, 40.0);
        let points = [
            [-l, 60.0],
            [-l, r],
            [r - l, 0.0],
            [l - r, 0.0],
            [l, r],
            [l, 60.0],
            [r - l, r],
            [l - r, r],
        ];
        let mut script = String::new();
        for (i, [x, z]) in points.iter().enumerate() {
            script += &format!("Point({}) = {{{x},{y},{z}}};\n", i + 1);
        }
        script += &format!(
            "Line(1) = {{1,2}}; Circle(2) = {{2,7,3}}; Line(3) = {{3,4}}; Circle(4) = {{4,8,5}}; Line(5) = {{5,6}};
Extrude {{0,{},0}} {{ Curve{{1:5}}; }}",
            long - y
        );
        let w = m.surface("U", &script, thick);
        m.fix(
            m.faces(block, |f| f.centroid.y < -39.99),
            FixtureKind::Fixed,
        );
        let end = |x: Point| x[1] > long - 1e-3;
        m.force(m.edges(w, end), push);
        let r = m.run();
        let on: Vec<f64> = (r.mesh.nodes.iter().zip(&r.displacement))
            .filter(|(x, _)| end(**x))
            .map(|(_, u)| dot3(*u, push) / norm(push))
            .collect();
        (on.iter().sum::<f64>() / on.len() as f64, said(&r))
    }
}

/// The moment round a U cannot be followed by one straight line, so every flat and every round piece counts by itself, also a small
/// round one that has only two or three conditions.
#[test]
fn a_round_u_that_is_cast_in() {
    if !gmsh() {
        return;
    }
    let mut wrong = Vec::new();
    for (radius, thick, long) in [
        (10.0, 8.0, 25.0),
        (10.0, 6.0, 30.0),
        (25.0, 6.0, 30.0),
        (39.0, 6.0, 30.0),
    ] {
        let u = RoundU {
            radius,
            thick,
            long,
        };
        for push in [SIDEWAYS, DOWN] {
            for (size, draft) in [(8.0, false), (8.0, true)] {
                let at_surface = u.run(0.0, size, draft, push).0;
                for deep in if draft { vec![0.5] } else { vec![0.5, 1.0] } {
                    let (moved, said) = u.run(deep, size, draft, push);
                    let strip = 100.0 * (moved / at_surface - 1.0);
                    println!(
                        "ROUND {u:?} {push:?}, draft {draft}, {deep} deep: the strip {strip:.1} %, says {said:.1?}"
                    );
                    // Known early note, accepted by the owner (2026-12-26): the strip adds 7.8 %, and the estimate is
                    // 10.07 % on Windows and 9.81 % on Linux, on both sides of the 10 % where notes start. Its number
                    // has to fit as all others.
                    let early = radius == 25.0 && push == DOWN && draft;
                    let fits = match said {
                        Some(said) => (strip > 9.0 || early) && (said - strip).abs() < 0.37 * strip,
                        None => strip < 11.0,
                    };
                    if !fits {
                        wrong.push((u, push, draft, deep, strip, said));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
