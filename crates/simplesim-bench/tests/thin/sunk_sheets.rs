//! Walls that go a little way into a solid block (issue #366): how much too far they move, and the note that tells it. The table for
//! docs/BENCHMARKS.md, section 19:
//!
//! `cargo test -p simplesim-bench --test thin -- --ignored --nocapture --test-threads=1 sunk_sheets`

use super::*;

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
            for deep in [0.0, 0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0] {
                let r = w.run(As::Sheet(deep, draft), Push::Aside);
                let real = 100.0 * (w.moved(&r) / solid - 1.0);
                let said = said(&r);
                println!("SUNK {w:?}, {deep} deep, draft {draft}: {real:+.1} %, says {said:.1?}");
                // Known gaps: 10 mm walls a quarter of their thickness deep (12.5 %), and draft elements in a sheet that is
                // held above its edge. There they bend too little, so nothing is said.
                let known = deep == 0.25 && w.thick == 10.0 || draft && deep > 0.5;
                // A known false alarm: 5.6 %, and the note says 11.
                let false_alarm = draft && deep == 0.25 && w.high == 30.0;
                let fits = match said {
                    Some(said) if false_alarm => said < 11.0,
                    Some(said) => real > 5.5 && (said - real).abs() < 0.3 * real + 3.0,
                    None => real < 12.0 || known,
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
