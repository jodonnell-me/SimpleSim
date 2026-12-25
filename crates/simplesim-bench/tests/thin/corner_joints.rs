//! Joints at the ends of sheets that two parts and one part must show in the same way (0.9.6, issues #366 and
//! #362), found by the last review: a wall on a held plate, whose end only crosses the edge of the plate.
//! The table for docs/BENCHMARKS.md, section 17:
//!
//! `cargo test -p simplesim-bench --test thin -- --ignored --nocapture --test-threads=1 corner_joints`

use super::*;

const G: f64 = 9806.65;

/// How the T is made.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Tee {
    One,
    Two,
    /// Two parts, the plate of three faces across its length.
    Split,
    /// Two parts, the plate of two faces with the wall on the line between them.
    Halves,
}

/// A plate of 200 × `long`, a wall of 100 along its middle, both 5 thick, held at the edge of the plate at y = 0 only, under
/// their own weight: how far the free end goes down, and the names of the joints.
fn tee(kind: Tee, size: Option<f64>, long: f64) -> (f64, Vec<String>) {
    let m = Model::new();
    if let Some(size) = size {
        m.size(size);
    }
    let wall = format!(
        "Point(101) = {{0,0,0}}; Point(102) = {{0,{long},0}}; Line(101) = {{101,102}};\nw() = Extrude {{0,0,100}} {{ Curve{{101}}; }};\n"
    );
    let split = format!(
        "Rectangle(1) = {{-100,0,0, 200,{a}}}; Rectangle(2) = {{-100,{a},0, 200,{a}}}; Rectangle(3) = {{-100,{b},0, 200,{c}}};\nBooleanFragments{{ Surface{{:}}; Delete; }}{{}}",
        a = long / 3.0,
        b = 2.0 * long / 3.0,
        c = long / 3.0
    );
    let halves = format!(
        "Rectangle(1) = {{-100,0,0, 100,{long}}}; Rectangle(2) = {{0,0,0, 100,{long}}};\nBooleanFragments{{ Surface{{:}}; Delete; }}{{}}"
    );
    let plate = match kind {
        Tee::One => {
            let both = format!(
                "Rectangle(1) = {{-100,0,0, 200,{long}}};\n{wall}BooleanFragments{{ Surface{{:}}; Delete; }}{{}}"
            );
            m.surface("Tee", &both, 5.0)
        }
        _ => {
            let plate = match kind {
                Tee::Split => split,
                Tee::Halves => halves,
                _ => format!("Rectangle(1) = {{-100,0,0, 200,{long}}};"),
            };
            let plate = m.surface("Plate", &plate, 5.0);
            m.surface("Wall", &wall, 5.0);
            plate
        }
    };
    m.fix(
        m.edges(plate, |x| x[1].abs() < 1e-3 && x[2].abs() < 1e-3),
        FixtureKind::Fixed,
    );
    let acceleration = Vec3::new(0.0, 0.0, -G);
    m.load(Target::Body, LoadKind::Gravity { acceleration });
    let r = m.run();
    let end = r.displacement[nearest(&r, [0.0, long, 0.0])][2];
    let notes = r.mesh.notes.iter().filter(|n| n.contains("touch"));
    let names: Vec<String> = m
        .joints()
        .iter()
        .map(|j| j.name.clone())
        .chain(notes.cloned())
        .collect();
    println!("{kind:?}, {size:?}, {long} long: {end:.6} {names:?}");
    (end, names)
}

#[test]
#[ignore = "the table of docs/BENCHMARKS.md"]
fn table_tee() {
    if !gmsh() {
        return;
    }
    for long in [200.0, 600.0] {
        for size in [None, Some(20.0), Some(8.0), Some(4.0)] {
            for kind in [Tee::One, Tee::Two, Tee::Split, Tee::Halves] {
                tee(kind, size, long);
            }
        }
    }
}

/// A pot, seen from its open end, which is held: the middle of the wall at 100 from the axis, 10 thick. The lid is another
/// part, or one with the wall.
#[derive(Clone, Copy, Debug)]
struct Pot {
    /// Round, or square with sides of 200.
    round: bool,
    /// Whether wall and lid are one part.
    one: bool,
    /// Half the width of the lid.
    lid: f64,
    /// Sizes of the elements of the wall and the lid.
    sizes: [f64; 2],
    draft: bool,
    adaptive: bool,
    /// Whether the lid is the first part of the study.
    lid_first: bool,
}

/// How a pot moves: its middle, the stress there, the whole force, what the corner note says, and the notes on parts that touch.
struct Moved {
    end: f64,
    stress: f64,
    force: f64,
    corner: Option<f64>,
    touch: Vec<String>,
}

const POT: Pot = Pot {
    round: true,
    one: false,
    lid: 100.0,
    sizes: [12.0, 12.0],
    draft: false,
    adaptive: false,
    lid_first: false,
};

impl Pot {
    fn long(&self) -> f64 {
        if self.round { 200.0 } else { 150.0 }
    }

    /// Under 1 MPa on the inside of its lid.
    fn run(&self) -> Moved {
        let l = self.long();
        let m = Model::new();
        let outline = if self.round {
            "Circle(1) = {0,0,0, 100};\n".to_string()
        } else {
            "Rectangle(1) = {-100,-100,0, 200,200};\n".to_string()
        };
        let wall = if self.round {
            format!("{outline}w() = Extrude {{0,0,{l}}} {{ Curve{{1}}; }};\n")
        } else {
            format!("{outline}w() = Extrude {{0,0,{l}}} {{ Curve{{1,2,3,4}}; }};\n")
        };
        let flat = |r: f64| {
            if self.round {
                format!("Disk(50) = {{0,0,0, {r}}};\n")
            } else {
                format!("Rectangle(50) = {{{0},{0},0, {1},{1}}};\n", -r, 2.0 * r)
            }
        };
        let rest = if self.round {
            ""
        } else {
            "Delete { Surface{1}; }\n"
        };
        let flat = flat(self.lid);
        let (wall_part, lid_part) = if self.one {
            let both = format!("{wall}{rest}{flat}BooleanFragments{{ Surface{{:}}; Delete; }}{{}}");
            let p = m.surface("One", &both, 10.0);
            (p, p)
        } else {
            let wall = || m.surface("Wall", &format!("{wall}{rest}"), 10.0);
            let lid = || m.surface("Lid", &flat, 10.0);
            if self.lid_first {
                let lid = lid();
                (wall(), lid)
            } else {
                let wall = wall();
                (wall, lid())
            }
        };
        let bottom = |f: &Face| f.centroid.z.abs() < 1e-6;
        let coarse = self.sizes[0].max(self.sizes[1]);
        m.mesh(|s| {
            s.size = MeshSize::Value { size: coarse };
            s.curvature = Some(32);
            s.draft_shells = self.draft;
        });
        for (is_lid, size) in [(false, self.sizes[0]), (true, self.sizes[1])] {
            if size < coarse {
                let part = if is_lid { lid_part } else { wall_part };
                let target = m.faces(part, |f| bottom(f) == is_lid);
                m.mesh(|s| {
                    s.controls = vec![MeshControl {
                        region: MeshRegion::Target {
                            target: target.clone(),
                        },
                        size,
                        growth: 1.3,
                    }];
                });
            }
        }
        if self.adaptive {
            let settings = AdaptiveSettings {
                target_percent: 2.0,
                max_passes: 4,
                max_nodes: 100_000,
            };
            m.mesh(|s| s.adaptive = Some(settings));
        }
        m.fix(m.edges(wall_part, |x| x[2] > l - 1.0), FixtureKind::Fixed);
        let project = m.project();
        for f in (project.part(lid_part).unwrap().faces.iter()).filter(|f| bottom(f)) {
            let target = Target::Faces {
                part: lid_part,
                faces: vec![f.id],
            };
            m.pressure(target, f.normal.unwrap().z.signum());
        }
        let r = m.try_run().unwrap();
        solved(&r);
        let n = nearest(&r, [0.0; 3]);
        let notes = &r.mesh.notes;
        let out = Moved {
            end: r.displacement[n][2],
            stress: r.von_mises[n],
            force: r.applied_total[2],
            corner: thin(&r).sheet_corners.first().map(|s| 100.0 * s.share),
            touch: notes
                .iter()
                .filter(|n| n.contains("touch"))
                .cloned()
                .collect(),
        };
        let joints: Vec<String> = m.joints().iter().map(|j| j.name.clone()).collect();
        println!(
            "POT {self:?}: moves {:.5}, stress {:.2}, force {:.0}, corner {:.1?}, {} nodes, {joints:?} {:?}",
            out.end,
            out.stress,
            out.force,
            out.corner,
            r.mesh.nodes.len(),
            out.touch
        );
        out
    }
}

/// The lid as wide as the middle of the wall, its outside, and wider.
#[test]
#[ignore = "the table of docs/BENCHMARKS.md"]
fn table_pots() {
    if !gmsh() {
        return;
    }
    let lids = [
        98.0, 100.0, 100.05, 102.0, 104.0, 105.0, 106.0, 108.0, 112.0,
    ];
    for round in [true, false] {
        for draft in [false, true] {
            for sizes in [[12.0, 12.0], [12.0, 6.0], [6.0, 12.0], [24.0, 3.0]] {
                for lid in lids {
                    for one in [true, false] {
                        // As one part that leaves a strip too narrow for elements.
                        if one && lid == 100.05 {
                            continue;
                        }
                        Pot {
                            round,
                            draft,
                            sizes,
                            lid,
                            one,
                            ..POT
                        }
                        .run();
                    }
                }
            }
        }
    }
}

/// A closed box of 200 × 150 × 100 between its middles, 4 thick, with 1 MPa inside: the highest stress, by the size of the
/// elements, with draft and with high-quality ones.
#[test]
#[ignore = "the table of docs/BENCHMARKS.md"]
fn table_draft_box() {
    if !gmsh() {
        return;
    }
    for draft in [false, true] {
        for size in [24.0, 12.0, 6.0, 4.0, 3.0] {
            let m = Model::new();
            m.size(size);
            m.mesh(|s| s.draft_shells = draft);
            let script = "Box(1) = {-100,-75,-50, 200,150,100};\nDelete { Volume{1}; }";
            let p = m.surface("Box", script, 4.0);
            let settings = SolverSettings {
                free_parts: FreeParts::InertiaRelief,
            };
            m.ok(Command::SetSolverSettings {
                study: m.study,
                settings,
            });
            let project = m.project();
            for f in project.part(p).unwrap().faces.iter() {
                let (n, c) = (f.normal.unwrap(), f.centroid);
                let outwards = n.x * c.x + n.y * c.y + n.z * c.z;
                // Pushes to the outside.
                let target = Target::Faces {
                    part: p,
                    faces: vec![f.id],
                };
                m.pressure(target, -outwards.signum());
            }
            let r = m.try_run().unwrap();
            let most = (0..r.von_mises.len())
                .max_by(|a, b| r.von_mises[*a].total_cmp(&r.von_mises[*b]))
                .unwrap();
            let moved = r.displacement.iter().map(|u| norm(*u)).fold(0.0, f64::max);
            println!(
                "BOX draft {draft}, {size}: highest {:.2} at {:.1?}, moves {moved:.5}, error {:?}, {} nodes",
                r.von_mises[most],
                r.mesh.nodes[most],
                r.error_estimate.as_ref().map(|e| e.overall_line()),
                r.mesh.nodes.len()
            );
            r.mesh.notes.iter().for_each(|n| println!("  {n}"));
        }
    }
}

/// The same pots as solids (Tet10), with the outside of the lid at 100 and at 105.
#[test]
#[ignore = "the table of docs/BENCHMARKS.md"]
fn table_pots_as_solids() {
    if !gmsh() {
        return;
    }
    for round in [true, false] {
        for size in [9.0, 7.0] {
            let (l, m) = (if round { 200.0 } else { 150.0 }, Model::new());
            m.mesh(|s| {
                s.size = MeshSize::Value { size };
                s.element = ElementOrder::Quadratic;
            });
            let script = if round {
                format!(
                    "Cylinder(1) = {{0,0,-5, 0,0,{}, 105}};\nCylinder(2) = {{0,0,5, 0,0,{l}, 95}};",
                    l + 5.0
                )
            } else {
                format!(
                    "Box(1) = {{-105,-105,-5, 210,210,{}}};\nBox(2) = {{-95,-95,5, 190,190,{l}}};",
                    l + 5.0
                )
            };
            let p = m.solid("Pot", &format!("{script}\nBooleanDifference{{ Volume{{1}}; Delete; }}{{ Volume{{2}}; Delete; }}"));
            let at = |z: f64| move |f: &Face| (f.centroid.z - z).abs() < 1e-3;
            m.fix(m.faces(p, at(l)), FixtureKind::Fixed);
            m.pressure(m.faces(p, at(5.0)), 1.0);
            let r = m.try_run().unwrap();
            let on = |z: f64| nearest(&r, [0.0, 0.0, z]);
            println!(
                "SOLID round {round}, {size}: moves {:.5} and {:.5}, stress {:.2} and {:.2}, force {:.0}, {} nodes",
                r.displacement[on(-5.0)][2],
                r.displacement[on(5.0)][2],
                r.von_mises[on(-5.0)],
                r.von_mises[on(5.0)],
                r.applied_total[2],
                r.mesh.nodes.len()
            );
        }
    }
}

/// How long a joint of many elements takes, with and without a pressure at its fold.
#[test]
#[ignore = "takes minutes; for docs/BENCHMARKS.md"]
fn cost_of_a_long_joint() {
    if !gmsh() {
        return;
    }
    for pressure in [false, true] {
        let long = 8000.0;
        let m = Model::new();
        m.size(2.0);
        let flat = format!("Rectangle(1) = {{0,0,0, {long},10}};");
        let a = m.surface("A", &flat, 1.0);
        let up = format!("{flat}\nRotate {{ {{1,0,0}}, {{0,0,0}}, Pi/2 }} {{ Surface{{1}}; }}");
        let b = m.surface("B", &up, 1.0);
        for p in [a, b] {
            m.fix(m.edges(p, |x| x[0].abs() < 1e-3), FixtureKind::Fixed);
            if pressure {
                m.pressure(m.faces(p, |_| true), 1e-4);
            }
        }
        if !pressure {
            m.force(m.faces(a, |_| true), [0.0, 0.0, 1.0]);
        }
        let study = m.study;
        let (project, control) = (m.project(), RunControl::new());
        let start = std::time::Instant::now();
        let (r, stages) = std::thread::scope(|s| {
            let own = control.clone();
            let run = s
                .spawn(move || simplesim_solver::adaptive::run(&project, study, &GmshMesher, &own));
            let mut stages: Vec<(String, f64)> = Vec::new();
            while !run.is_finished() {
                let now = control.progress().stage.label().to_string();
                match stages.iter_mut().find(|x| x.0 == now) {
                    Some(x) => x.1 += 0.1,
                    None => stages.push((now, 0.1)),
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            (run.join().unwrap().unwrap(), stages)
        });
        println!(
            "COST pressure {pressure}: {:.1} s, {} nodes, {stages:.1?}",
            start.elapsed().as_secs_f64(),
            r.mesh.nodes.len()
        );
    }
}

/// Two parts move as one part does (the last review found −35 %, with the end of the wall held by the plate).
#[test]
fn a_wall_on_a_held_plate() {
    if !gmsh() {
        return;
    }
    for (size, percent) in [(20.0, 5.0), (8.0, 2.0)] {
        let (want, _) = tee(Tee::One, Some(size), 600.0);
        for kind in [Tee::Two, Tee::Split, Tee::Halves] {
            let (got, names) = tee(kind, Some(size), 600.0);
            assert_eq!(names.len(), 1, "{names:?}");
            near("free end", got, want, percent);
        }
    }
}

/// The lid as wide as the middle of the wall, up to its outside, and beyond that: two parts move as one does, whichever
/// side has the smaller elements and comes first, without steps, and no note says that something is not joined.
#[test]
fn a_lid_that_goes_on_beyond_its_wall() {
    if !gmsh() {
        return;
    }
    for (round, draft, sizes) in [
        (true, false, [12.0, 12.0]),
        (true, false, [12.0, 6.0]),
        (true, false, [6.0, 12.0]),
        (true, false, [24.0, 4.0]),
        (true, true, [6.0, 6.0]),
        (false, false, [12.0, 12.0]),
        (false, true, [6.0, 6.0]),
    ] {
        let mut last: Option<f64> = None;
        for lid in [100.0, 102.0, 105.0, 106.0, 109.0, 112.0] {
            let pot = Pot {
                round,
                draft,
                sizes,
                lid,
                ..POT
            };
            let want = Pot { one: true, ..pot }.run();
            let got = pot.run();
            assert!(got.touch.is_empty(), "{:?}", got.touch);
            // With two parts the sides of the elements of the lid do not lie on the line of the wall, where it bends
            // sharply. Draft elements show that more: 2.3 % with 6 mm.
            let percent = if draft { 3.0 } else { 2.0 };
            near("movement", got.end, want.end, percent);
            near("stress", got.stress, want.stress, percent);
            if let Some(last) = last {
                near("against the lid before", got.end, last, percent);
            }
            last = Some(got.end);
        }
        let pot = Pot {
            round,
            draft,
            sizes,
            lid: 103.0,
            ..POT
        };
        let turned = Pot {
            lid_first: true,
            ..pot
        };
        near("the other order", turned.run().end, pot.run().end, 1e-3);
    }
}

/// Adaptive meshing must not change which side of the joint is held.
#[test]
fn adaptive_meshes_of_a_lid() {
    if !gmsh() {
        return;
    }
    for round in [true, false] {
        for lid in [100.0, 102.0, 105.0, 112.0] {
            let sizes = [30.0, 30.0];
            let pot = Pot {
                round,
                lid,
                sizes,
                adaptive: true,
                ..POT
            };
            let want = Pot { one: true, ..pot }.run();
            let got = pot.run();
            assert!(got.touch.is_empty(), "{:?}", got.touch);
            near("movement", got.end, want.end, 2.0);
        }
    }
}

/// What the note on corners says of this pot: the same for one part and for two, and near what a solid gives.
#[test]
fn the_corner_of_one_and_of_two_parts() {
    if !gmsh() {
        return;
    }
    // `table_pots_as_solids`, elements of 7 mm.
    let solid = 0.11383;
    let one = Pot { one: true, ..POT }.run();
    let real = 100.0 * (one.end.abs() / solid - 1.0);
    let said = one.corner.unwrap();
    println!("one part: {said:.1} %, against the solid {real:.1} %");
    assert!((said - real).abs() < 3.0);
    for sizes in [[12.0, 12.0], [12.0, 6.0], [6.0, 12.0]] {
        for lid in [100.0, 102.0, 105.0] {
            let two = Pot { sizes, lid, ..POT }.run().corner.unwrap();
            assert!((two - said).abs() < 1.5, "{two} %, one part {said} %");
        }
    }
}
