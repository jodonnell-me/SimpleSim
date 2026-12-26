//! Folded sheets against solids (0.9.6, issue #368): how long the legs are when the picked faces are the
//! outside or the inside, and what holds a folded sheet on another part. docs/BENCHMARKS.md,
//! section 20, has the table, from
//!
//! ```text
//! cargo test -p simplesim-bench --test thin -- --ignored --nocapture --test-threads=1 folds::table
//! ```
//!
//! The solids are held at the same places as the sheets, with elements small enough that finer ones change
//! them by less than 1 %.

use super::holes::all_joints;
use super::*;
use simplesim_core::assembly::JointKind;

/// How a folded sheet is made.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Made {
    /// The solid itself, with elements of this size.
    Solid(f64),
    /// Surfaces in the middles.
    Middles(f64),
    /// The faces of the solid on the outside of the fold.
    Outside(f64),
    /// Those on the inside.
    Inside(f64),
}
use Made::*;

/// What holds the foot.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Held {
    /// The end of the foot.
    End,
    /// Its whole lower face.
    Face,
    /// It is on a block with this Young's modulus.
    Block(JointKind, f64),
}

/// A foot along x on z = 0 and an upright from the outside corner at the origin, 40 mm wide. The
/// lengths are those of the outside.
#[derive(Clone, Copy, Debug)]
struct Angle {
    foot: f64,
    upright: f64,
    /// Of the foot, of the upright.
    t: [f64; 2],
    /// Between the legs (degrees).
    angle: f64,
    held: Held,
    /// From where to where the block goes along x.
    block: [f64; 2],
    /// The thickness changes in a step at the fold and not where the backs of the legs meet.
    step: bool,
    /// Thicknesses for the sheets that are not those of the solid.
    typed: Option<[f64; 2]>,
}

const WIDE: f64 = 40.0;

impl Angle {
    fn new(upright: f64, t: f64, held: Held) -> Self {
        Self {
            foot: 40.0,
            upright,
            t: [t; 2],
            angle: 90.0,
            held,
            block: [-30.0, 70.0],
            step: false,
            typed: None,
        }
    }

    /// Along the upright, and square to it to the inside, both (x, z).
    fn axes(&self) -> [[f64; 2]; 2] {
        let (s, c) = self.angle.to_radians().sin_cos();
        [[c, s], [s, -c]]
    }

    /// The corner `share` of the thicknesses inside the outer one.
    fn corner(&self, share: f64) -> [f64; 2] {
        let (s, c) = self.angle.to_radians().sin_cos();
        let [a, b] = self.t.map(|t| t * share);
        [(b + a * c) / s, a]
    }

    fn end(&self, share: f64) -> [f64; 2] {
        let [u, m] = self.axes();
        std::array::from_fn(|k| self.upright * u[k] + share * self.t[1] * m[k])
    }

    /// The mean movement of the end of the upright under a force (N), across and along the upright.
    fn moved(&self, made: Made, across: f64, along: f64) -> [f64; 2] {
        let Some((r, part)) = self.run(made, across, along) else {
            return [f64::NAN; 2];
        };
        let [u, inside] = self.axes();
        let at_end = |x: Point| x[0] * u[0] + x[2] * u[1] > self.upright - 1e-4;
        let own = r.mesh.parts.iter().find(|p| p.keys.part == part);
        let list: Vec<usize> = (own.map_or(0..r.mesh.nodes.len(), |p| p.nodes.clone()))
            .filter(|n| at_end(r.mesh.nodes[*n]))
            .collect();
        let mean = |d: [f64; 2]| {
            let sum: f64 = (list.iter())
                .map(|n| r.displacement[*n][0] * d[0] + r.displacement[*n][2] * d[1])
                .sum();
            sum / list.len() as f64
        };
        [mean(inside), mean(u)]
    }

    /// The results, and the part. Nothing if the angle does not lie on its block.
    fn run(&self, made: Made, across: f64, along: f64) -> Option<(RunResults, PartId)> {
        let m = Model::new();
        let point = |i: usize, [x, z]: [f64; 2]| format!("Point({i}) = {{{x},0,{z}}};\n");
        let extrude = |what: &str| format!("Extrude {{0,{WIDE},0}} {{ {what} }}\n");
        let [u, inside] = self.axes();
        let normal_is = |f: &Face, n: [f64; 2]| {
            f.kind == FaceKind::Plane && f.normal.is_some_and(|v| v.x * n[0] + v.z * n[1] > 0.999)
        };
        let part = if let Middles(_) = made {
            let mut s = point(1, [self.foot, self.t[0] / 2.0]);
            s += &(point(2, self.corner(0.5)) + &point(3, self.end(0.5)));
            s += "Line(1) = {1,2}; Line(2) = {2,3};\n";
            s += &extrude("Curve{1}; Curve{2};");
            let part = m.surface("Angle", &s, self.t[0]);
            let foot = m.face_ids(part, |f| (f.centroid.z - self.t[0] / 2.0).abs() < 1e-6);
            m.sheet(part, |f| {
                if !foot.contains(&f.face) {
                    f.typed = Some(self.t[1]);
                }
            });
            part
        } else {
            let [a, b] = self.t;
            let mut corners = vec![[0.0; 2], [self.foot, 0.0], [self.foot, a]];
            if !self.step {
                corners.push(self.corner(1.0));
            } else if a > b {
                // The end of the foot is upright, and the thinner leg begins on it.
                corners.extend([[0.0, a], [0.0, b / inside[1]]]);
            } else {
                // The end of the other leg is square to it, and the foot begins on that.
                corners.extend([a / inside[1], b].map(|r| inside.map(|v| r * v)));
            }
            corners.extend([self.end(1.0), self.end(0.0)]);
            let mut s: String = (corners.iter().enumerate())
                .map(|(i, c)| point(i + 1, *c))
                .collect();
            let n = corners.len();
            for i in 1..=n {
                s += &format!("Line({i}) = {{{i},{}}};\n", i % n + 1);
            }
            s += &format!("Curve Loop(1) = {{1:{n}}}; Plane Surface(1) = {{1}};\n");
            s += &extrude("Surface{1};");
            let part = m.solid("Angle", &s);
            let sign = match made {
                Outside(_) => -1.0,
                Inside(_) => 1.0,
                _ => 0.0,
            };
            if sign != 0.0 {
                let picked = m.face_ids(part, |f| {
                    // Not the ends of the legs.
                    let x = [f.centroid.x, f.centroid.z];
                    let end = |at: [f64; 2]| (x[0] - at[0]).hypot(x[1] - at[1]) < 1e-6;
                    !end(self.end(0.5))
                        && !end([self.foot, self.t[0] / 2.0])
                        && (normal_is(f, [0.0, sign]) || normal_is(f, inside.map(|v| sign * v)))
                });
                assert_eq!(picked.len(), 2);
                m.shell_of(part, &picked);
                // Measured where the angle leaves enough of the other side below the picked one.
                let foot = m.face_ids(part, |f| {
                    f.normal.is_some_and(|n| n.z.abs() > 0.9999) && f.centroid.x > 1.0
                });
                m.sheet(part, |f| {
                    let t = self.typed.unwrap_or(self.t);
                    f.typed = Some(t[usize::from(!foot.contains(&f.face))]);
                });
            }
            part
        };
        let solid = matches!(made, Solid(_));
        let at_end = |x: Point| x[0] * u[0] + x[2] * u[1] > self.upright - 1e-4;
        let at_foot = |x: Point| x[0] > self.foot - 1e-4;
        let side = |on: &dyn Fn(Point) -> bool| match solid {
            true => m.faces(part, |f| on(f.centroid.to_array())),
            false => m.edges(part, on),
        };
        let size = match made {
            Solid(s) | Middles(s) | Outside(s) | Inside(s) => s,
        };
        let mut finer = None;
        let mut lies = true;
        match self.held {
            Held::End => {
                m.fix(side(&at_foot), FixtureKind::Fixed);
            }
            Held::Face => {
                let foot = m.faces(part, |f| {
                    f.normal.is_some_and(|n| n.z.abs() > 0.999)
                        && f.centroid.x > 1.0
                        && match made {
                            Solid(_) => f.centroid.z.abs() < 1e-6,
                            _ => f.centroid.z < self.t[0] + 1e-6,
                        }
                });
                m.fix(foot, FixtureKind::Fixed);
            }
            Held::Block(kind, e) => {
                let [from, to] = self.block;
                let script = format!(
                    "Box(1) = {{{from},-10,-20, {},{},20}};",
                    to - from,
                    WIDE + 20.0
                );
                let block = m.solid("Block", &script);
                if e != E {
                    let soft = m.material("Block", e, NU);
                    m.ok(Command::SetPartMaterial {
                        study: m.study,
                        orientation: None,
                        part: block,
                        material: Some(soft),
                    });
                }
                m.fix(m.faces(block, |f| f.centroid.z < -19.9), FixtureKind::Fixed);
                all_joints(&m, kind);
                lies = m.joints().len() == 1;
                if kind == JointKind::Sliding {
                    // Only what the joint leaves free.
                    m.hold(side(&at_foot), [true, true, false]);
                }
                finer = solid.then(|| m.faces(part, |f| f.centroid.z.abs() < 1e-6));
            }
        }
        let f = [0, 1].map(|k| across * inside[k] + along * u[k]);
        m.force(side(&at_end), [f[0], 0.0, f[1]]);
        m.mesh(|s| {
            s.size = MeshSize::Value {
                size: if finer.is_some() { 2.5 * size } else { size },
            };
            s.element = ElementOrder::Quadratic;
            if let Some(target) = &finer {
                for target in [target.clone(), m.faces(part, |_| true)] {
                    s.controls.push(MeshControl {
                        region: MeshRegion::Target { target },
                        size,
                        growth: 1.3,
                    });
                }
            }
        });
        if !lies {
            // The search leaves out what is very narrow, and the run says what is wrong.
            println!(
                "@@ no joint found, {made:?}, block {:?}: {}",
                self.block,
                m.refused()
            );
            return None;
        }
        let r = m.try_run().unwrap();
        solved(&r);
        Some((r, part))
    }
}

/// How much more the sheets move than the solid (%).
fn off(what: &str, a: &Angle, solid: f64, sizes: &[f64], load: [f64; 2]) -> Vec<[f64; 3]> {
    let k = usize::from(load[0] == 0.0);
    let want = a.moved(Solid(solid), load[0], load[1])[k];
    let mut out = Vec::new();
    for size in sizes {
        let moved = |made: Made| 100.0 * (a.moved(made, load[0], load[1])[k] / want - 1.0);
        let middles = moved(Middles(*size));
        // The program does not take faces of an acute angle: they look like two sides of one sheet.
        let picked = |made| if a.angle < 90.0 { middles } else { moved(made) };
        let got = [middles, picked(Outside(*size)), picked(Inside(*size))];
        println!(
            "@@ {what} size {size}: solid {want:.5e}, middles {:+.1}, outside {:+.1}, inside {:+.1} %",
            got[0], got[1], got[2]
        );
        out.push(got);
    }
    out
}

const GLUED: Held = Held::Block(JointKind::Bonded, E);

/// The legs end where the middles meet: the same from surfaces in the middles and from faces picked on
/// either side, and near the solid.
#[test]
fn legs_end_where_the_middles_meet() {
    if !gmsh() {
        return;
    }
    for held in [Held::Face, Held::End] {
        let a = Angle::new(40.0, 3.0, held);
        for got in off(&format!("{held:?}"), &a, 1.5, &[5.0], [100.0, 0.0]) {
            for x in got {
                assert!(x.abs() < 5.0, "{got:?}");
                assert!((x - got[0]).abs() < 0.5, "{got:?}");
            }
        }
    }
}

/// The joint of a foot goes on to the outside of the upright.
#[test]
fn a_foot_on_a_block() {
    if !gmsh() {
        return;
    }
    for kind in [JointKind::Bonded, JointKind::Sliding] {
        let a = Angle::new(40.0, 3.0, Held::Block(kind, E));
        for got in off(&format!("{kind:?}"), &a, 1.5, &[5.0], [100.0, 0.0]) {
            for x in got {
                assert!(x.abs() < 5.0, "{got:?}");
                assert!((x - got[0]).abs() < 1.0, "{got:?}");
            }
        }
    }
}

/// Where the block goes along x, so that the foot (x = 0 to 40) is on it with a part of its corner only.
const ENDS: [[f64; 2]; 11] = [
    [-30.0, 0.1],
    [-30.0, 0.5],
    [-30.0, 1.0],
    [-30.0, 1.5],
    [-30.0, 2.0],
    [-30.0, 2.5],
    [-30.0, 2.9],
    [-30.0, 3.0],
    [-30.0, 3.1],
    [-30.0, 4.0],
    [-30.0, 5.0],
];
const STARTS: [[f64; 2]; 8] = [
    [-1.0, 70.0],
    [1.0, 70.0],
    [2.0, 70.0],
    [2.5, 70.0],
    [2.9, 70.0],
    [3.0, 70.0],
    [3.1, 70.0],
    [5.0, 70.0],
];

fn on_a_part_of(blocks: &[[f64; 2]]) {
    if !gmsh() {
        return;
    }
    for block in blocks {
        let a = Angle {
            block: *block,
            ..Angle::new(40.0, 3.0, GLUED)
        };
        let what = format!("Bonded, block {block:?}");
        let got = off(&what, &a, 1.5, &[2.5, 5.0], ACROSS);
        // Less than three quarters of the corner on the block has a note. NaN: no joint, which the run says.
        let most = if block[1] < 2.2 { 25.0 } else { 11.0 };
        for x in got.iter().flatten().filter(|x| !x.is_nan()) {
            assert!(x.abs() < most, "{block:?}: {got:?}");
        }
    }
}

#[test]
#[ignore = "a table, some minutes"]
fn table_ends() {
    on_a_part_of(&ENDS);
}

#[test]
#[ignore = "a table, some minutes"]
fn table_starts() {
    on_a_part_of(&STARTS);
}

/// Gentle folds between two thicknesses, from a corner to a flat sheet: (thicknesses, step).
fn gentle(held: Held, t: [f64; 2], step: bool, angles: &[f64]) {
    if !gmsh() {
        return;
    }
    for angle in angles {
        let a = Angle {
            t,
            angle: *angle,
            step,
            ..Angle::new(40.0, 3.0, held)
        };
        let what = format!("{held:?} t {t:?} at {angle}, step {step}");
        // The force on the end acts in its middle, and there is no other side to pick at a step.
        let want = a.moved(Solid(1.5), 100.0, 0.0)[0];
        let made: &[Made] = match step {
            true => &[Outside(2.5), Outside(8.0)],
            false => &[Middles(2.5), Outside(2.5), Inside(2.5), Outside(8.0)],
        };
        let mut text = Vec::new();
        for m in made {
            let off = 100.0 * (a.moved(*m, 100.0, 0.0)[0] / want - 1.0);
            text.push(format!("{m:?} {off:+.1}"));
            // Drawn middles, and a thin sheet on a block that goes on thicker, have a note.
            let told = matches!(m, Middles(_)) || step && held != Held::End;
            assert!(told || off.abs() < 10.0, "{what}: {m:?} {off}");
        }
        println!("@@ {what}: solid {want:.5e}, {} %", text.join(", "));
    }
}

const GENTLE: [f64; 9] = [
    140.0, 150.0, 155.0, 158.0, 160.0, 162.0, 166.0, 170.0, 175.0,
];
const STEPS: [f64; 6] = [150.0, 160.0, 165.0, 170.0, 175.0, 180.0];

/// Legs of the same thickness: what the joint holds below the fold goes to nothing.
#[test]
#[ignore = "a table, some minutes"]
fn table_gentle_equal() {
    let angles = [165.0, 170.0, 172.0, 173.0, 174.0, 175.0, 176.0];
    gentle(GLUED, [3.0; 2], false, &angles);
}

#[test]
#[ignore = "a table, some minutes"]
fn table_gentle_end() {
    gentle(Held::End, [6.0, 3.0], false, &GENTLE);
    gentle(Held::End, [3.0, 6.0], false, &GENTLE);
}

#[test]
#[ignore = "a table, some minutes"]
fn table_gentle_glued_thick_foot() {
    gentle(GLUED, [6.0, 3.0], false, &GENTLE);
}

#[test]
#[ignore = "a table, some minutes"]
fn table_gentle_glued_thin_foot() {
    gentle(GLUED, [3.0, 6.0], false, &GENTLE);
}

/// Sheets of 6 and 3 mm that meet at a gentle fold. The solid is a wedge there, some thicknesses long, and
/// so are the sheets.
#[test]
fn gentle_folds_between_two_thicknesses() {
    if !gmsh() {
        return;
    }
    for (t, angle) in [
        ([6.0, 3.0], 170.0),
        ([3.0, 6.0], 170.0),
        ([3.0, 6.0], 160.0),
    ] {
        let a = Angle {
            t,
            angle,
            ..Angle::new(40.0, 3.0, Held::End)
        };
        let [middles, outside, inside] =
            off(&format!("{t:?} at {angle}"), &a, 2.5, &[5.0], ACROSS)[0];
        assert!(middles.abs() < 15.0, "{middles}");
        assert!(
            outside.abs() < 3.0 && inside.abs() < 3.0,
            "{outside} {inside}"
        );
    }
}

/// The same, where the thickness changes in a step at the fold, up to a flat sheet.
#[test]
fn a_step_in_thickness() {
    if !gmsh() {
        return;
    }
    for (t, angle) in [
        ([6.0, 3.0], 180.0),
        ([3.0, 6.0], 170.0),
        ([6.0, 3.0], 150.0),
    ] {
        let a = Angle {
            t,
            angle,
            step: true,
            ..Angle::new(40.0, 3.0, Held::End)
        };
        let [want, got] = [Solid(2.5), Outside(5.0)].map(|m| a.moved(m, 100.0, 0.0)[0]);
        println!(
            "@@ step {t:?} at {angle}: solid {want:.5e}, {:+.1} %",
            100.0 * (got / want - 1.0)
        );
        near("step", got, want, 5.0);
    }
}

/// A gentle fold whose shape the program cannot know has a note; one that the solid shows has none.
#[test]
fn folds_of_unknown_shape_are_named() {
    if !gmsh() {
        return;
    }
    let notes = |a: &Angle, made: Made| {
        let (r, _) = a.run(made, 100.0, 0.0).unwrap();
        let notes = r.thin.as_deref().unwrap().notes.clone();
        (notes.into_iter())
            .filter(|n| n.contains("gentle fold"))
            .collect::<Vec<_>>()
    };
    let a = Angle {
        t: [6.0, 3.0],
        angle: 170.0,
        ..Angle::new(40.0, 3.0, Held::End)
    };
    assert_eq!(notes(&a, Outside(5.0)), Vec::<String>::new());
    let drawn = notes(&a, Middles(5.0));
    assert_eq!(drawn.len(), 1);
    assert!(drawn[0].contains("up to the drawn fold"), "{drawn:?}");
    // The program is told 6 and 3 mm where the solid has 4 mm.
    let typed = Angle {
        typed: Some([6.0, 3.0]),
        t: [4.0; 2],
        ..a
    };
    let typed = notes(&typed, Outside(5.0));
    assert_eq!(typed.len(), 1);
    assert!(typed[0].contains("does not show"), "{typed:?}");
}

/// The two shapes that are worse than the usual bracket: a foot thicker than its upright, an acute angle.
#[test]
#[ignore = "a table, some minutes"]
fn table_worse() {
    if !gmsh() {
        return;
    }
    let of = |t: [f64; 2], angle: f64| Angle {
        t,
        angle,
        ..Angle::new(40.0, 3.0, GLUED)
    };
    let shapes = [
        of([4.0, 3.0], 90.0),
        of([5.0, 3.0], 90.0),
        of([6.0, 3.0], 90.0),
        of([8.0, 3.0], 90.0),
        of([3.0; 2], 80.0),
        of([3.0; 2], 75.0),
        of([3.0; 2], 60.0),
        of([3.0; 2], 45.0),
        of([3.0; 2], 30.0),
    ];
    for a in shapes {
        let what = format!("Bonded t {:?} at {}", a.t, a.angle);
        // Not worse than what the note says.
        let most = match (a.t[0] / a.t[1], a.angle) {
            (r, _) if r > 2.0 => 25.0,
            (r, _) if r > 1.7 => 15.0,
            (_, angle) if angle < 45.0 => 50.0,
            (_, angle) if angle < 60.0 => 22.0,
            _ => 12.0,
        };
        let got = off(&what, &a, 1.5, &[2.5], ACROSS)[0];
        assert!(got.iter().all(|x| x.abs() < most), "{what}: {got:?}");
    }
}

/// What the note at the joint says about a corner.
#[test]
fn the_note_at_a_corner() {
    if !gmsh() {
        return;
    }
    for (t, angle, want) in [
        ([3.0; 2], 90.0, "about 5 % too far"),
        ([3.0, 5.0], 90.0, "about 5 % too far"),
        ([5.0, 3.0], 90.0, "about 10 % too far"),
        ([3.0; 2], 60.0, "about 10 % too far"),
        ([6.0, 3.0], 90.0, "up to about 15 % too far"),
        ([8.0, 3.0], 90.0, "up to about 25 % too far"),
        ([3.0; 2], 45.0, "up to about 20 % too far"),
        ([3.0; 2], 30.0, "up to about 50 % too far"),
        ([3.0; 2], 120.0, "about 5 % too far"),
    ] {
        let a = Angle {
            t,
            angle,
            ..Angle::new(40.0, 3.0, GLUED)
        };
        let (r, _) = a.run(Middles(8.0), 100.0, 0.0).unwrap();
        let notes = &r.assembly.as_deref().unwrap().notes;
        let corner: Vec<&String> = (notes.iter())
            .filter(|n| n.contains("has a corner on this joint"))
            .collect();
        assert_eq!(corner.len(), 1, "{notes:?}");
        assert!(corner[0].contains(want), "{t:?} {angle}: {corner:?}");
        assert_eq!(corner[0].matches("too far").count(), 1, "{corner:?}");
    }
}

#[test]
#[ignore = "a table, some minutes"]
fn table_steps() {
    for held in [Held::End, GLUED] {
        gentle(held, [6.0, 3.0], true, &STEPS);
        gentle(held, [3.0, 6.0], true, &STEPS);
    }
}

/// The block ends below the corner, so that nothing but the corner of the angle is on it: that held nothing.
#[test]
fn a_block_that_ends_below_the_corner() {
    if !gmsh() {
        return;
    }
    for (to, narrow) in [(2.0, true), (3.0, false)] {
        let a = Angle {
            block: [-30.0, to],
            ..Angle::new(20.0, 3.0, GLUED)
        };
        for made in [Middles(5.0), Outside(5.0), Outside(2.5)] {
            let (r, _) = a.run(made, ACROSS[0], ACROSS[1]).unwrap();
            let notes = &r.assembly.as_deref().unwrap().notes;
            let told = notes.iter().any(|n| n.contains("only a narrow strip"));
            assert_eq!(told, narrow, "{to}: {notes:?}");
            let [across, _] = a.moved(made, ACROSS[0], ACROSS[1]);
            println!("@@ block to {to}, {made:?}: {across:.5e}");
            // More than the bending of the upright alone, F L³/3EI, and less than ten times that.
            let alone = 100.0 * 18.5_f64.powi(3) * 4.0 / (E * WIDE * 27.0);
            assert!(across > alone && across < 10.0 * alone, "{across:e}");
        }
    }
}

/// A force across the upright.
const ACROSS: [f64; 2] = [100.0, 0.0];

/// The part of the table for one way of holding the foot: lengths.
fn lengths(held: Held) {
    if !gmsh() {
        return;
    }
    for upright in [20.0, 40.0, 80.0] {
        let a = Angle::new(upright, 3.0, held);
        let what = format!("{held:?} h {upright} t 3");
        off(&what, &a, 1.5, &[10.0, 5.0, 2.5], ACROSS);
    }
}

/// The same: thicknesses.
fn thicknesses(held: Held) {
    if !gmsh() {
        return;
    }
    let all = [
        ([1.0; 2], 0.7),
        ([6.0; 2], 2.5),
        ([3.0, 5.0], 1.5),
        ([5.0, 3.0], 1.5),
    ];
    for (t, solid) in all {
        if t[0] < 2.0 && matches!(held, Held::Block(..)) {
            continue; // The solid needs too many elements.
        }
        let a = Angle {
            t,
            ..Angle::new(40.0, 3.0, held)
        };
        let what = format!("{held:?} h 40 t {t:?}");
        off(&what, &a, solid, &[2.5], ACROSS);
    }
}

/// The same: angles.
fn angles(held: Held) {
    if !gmsh() {
        return;
    }
    for angle in [60.0, 120.0, 150.0] {
        let a = Angle {
            angle,
            ..Angle::new(40.0, 3.0, held)
        };
        let what = format!("{held:?} h 40 t 3 at {angle}");
        off(&what, &a, 1.5, &[2.5], ACROSS);
    }
}

#[test]
#[ignore = "a table, some minutes"]
fn table_end_lengths() {
    lengths(Held::End);
}

#[test]
#[ignore = "a table, some minutes"]
fn table_end_thicknesses() {
    thicknesses(Held::End);
}

#[test]
#[ignore = "a table, some minutes"]
fn table_end_angles() {
    angles(Held::End);
}

#[test]
#[ignore = "a table, some minutes"]
fn table_face_lengths() {
    lengths(Held::Face);
}

#[test]
#[ignore = "a table, some minutes"]
fn table_face_thicknesses() {
    thicknesses(Held::Face);
}

#[test]
#[ignore = "a table, some minutes"]
fn table_face_angles() {
    angles(Held::Face);
}

#[test]
#[ignore = "a table, some minutes"]
fn table_glued_lengths() {
    lengths(GLUED);
}

#[test]
#[ignore = "a table, some minutes"]
fn table_glued_thicknesses() {
    thicknesses(GLUED);
}

#[test]
#[ignore = "a table, some minutes"]
fn table_glued_angles() {
    angles(GLUED);
}

#[test]
#[ignore = "a table, some minutes"]
fn table_other() {
    if !gmsh() {
        return;
    }
    let sliding = Held::Block(JointKind::Sliding, E);
    for upright in [20.0, 40.0, 80.0] {
        let a = Angle::new(upright, 3.0, sliding);
        off(&format!("Sliding h {upright} t 3"), &a, 1.5, &[2.5], ACROSS);
    }
    for e in [21_000.0, 2_100_000.0] {
        let a = Angle::new(40.0, 3.0, Held::Block(JointKind::Bonded, e));
        off(&format!("Bonded, block {e}"), &a, 1.5, &[2.5], ACROSS);
    }
    let a = Angle::new(40.0, 3.0, GLUED);
    off(
        "Bonded, pulled along the upright",
        &a,
        1.5,
        &[2.5],
        [0.0, 100.0],
    );
    for a in [a, Angle::new(40.0, 3.0, Held::Face)] {
        let solids = [1.5, 1.0].map(|s| a.moved(Solid(s), ACROSS[0], ACROSS[1])[0]);
        println!("@@ solids of 1.5 and 1 mm, {:?}: {solids:?}", a.held);
    }
}

/// A square tube from the outside of a solid, from its inside, and from the middles, held at one end and
/// pushed sideways and twisted at the other; and with a lid, so that three folds meet at each corner.
#[test]
fn a_box_of_picked_faces() {
    if !gmsh() {
        return;
    }
    for lid in [false, true] {
        let run_with = |made: Made| -> [f64; 2] {
            let (w, t, l) = (30.0, 3.0, 60.0);
            let m = Model::new();
            // The box as wide as `w` less `by` on every side, from z = 0 to the inside or outside of the lid.
            let boxed = |i: usize, by: f64, up: f64| {
                format!(
                    "Box({i}) = {{{by},{by},0, {},{},{up}}};\n",
                    w - 2.0 * by,
                    w - 2.0 * by
                )
            };
            let top = |by: f64| if lid { l - by } else { l };
            let part = if let Middles(_) = made {
                let s = boxed(1, t / 2.0, top(t / 2.0))
                    + "Delete { Volume{1}; }\n"
                    + match lid {
                        true => "Recursive Delete { Surface{5}; }\n",
                        false => "Recursive Delete { Surface{5}; Surface{6}; }\n",
                    };
                m.surface("Box", &s, t)
            } else {
                let s = boxed(1, 0.0, l)
                    + &boxed(2, t, if lid { l - t } else { l })
                    + "BooleanDifference{ Volume{1}; Delete; }{ Volume{2}; Delete; }";
                let part = m.solid("Box", &s);
                let c = w / 2.0;
                let picked = m.face_ids(part, |f| {
                    let (x, n) = (f.centroid, f.normal.unwrap());
                    if n.z.abs() > 0.9 {
                        let outer = x.z > l - 1e-6;
                        return lid && x.z > 1.0 && outer == matches!(made, Outside(_));
                    }
                    let out = (x.x - c) * n.x + (x.y - c) * n.y;
                    (out > 0.0) == matches!(made, Outside(_))
                });
                assert_eq!(picked.len(), if lid { 5 } else { 4 });
                if !matches!(made, Solid(_)) {
                    m.shell_of(part, &picked);
                }
                part
            };
            let solid = matches!(made, Solid(_));
            let end = |z: f64| match solid {
                true => m.faces(part, |f| {
                    (f.centroid.z - z).abs() < 1e-6 && f.normal.is_some_and(|n| n.z.abs() > 0.9)
                }),
                false => m.edges(part, |x| (x[2] - z).abs() < 1e-6),
            };
            m.fix(end(0.0), FixtureKind::Fixed);
            if lid {
                // Its weight, sideways. (A force on the lid acts on its outside, which is higher.)
                let kind = LoadKind::Gravity {
                    acceleration: vec3([9.81e6, 0.0, 0.0]),
                };
                m.load(Target::Body, kind);
            } else {
                m.force(end(l), [1000.0, 0.0, 0.0]);
            }
            let size = match made {
                Solid(s) | Middles(s) | Outside(s) | Inside(s) => s,
            };
            m.size(size);
            let r = m.run();
            // At the four corners of the loaded end: the mean over all nodes would depend on where they are.
            let highest = r.mesh.nodes.iter().map(|x| x[2]).fold(0.0, f64::max);
            let list: Vec<usize> = (0..r.mesh.nodes.len())
                .filter(|n| r.mesh.nodes[*n][2] > highest - 1e-6)
                .collect();
            let far = |n: &usize| {
                let x = r.mesh.nodes[*n];
                [x[0], x[1]].map(|v| (v - w / 2.0).abs())
            };
            let widest = list
                .iter()
                .map(|n| far(n)[0].min(far(n)[1]))
                .fold(0.0, f64::max);
            let corners: Vec<&usize> = (list.iter())
                .filter(|n| far(n).iter().all(|v| *v > widest - 1e-6))
                .collect();
            assert_eq!(corners.len(), 4);
            let x = corners.iter().map(|n| r.displacement[**n][0]).sum::<f64>() / 4.0;
            let items = r.thin.iter().flat_map(|t| &t.items);
            let volume = items.map(|i| i.volume).sum();
            [x, volume]
        };
        let want = run_with(Middles(4.0));
        println!(
            "@@ box lid {lid}: solid {:?}, finer {:?} {:?}",
            run_with(Solid(1.5)),
            run_with(Middles(2.0)),
            run_with(Outside(2.0))
        );
        // The volume of a box of this wall: exact, as the middles have no part twice.
        let (w, t, l) = (30.0_f64, 3.0_f64, 60.0_f64);
        let walls = (w * w - (w - 2.0 * t).powi(2)) * if lid { l - t / 2.0 } else { l };
        let whole = walls + if lid { (w - t) * (w - t) * t } else { 0.0 };
        println!("@@ box lid {lid}: volume {:.1}, {whole:.1}", want[1]);
        for made in [Outside(4.0), Inside(4.0)] {
            let got = run_with(made);
            near(
                &format!("lid {lid} {made:?}: movement"),
                got[0],
                want[0],
                0.5,
            );
            near(&format!("lid {lid} {made:?}: volume"), got[1], want[1], 0.1);
        }
    }
}
