//! How much too soft folded and joined sheets are because the calculation bends each of them up to the middle
//! of the other one (issue #367): profiles of short sides against solids (Tet10), and the note that tells
//! it. The table for docs/BENCHMARKS.md, section 19:
//!
//! `cargo test -p simplesim-bench --test thin -- --ignored --nocapture --test-threads=1 sheet_corners`

use super::*;
use simplesim_core::thin_results::SheetCorners;

/// A place across the profile, (x, z).
type At = [f64; 2];

/// Which edge or face of the profile, by two corners of the solid and the same place on the middles.
#[derive(Clone, Copy)]
struct Side {
    solid: [At; 2],
    middle: [At; 2],
}

/// A profile in x and z, drawn along y. The flat sheets are `t` thick, the upright ones `tw`.
#[derive(Clone)]
struct Profile {
    name: String,
    t: f64,
    tw: f64,
    /// The solid: its outline and a hollow.
    outline: Vec<At>,
    hollow: Vec<At>,
    middles: Vec<[At; 2]>,
    held: Vec<Side>,
    pushed: Side,
    load: At,
    /// Sides of the solid to pick as sheets, by their two corners.
    picks: Vec<(&'static str, Vec<[At; 2]>)>,
}

/// Which model of it.
#[derive(Clone, Copy, PartialEq)]
enum As<'p> {
    /// Elements as large as the thinnest sheet times this.
    Solid(f64),
    Middles,
    Picked(&'p [[At; 2]]),
}

fn on(x: Point, [a, b]: [At; 2]) -> bool {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let share = ((x[0] - a[0]) * dx + (x[2] - a[1]) * dz) / (dx * dx + dz * dz).max(1e-12);
    let s = share.clamp(0.0, 1.0);
    (x[0] - a[0] - s * dx).hypot(x[2] - a[1] - s * dz) < 1e-3
}

fn halfway([a, b]: [At; 2]) -> At {
    [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])]
}

impl Profile {
    fn script(&self, long: f64) -> String {
        let mut s = String::new();
        let mut next = 1;
        let mut loops: Vec<String> = Vec::new();
        for o in [&self.outline, &self.hollow] {
            if o.is_empty() {
                continue;
            }
            let (first, n) = (next, o.len());
            for (i, [x, z]) in o.iter().enumerate() {
                s += &format!("Point({}) = {{{x},0,{z}}};\n", first + i);
            }
            for i in 0..n {
                let (a, b) = (first + i, first + (i + 1) % n);
                s += &format!("Line({a}) = {{{a},{b}}};\n");
            }
            s += &format!("Curve Loop({first}) = {{{first}:{}}};\n", first + n - 1);
            loops.push(first.to_string());
            next += n;
        }
        s + &format!(
            "Plane Surface(1) = {{{}}};\nExtrude {{0,{long},0}} {{ Surface{{1}}; }}\n",
            loops.join(",")
        )
    }

    fn middle_script(&self, long: f64) -> String {
        let mut s = String::new();
        for (i, p) in self.middles.iter().flatten().enumerate() {
            s += &format!("Point({}) = {{{},0,{}}};\n", i + 1, p[0], p[1]);
        }
        let lines = 1..=self.middles.len();
        for i in lines.clone() {
            s += &format!("Line({i}) = {{{},{}}};\n", 2 * i - 1, 2 * i);
        }
        for i in lines {
            s += &format!("Extrude {{0,{long},0}} {{ Curve{{{i}}}; }}\n");
        }
        s + "BooleanFragments{ Surface{:}; Delete; }{}\n"
    }

    /// The mean movement of the pushed side in the direction of the load, and the results.
    fn run(&self, made: As, long: f64) -> (f64, RunResults) {
        let m = Model::new();
        let solid = matches!(made, As::Solid(_));
        let part = match made {
            As::Middles => m.surface("Profile", &self.middle_script(long), self.t),
            _ => m.solid("Profile", &self.script(long)),
        };
        if let As::Picked(sides) = made {
            let faces = m.face_ids(part, |f| {
                (sides.iter()).any(|s| {
                    let c = halfway(*s);
                    (f.centroid.x - c[0]).hypot(f.centroid.z - c[1]) < 1e-3
                        && (f.centroid.y - 0.5 * long).abs() < 1e-3
                })
            });
            assert_eq!(faces.len(), sides.len());
            m.shell_of(part, &faces);
        }
        if !solid {
            let upright = |f: &&Face| f.normal.is_some_and(|n| n.x.abs() > 0.7);
            let p = m.project();
            let faces = &p.part(part).unwrap().faces;
            let upright: Vec<FaceId> = faces.iter().filter(upright).map(|f| f.id).collect();
            m.sheet(part, |f| {
                f.typed = Some(if upright.contains(&f.face) {
                    self.tw
                } else {
                    self.t
                });
            });
        }
        // A side of the profile as faces or edges of this model.
        let place = |side: &Side| {
            if made == As::Middles {
                side.middle
            } else {
                side.solid
            }
        };
        let target = |side: &Side| {
            let line = place(side);
            let wide = (line[1][0] - line[0][0]).hypot(line[1][1] - line[0][1]);
            let face = |f: &Face| {
                let c = halfway(line);
                (f.centroid.x - c[0]).hypot(f.centroid.z - c[1]) < 1e-3
                    && (f.centroid.y - 0.5 * long).abs() < 1e-3
            };
            if solid || wide > 2.0 * self.t.max(self.tw) {
                m.faces(part, face)
            } else {
                m.edges(part, |x| on(x, line))
            }
        };
        for side in &self.held {
            m.fix(target(side), FixtureKind::Fixed);
        }
        let push = target(&self.pushed);
        m.force(push, [self.load[0], 0.0, self.load[1]]);
        let thinnest = self.t.min(self.tw);
        m.mesh(|s| {
            (s.size, s.element) = match made {
                As::Solid(share) => (
                    MeshSize::Value {
                        size: share * thinnest,
                    },
                    ElementOrder::Quadratic,
                ),
                _ => (
                    MeshSize::Value {
                        size: 1.5 * thinnest,
                    },
                    s.element,
                ),
            };
        });
        let r = m.try_run().unwrap();
        solved(&r);
        let line = place(&self.pushed);
        let list: Vec<usize> = (0..r.mesh.nodes.len())
            .filter(|n| on(r.mesh.nodes[*n], line))
            .collect();
        assert!(!list.is_empty());
        let along = |n: &usize| {
            let u = r.displacement[*n];
            (u[0] * self.load[0] + u[2] * self.load[1]) / self.load[0].hypot(self.load[1])
        };
        (list.iter().map(along).sum::<f64>() / list.len() as f64, r)
    }

    /// How much more the sheets move than the solid (%), and what the program says.
    fn row(&self, long: f64, solid: f64) -> Vec<(f64, Option<SheetCorners>)> {
        let (want, _) = self.run(As::Solid(solid), long);
        let mut out = Vec::new();
        let mut line = format!("| {} |", self.name);
        let picks = self.picks.iter().map(|(name, p)| (*name, As::Picked(p)));
        for (name, made) in std::iter::once(("middles", As::Middles)).chain(picks) {
            let (got, r) = self.run(made, long);
            let off = 100.0 * (got / want - 1.0);
            let said = thin(&r).sheet_corners.first().cloned();
            line += &format!(
                " {name} {off:+.1}: {};",
                said.as_ref()
                    .map_or("nothing".into(), |s| format!("{:.0} %", 100.0 * s.share)),
            );
            out.push((off, said));
        }
        println!("{line}");
        out
    }

    fn down(mut self) -> Self {
        self.load = [0.0, -100.0];
        self.name += ", pushed down";
        self
    }
}

const ACROSS: At = [100.0, 0.0];

/// A flat sheet held at both ends, `2 f` long, and an upright one `h` high on its middle.
fn tee(h: f64, t: f64, tw: f64, f: f64) -> Profile {
    let (w, v) = (tw / 2.0, t / 2.0);
    let end = |x: f64| Side {
        solid: [[x, 0.0], [x, t]],
        middle: [[x, v]; 2],
    };
    Profile {
        name: format!("T {h} high, {tw} on {t} thick, {f} to each side"),
        t,
        tw,
        outline: vec![
            [-f, 0.0],
            [f, 0.0],
            [f, t],
            [w, t],
            [w, t + h],
            [-w, t + h],
            [-w, t],
            [-f, t],
        ],
        hollow: vec![],
        middles: vec![
            [[-f, v], [0.0, v]],
            [[0.0, v], [f, v]],
            [[0.0, v], [0.0, t + h]],
        ],
        held: vec![end(-f), end(f)],
        pushed: Side {
            solid: [[w, t + h], [-w, t + h]],
            middle: [[0.0, t + h]; 2],
        },
        load: ACROSS,
        picks: vec![("picked", vec![[[-f, 0.0], [f, 0.0]], [[w, t], [w, t + h]]])],
    }
}

/// A foot held at its end, and an upright.
fn angle(h: f64, t: f64, tw: f64, f: f64) -> Profile {
    let (w, v) = (tw / 2.0, t / 2.0);
    Profile {
        name: format!("Angle {h} high, {tw} on {t} thick, foot {f}"),
        t,
        tw,
        outline: vec![
            [-f, 0.0],
            [w, 0.0],
            [w, t + h],
            [-w, t + h],
            [-w, t],
            [-f, t],
        ],
        hollow: vec![],
        middles: vec![[[-f, v], [0.0, v]], [[0.0, v], [0.0, t + h]]],
        held: vec![Side {
            solid: [[-f, 0.0], [-f, t]],
            middle: [[-f, v]; 2],
        }],
        pushed: Side {
            solid: [[w, t + h], [-w, t + h]],
            middle: [[0.0, t + h]; 2],
        },
        load: ACROSS,
        picks: vec![
            (
                "outside",
                vec![[[-f, 0.0], [w, 0.0]], [[w, 0.0], [w, t + h]]],
            ),
            ("inside", vec![[[-w, t], [-f, t]], [[-w, t], [-w, t + h]]]),
        ],
    }
}

/// A foot held at its end, an upright with `h` between the flat sheets, and a flat sheet at the top to the other
/// side.
fn zed(h: f64, t: f64, tw: f64, f: f64) -> Profile {
    let (w, v) = (tw / 2.0, t / 2.0);
    let up = h + t;
    Profile {
        name: format!("Z {h} high, {tw} on {t} thick, {f} to each side"),
        t,
        tw,
        outline: vec![
            [-f, 0.0],
            [w, 0.0],
            [w, up],
            [f, up],
            [f, up + t],
            [-w, up + t],
            [-w, t],
            [-f, t],
        ],
        hollow: vec![],
        middles: vec![
            [[-f, v], [0.0, v]],
            [[0.0, v], [0.0, up + v]],
            [[0.0, up + v], [f, up + v]],
        ],
        held: vec![Side {
            solid: [[-f, 0.0], [-f, t]],
            middle: [[-f, v]; 2],
        }],
        pushed: Side {
            solid: [[f, up], [f, up + t]],
            middle: [[f, up + v]; 2],
        },
        load: ACROSS,
        picks: vec![(
            "one side",
            vec![
                [[-f, 0.0], [w, 0.0]],
                [[w, 0.0], [w, up]],
                [[w, up], [f, up]],
            ],
        )],
    }
}

/// `b` wide with uprights `h` high above its base, which is held on its lower face.
fn channel(h: f64, t: f64, tw: f64, b: f64) -> Profile {
    let (w, v) = (tw / 2.0, t / 2.0);
    let up = t + h;
    Profile {
        name: format!("Channel {h} high, {tw} on {t} thick, {b} wide, on its base"),
        t,
        tw,
        outline: vec![
            [0.0, 0.0],
            [b, 0.0],
            [b, up],
            [b - tw, up],
            [b - tw, t],
            [tw, t],
            [tw, up],
            [0.0, up],
        ],
        hollow: vec![],
        middles: vec![
            [[w, v], [b - w, v]],
            [[w, v], [w, up]],
            [[b - w, v], [b - w, up]],
        ],
        held: vec![Side {
            solid: [[0.0, 0.0], [b, 0.0]],
            middle: [[w, v], [b - w, v]],
        }],
        pushed: Side {
            solid: [[0.0, up], [tw, up]],
            middle: [[w, up]; 2],
        },
        load: ACROSS,
        picks: vec![(
            "outside",
            vec![
                [[0.0, 0.0], [b, 0.0]],
                [[b, 0.0], [b, up]],
                [[0.0, 0.0], [0.0, up]],
            ],
        )],
    }
}

/// A square tube, `h` high and `b` wide inside, on its lower face and pushed at the upper one.
fn tube(h: f64, t: f64, tw: f64, b: f64) -> Profile {
    let (w, v) = (tw / 2.0, t / 2.0);
    let (wide, high) = (b + 2.0 * tw, h + 2.0 * t);
    let [l, r, low, top] = [w, wide - w, v, high - v];
    Profile {
        name: format!("Tube {h} high and {b} wide inside, {tw} on {t} thick, on its base"),
        t,
        tw,
        outline: vec![[0.0, 0.0], [wide, 0.0], [wide, high], [0.0, high]],
        hollow: vec![
            [tw, t],
            [wide - tw, t],
            [wide - tw, high - t],
            [tw, high - t],
        ],
        middles: vec![
            [[l, low], [r, low]],
            [[r, low], [r, top]],
            [[r, top], [l, top]],
            [[l, top], [l, low]],
        ],
        held: vec![Side {
            solid: [[0.0, 0.0], [wide, 0.0]],
            middle: [[l, low], [r, low]],
        }],
        pushed: Side {
            solid: [[0.0, high], [wide, high]],
            middle: [[l, top], [r, top]],
        },
        load: ACROSS,
        picks: vec![(
            "outside",
            vec![
                [[0.0, 0.0], [wide, 0.0]],
                [[wide, 0.0], [wide, high]],
                [[0.0, high], [wide, high]],
                [[0.0, 0.0], [0.0, high]],
            ],
        )],
    }
}

/// Whether the note fits what the solid says: a number within a quarter of it (and 2 %), or both too little for
/// a note.
fn is_right((off, said): &(f64, Option<SheetCorners>)) -> bool {
    match said {
        Some(s) => (100.0 * s.share - off).abs() < 0.25 * off + 2.0,
        None => *off < 12.0,
    }
}

#[track_caller]
fn fits(what: &str, row: &(f64, Option<SheetCorners>)) {
    assert!(is_right(row), "{what}: {row:?}");
}

/// The T of [`tee`] as two parts in a joint: the upright one ends at the side of the flat one (`gap`: half the thickness
/// of that) or beyond it. How far it moves, and the note.
fn joined_tee(h: f64, t: f64, f: f64, gap: f64, long: f64) -> (f64, Option<SheetCorners>) {
    let m = Model::new();
    let flat = format!("Rectangle(1) = {{{},0,0, {},{long}, 0}};", -f, 2.0 * f);
    let flat = m.surface("Flat", &flat, t);
    let top = h + t / 2.0;
    let upright = format!(
        "Point(1) = {{0,0,{gap}}}; Point(2) = {{0,0,{top}}}; Line(1) = {{1,2}};
Extrude {{0,{long},0}} {{ Curve{{1}}; }}"
    );
    let upright = m.surface("Upright", &upright, t);
    m.fix(m.edges(flat, |x| x[0].abs() > f - 1e-6), FixtureKind::Fixed);
    let end = move |x: Point| x[2] > top - 1e-6;
    // As much on every mm as 100 N on 30 mm.
    m.force(m.edges(upright, end), [long / 0.3, 0.0, 0.0]);
    m.size(1.5 * t);
    let r = m.run();
    let list = (0..r.mesh.nodes.len()).filter(|n| end(r.mesh.nodes[*n]));
    let moved: Vec<f64> = list.map(|n| r.displacement[n][0]).collect();
    (
        moved.iter().sum::<f64>() / moved.len() as f64,
        thin(&r).sheet_corners.first().cloned(),
    )
}

/// Two parts in a joint, both in one note. The upright sheet is right if it is drawn to the side of the flat one.
#[test]
fn the_note_on_a_joint() {
    if !gmsh() {
        return;
    }
    // At the ends of a short joint the program joins the edges there too.
    let (want, _) = tee(20.0, 4.0, 4.0, 30.0).run(As::Solid(1.0), 30.0);
    for (gap, long) in [(2.0, 120.0), (0.5, 120.0), (0.5, 30.0), (0.0, 30.0)] {
        let (got, said) = joined_tee(20.0, 4.0, 30.0, gap, long);
        let row = (100.0 * (got / want - 1.0), said);
        println!("{gap}, {long}: {row:?}");
        fits("joined T", &row);
        assert_eq!(row.1.is_some(), gap < 1.0);
        if let Some(s) = row.1 {
            assert!(
                s.text
                    .starts_with("Parts 'Flat' and 'Upright': where the sheets meet")
            );
            assert_eq!(s.parts.len(), 2);
        }
    }
}

/// One case of every kind, 12 mm along the fold. A T of sheets in its middles is 20 % too soft and has a note; picked
/// on a solid it is right and has none, as have angles.
#[test]
fn the_note_on_corners_of_sheets() {
    if !gmsh() {
        return;
    }
    let run = |p: Profile| {
        let rows = p.row(12.0, 1.0);
        rows.iter().for_each(|r| fits(&p.name, r));
        rows
    };
    let tee = |h| tee(h, 4.0, 4.0, 30.0);
    let rows = run(tee(20.0));
    let said = rows[0].1.as_ref().expect("a note");
    println!("{}", said.text);
    assert!(said.text.contains("% too large"));
    assert!(
        said.text
            .starts_with("Part 'Profile': where the sheets meet")
    );
    assert!(rows[1].1.is_none());
    assert!(run(tube(20.0, 4.0, 4.0, 32.0))[1].1.is_some());
    assert!(
        run(angle(20.0, 4.0, 4.0, 30.0))
            .iter()
            .all(|r| r.1.is_none())
    );
    // Pushed along the upright the flat sheet bends, both ways of making it.
    run(tee(20.0).down());
    // What Simple mode shows, and the notes that the program prints.
    let (_, r) = tee(20.0).run(As::Middles, 12.0);
    let corners = &thin(&r).sheet_corners[0];
    assert!(r.mesh.notes.contains(&corners.text));
    assert!(
        thin(&r)
            .simple_mode_warnings()
            .contains(&corners.text.as_str())
    );
}

/// The width of a sheet goes to where the middles meet, also when the outside of the solid is picked: the sides of
/// this tube are 5 times as high as thick there, but 4 times between the middles.
#[test]
fn the_width_between_the_middles() {
    if !gmsh() {
        return;
    }
    let p = tube(12.0, 4.0, 4.0, 32.0);
    let picks = p.picks[0].1.clone();
    for made in [As::Middles, As::Picked(&picks)] {
        let (_, r) = p.run(made, 60.0);
        let short: Vec<f64> = (thin(&r).slenderness.iter())
            .filter(|s| s.across)
            .map(|s| s.ratio())
            .collect();
        assert_eq!(short.len(), 2);
        short.iter().for_each(|s| near("width", *s, 4.0, 0.1));
        let warned = thin(&r)
            .slenderness
            .iter()
            .filter_map(|s| s.warning.as_ref());
        let warned: Vec<&String> = warned.collect();
        assert!(
            warned.len() == 1 && warned[0].contains("only 4 times"),
            "{warned:?}"
        );
    }
}

/// The table of docs/BENCHMARKS.md, section 19.
#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes; nightly"]
fn table() {
    if !gmsh() {
        return;
    }
    let mut all: Vec<Profile> = Vec::new();
    for h in [12.0, 20.0, 28.0, 36.0, 48.0] {
        all.push(tee(h, 4.0, 4.0, 30.0));
        all.push(angle(h, 4.0, 4.0, 30.0));
        all.push(channel(h, 4.0, 4.0, 60.0));
        all.push(tube(h, 4.0, 4.0, 32.0));
    }
    for h in [20.0, 32.0] {
        for f in [20.0, 60.0] {
            all.push(tee(h, 4.0, 4.0, f));
            all.push(angle(h, 4.0, 4.0, f));
            all.push(zed(h, 4.0, 4.0, f));
            all.push(tube(h, 4.0, 4.0, f));
        }
        all.push(tee(h, 4.0, 4.0, 30.0).down());
        all.push(angle(h, 4.0, 4.0, 30.0).down());
        all.push(zed(h, 4.0, 4.0, 30.0).down());
        // Other thicknesses.
        for (t, tw) in [(4.0, 2.0), (4.0, 3.0), (3.0, 4.0), (2.0, 4.0), (6.0, 6.0)] {
            all.push(tee(h, t, tw, 30.0));
            all.push(angle(h, t, tw, 30.0));
            all.push(channel(h, t, tw, 60.0));
            all.push(tube(h, t, tw, 32.0));
        }
    }
    let mut wrong = Vec::new();
    for p in &all {
        for row in p.row(20.0, 0.8) {
            if !is_right(&row) {
                wrong.push(format!("{}: {row:?}", p.name));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Other shapes of two thicknesses, up to 8 on 3, that were not used for any number of the estimate; for
/// docs/BENCHMARKS.md, section 19.
#[test]
#[ignore = "a table of docs/BENCHMARKS.md, minutes; nightly"]
fn table_two_thicknesses() {
    if !gmsh() {
        return;
    }
    for p in [
        tee(30.0, 3.0, 8.0, 30.0),
        tee(30.0, 8.0, 3.0, 30.0),
        angle(30.0, 3.0, 8.0, 30.0),
        angle(30.0, 8.0, 3.0, 30.0),
        channel(30.0, 8.0, 3.0, 60.0),
        channel(30.0, 3.0, 8.0, 60.0),
        tube(30.0, 3.0, 8.0, 40.0),
        tube(30.0, 8.0, 3.0, 40.0),
        tube(30.0, 3.0, 6.0, 40.0),
        tube(30.0, 6.0, 3.0, 40.0),
        tee(30.0, 3.0, 8.0, 30.0).down(),
        angle(30.0, 3.0, 8.0, 30.0).down(),
    ] {
        for row in p.row(20.0, 0.8) {
            fits(&p.name, &row);
        }
    }
}
