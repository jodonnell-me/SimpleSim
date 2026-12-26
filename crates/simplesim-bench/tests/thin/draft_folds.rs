//! Draft elements show too little stress at the folds of a sheet (issue #369): how much, and the note that tells it. The table for
//! docs/BENCHMARKS.md, section 19, is printed by `draft_folds::the_note_at_folds`.

use super::*;

/// A folded sheet, how it is held and loaded, and its highest stress with high-quality elements of 3 mm (MPa).
struct Folded {
    name: &'static str,
    script: &'static str,
    thick: f64,
    load: fn(&Model, PartId),
    highest: f64,
}

const BOX: &str = "Box(1) = {-100,-75,-50, 200,150,100};\nDelete { Volume{1}; }";
const ANGLE: &str = "Point(1) = {60,0,0}; Point(2) = {0,0,0}; Point(3) = {0,0,80}; Line(1) = {1,2}; Line(2) = {2,3};
Extrude {0,40,0} { Curve{1,2}; }";
const POT: &str = "Circle(1) = {0,0,0, 100}; Extrude {0,0,200} { Curve{1}; }
Disk(50) = {0,0,0,100}; BooleanFragments{ Surface{:}; Delete; }{}";
const TEE: &str = "Rectangle(1) = {-60,0,0, 120,100}; Rectangle(2) = {0,0,0, 50,100};
Rotate { {0,1,0}, {0,0,0}, -Pi/2 } { Surface{2}; }\nBooleanFragments{ Surface{:}; Delete; }{}";

/// 1 MPa on the inside of the box.
fn inside(m: &Model, p: PartId) {
    let free_parts = FreeParts::InertiaRelief;
    m.ok(Command::SetSolverSettings {
        study: m.study,
        settings: SolverSettings { free_parts },
    });
    let project = m.project();
    for f in project.part(p).unwrap().faces.iter() {
        let (n, c) = (f.normal.unwrap(), f.centroid);
        let outwards = n.x * c.x + n.y * c.y + n.z * c.z;
        let faces = vec![f.id];
        m.pressure(Target::Faces { part: p, faces }, -outwards.signum());
    }
}

fn foot(m: &Model, p: PartId) {
    m.fix(m.edges(p, |x| x[0] > 59.99), FixtureKind::Fixed);
}

fn on_lid(m: &Model, p: PartId) {
    m.fix(m.edges(p, |x| x[2] > 199.0), FixtureKind::Fixed);
    m.pressure(m.faces(p, |f| f.centroid.z.abs() < 1e-3), 1.0);
}

fn feet(m: &Model, p: PartId) {
    m.fix(m.edges(p, |x| x[0].abs() > 59.99), FixtureKind::Fixed);
}

/// A box with a partition in the middle, on its lower face, with a pressure on its upper one.
const PARTITION: &str = "Box(1) = {-100,-75,-50, 200,150,100};\nDelete { Volume{1}; }
Rectangle(20) = {-75,-50,0, 150,100};\nRotate { {1,1,1}, {0,0,0}, 2*Pi/3 } { Surface{20}; }
BooleanFragments{ Surface{:}; Delete; }{}";

const FOLDED: [Folded; 12] = [
    Folded {
        name: "Box 200 x 150 x 100, 4 thick, pressure inside",
        script: BOX,
        thick: 4.0,
        load: inside,
        highest: 424.4,
    },
    Folded {
        name: "The same, 10 thick",
        script: BOX,
        thick: 10.0,
        load: inside,
        highest: 71.67,
    },
    Folded {
        name: "The same, 2 thick",
        script: BOX,
        thick: 2.0,
        load: inside,
        highest: 1667.4,
    },
    Folded {
        name: "Angle, pushed aside at its end",
        script: ANGLE,
        thick: 3.0,
        load: |m, p| {
            foot(m, p);
            m.force(m.edges(p, |x| x[2] > 79.99), [20.0, 0.0, 0.0]);
        },
        highest: 28.58,
    },
    Folded {
        name: "Angle, pressure on the upright",
        script: ANGLE,
        thick: 3.0,
        load: |m, p| {
            foot(m, p);
            m.pressure(m.faces(p, |f| f.centroid.z > 1.0), 0.02);
        },
        highest: 45.94,
    },
    Folded {
        name: "Angle, held at both ends, pressure on the foot",
        script: ANGLE,
        thick: 3.0,
        load: |m, p| {
            foot(m, p);
            m.fix(m.edges(p, |x| x[2] > 79.99), FixtureKind::Fixed);
            m.pressure(m.faces(p, |f| f.centroid.z < 1.0), 0.05);
        },
        highest: 12.14,
    },
    Folded {
        name: "Angle, pulled up",
        script: ANGLE,
        thick: 3.0,
        load: |m, p| {
            foot(m, p);
            m.force(m.edges(p, |x| x[2] > 79.99), [0.0, 0.0, 20.0]);
        },
        highest: 20.19,
    },
    Folded {
        name: "Round pot R 100, 4 thick, pressure on the lid",
        script: POT,
        thick: 4.0,
        load: on_lid,
        highest: 395.2,
    },
    Folded {
        name: "The same, 10 thick",
        script: POT,
        thick: 10.0,
        load: on_lid,
        highest: 63.31,
    },
    Folded {
        name: "T, pressure on the plate",
        script: TEE,
        thick: 4.0,
        load: |m, p| {
            feet(m, p);
            m.pressure(m.faces(p, |f| f.centroid.z.abs() < 1e-3), 0.1);
        },
        highest: 39.46,
    },
    Folded {
        name: "T, web pushed aside",
        script: TEE,
        thick: 4.0,
        load: |m, p| {
            feet(m, p);
            m.force(m.edges(p, |x| x[2] > 49.99), [100.0, 0.0, 0.0]);
        },
        highest: 17.58,
    },
    Folded {
        name: "Box with a partition, 4 thick, pressure on the top",
        script: PARTITION,
        thick: 4.0,
        load: |m, p| {
            m.fix(m.faces(p, |f| f.centroid.z < -49.0), FixtureKind::Fixed);
            m.pressure(m.faces(p, |f| f.centroid.z > 49.0), 1.0);
        },
        highest: 301.1,
    },
];

impl Folded {
    fn run(&self, size: Option<f64>, draft: bool) -> RunResults {
        let m = Model::new();
        if let Some(size) = size {
            m.size(size);
        }
        m.mesh(|s| {
            s.draft_shells = draft;
            if self.script == POT {
                s.curvature = Some(32);
            }
        });
        let p = m.surface("Folded", self.script, self.thick);
        (self.load)(&m, p);
        m.try_run().unwrap()
    }
}

/// The highest stress shown, and the note.
fn shown(r: &RunResults) -> (f64, Option<f64>) {
    let all = &thin(r).draft_folds;
    for t in all {
        assert!(r.mesh.notes.contains(&t.text));
        assert!(thin(r).simple_mode_warnings().contains(&t.text.as_str()));
    }
    let values = thin(r).shells.iter().flat_map(|s| &s.values);
    let most = values.map(|v| v.highest().1).fold(0.0, f64::max);
    (most, all.first().map(|t| t.stress))
}

#[test]
#[ignore = "the numbers of `FOLDED`, with high-quality elements"]
fn table_of_high_quality() {
    if !gmsh() {
        return;
    }
    for f in &FOLDED {
        let most = [3.0, 6.0].map(|size| shown(&f.run(Some(size), false)));
        println!("{}: {most:.2?}", f.name);
    }
}

/// The note is there where the highest stress is at a fold and much too low, with a number that is near the real one. It is not where
/// that is at a fixture, nor with small elements.
#[test]
fn the_note_at_folds() {
    if !gmsh() {
        return;
    }
    let mut wrong = Vec::new();
    for f in &FOLDED {
        for size in [None, Some(24.0), Some(12.0), Some(6.0), Some(3.0)] {
            let r = f.run(size, true);
            let (most, said) = shown(&r);
            let missing = 100.0 * (f.highest / most - 1.0);
            println!(
                "DRAFT {}, {size:?}: shows {most:.1} of {:.1}, {missing:+.1} %, says {said:.1?}; {}",
                f.name,
                f.highest,
                r.error_estimate.as_ref().unwrap().overall_line()
            );
            // The two whose highest stress is at a fixture.
            let elsewhere = ["pressure on the foot", "pressure on the plate", "pulled up"];
            let elsewhere = elsewhere.iter().any(|e| f.name.ends_with(e));
            let fits = match said {
                Some(said) => !elsewhere && missing > 7.0 && (said / f.highest - 1.0).abs() < 0.08,
                None => elsewhere || missing < 13.0,
            };
            if !fits {
                wrong.push(format!("{}, {size:?}: {missing:.1} %, {said:?}", f.name));
            }
        }
        assert_eq!(shown(&f.run(Some(12.0), false)).1, None);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn the_text_on_draft_folds() {
    if !gmsh() {
        return;
    }
    let r = FOLDED[0].run(Some(12.0), true);
    let text = &thin(&r).draft_folds[0].text;
    println!("{text}");
    assert!(
        text.starts_with("Part 'Folded': with draft elements the stress at the folds is too low")
    );
    assert!(text.contains("about 25 % higher than shown"));
    assert!(text.contains("high-quality elements"));
}
