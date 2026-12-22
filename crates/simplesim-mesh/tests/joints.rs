//! Finding joints, gaps, overlaps and loose parts in real CAD files (issue #339).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::f64::consts::PI;

use simplesim_core::assembly::{joints_current, run_problems};
use simplesim_core::*;
use simplesim_mesh::{
    Solid, apply_with_joints, build_step, build_step_bodies, find_joints, is_available, new_bodies,
    read_bodies, replace_file, with_joints,
};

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

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

struct World {
    s: Session,
    study: StudyId,
    parts: Vec<PartId>,
}

/// The command that adds every body of a file to `study`.
fn import(p: &Project, name: &str, bytes: &[u8], study: StudyId) -> Command {
    let all = read_bodies(name, bytes).unwrap();
    let ticked: Vec<u32> = all.iter().map(|b| b.index).collect();
    Command::AddBodies {
        step: StepFile::new(name, bytes.to_vec()),
        bodies: new_bodies(p, name, &all, &ticked),
        studies: vec![study],
    }
}

fn world(solids: &[Solid]) -> World {
    let mut s = Session::new(Project::new("t"));
    let new = Command::NewStudy {
        name: "Static".into(),
        dimension: Dimension::Solid3d,
        part: None,
        section: None,
    };
    let study = StudyId(s.apply(new).unwrap().created[0]);
    let bytes = build_step_bodies(solids).unwrap();
    let add = import(s.project(), "all.step", &bytes, study);
    let (out, problems) = apply_with_joints(&mut s, vec![add]).unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    let parts = out[0].created.iter().map(|i| PartId(*i)).collect();
    assert!(joints_current(s.project(), study));
    World { s, study, parts }
}

impl World {
    fn joints(&self) -> &[Joint] {
        &self.s.project().study(self.study).unwrap().assembly.joints
    }

    fn overlaps(&self) -> &[PartOverlap] {
        let a = &self.s.project().study(self.study).unwrap().assembly;
        &a.search.as_ref().unwrap().overlaps
    }

    /// The joint of two parts by their place in the file.
    fn joint(&self, a: usize, b: usize) -> Option<&Joint> {
        let (a, b) = (self.parts[a], self.parts[b]);
        self.joints().iter().find(|j| j.joins(a, b))
    }

    fn facts(&self) -> JointFacts {
        assert_eq!(self.joints().len(), 1, "{:?}", self.joints());
        self.joints()[0].facts.unwrap()
    }

    fn apply(&mut self, c: Command) {
        let (_, problems) = apply_with_joints(&mut self.s, vec![c]).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
    }

    fn place(&mut self, part: usize, placement: Placement) {
        let part = self.parts[part];
        let placement = Some(placement);
        self.apply(Command::SetPartPlacement { part, placement });
    }
}

fn close(a: f64, b: f64, relative: f64) {
    assert!((a - b).abs() <= relative * b.abs(), "{a} is not {b}");
}

fn cube(at: [f64; 3], size: [f64; 3]) -> Solid {
    Solid::cuboid(at, size)
}

#[test]
fn full_face_contact() {
    if !gmsh() {
        return;
    }
    let w = world(&[cube([0.0; 3], [10.0; 3]), cube([0.0, 0.0, 10.0], [10.0; 3])]);
    let f = w.facts();
    close(f.area, 100.0, 1e-9);
    assert!(f.gap < 1e-9 && f.overlap < 1e-9);
    let j = &w.joints()[0];
    assert_eq!((j.kind, j.by_hand), (JointKind::Bonded, false));
    // The top of the lower block and the bottom of the upper one.
    for (t, n) in [(&j.a, 1.0), (&j.b, -1.0)] {
        let faces = w.s.project().target_faces(t);
        assert_eq!(faces.len(), 1);
        assert_eq!(faces[0].normal.unwrap().z, n);
        assert!((faces[0].centroid.z - 10.0).abs() < 1e-9);
    }
    assert!(w.overlaps().is_empty());
}

#[test]
fn partial_face_contact() {
    if !gmsh() {
        return;
    }
    // Inside the other face, over its edge, and two pads of one part on one face.
    let base = || cube([0.0; 3], [100.0, 100.0, 10.0]);
    let w = world(&[base(), cube([40.0, 40.0, 10.0], [5.0; 3])]);
    close(w.facts().area, 25.0, 1e-9);
    let w = world(&[base(), cube([90.0, 95.0, 10.0], [30.0; 3])]);
    close(w.facts().area, 50.0, 1e-9);
    let bridge = cube([10.0, 10.0, 10.0], [60.0, 20.0, 20.0])
        .cut(cube([20.0, 0.0, 5.0], [40.0, 50.0, 10.0]));
    let w = world(&[base(), bridge]);
    close(w.facts().area, 400.0, 1e-9);
    assert_eq!(w.s.project().target_faces(&w.joints()[0].b).len(), 2);
}

#[test]
fn a_pin_in_a_hole_touches_all_round() {
    if !gmsh() {
        return;
    }
    let plate = || {
        cube([-20.0, -20.0, 0.0], [40.0, 40.0, 10.0]).cut(Solid::cylinder(
            [0.0, 0.0, -1.0],
            [0.0, 0.0, 12.0],
            5.0,
        ))
    };
    let pin = |r: f64| Solid::cylinder([0.0, 0.0, -10.0], [0.0, 0.0, 30.0], r);
    let around = 2.0 * PI * 5.0 * 10.0;
    // Exactly the size of the hole; 0.008 mm less (touches), 0.012 mm less (does not). The
    // limit of these two parts is 0.01 mm.
    let w = world(&[plate(), pin(5.0)]);
    close(w.facts().area, around, 0.03);
    assert!(w.overlaps().is_empty());
    let w = world(&[plate(), pin(4.992)]);
    close(w.facts().area, around, 0.03);
    assert!((w.facts().gap - 0.008).abs() < 1e-6);
    let j = &w.joints()[0];
    for t in [&j.a, &j.b] {
        let faces = w.s.project().target_faces(t);
        assert_eq!(faces.len(), 1);
        assert_eq!(faces[0].kind, FaceKind::Cylinder);
    }
    assert!(world(&[plate(), pin(4.988)]).joints().is_empty());
    // A press fit: the depth is the interference, not the length of the pin.
    let w = world(&[plate(), pin(5.009)]);
    assert!((w.facts().overlap - 0.009).abs() < 1e-6);
    assert!(w.overlaps().is_empty());
    let w = world(&[plate(), pin(5.05)]);
    let o = w.overlaps()[0];
    assert!((o.depth - 0.05).abs() < 1e-6, "{o:?}");
    close(o.volume, PI * (5.05_f64.powi(2) - 25.0) * 10.0, 1e-6);
}

#[test]
fn gaps_just_below_and_above_the_limit() {
    if !gmsh() {
        return;
    }
    let pair = |gap: f64| {
        world(&[
            cube([0.0; 3], [10.0; 3]),
            cube([0.0, 0.0, 10.0 + gap], [10.0; 3]),
        ])
    };
    let w = pair(0.0099);
    assert!((w.facts().gap - 0.0099).abs() < 1e-9);
    close(w.facts().area, 100.0, 1e-9);
    assert!(pair(0.0101).joints().is_empty());
    // The limit grows with the size of the study: 0.01 % of the diagonal of its box.
    let far = |gap: f64| {
        world(&[
            cube([0.0; 3], [300.0, 400.0, 10.0]),
            cube([0.0, 0.0, 10.0 + gap], [10.0; 3]),
        ])
    };
    assert_eq!(far(0.0499).joints().len(), 1);
    assert!(far(0.0502).joints().is_empty());
    // The study's own limit.
    let mut w = pair(0.2);
    let study = w.study;
    for (limit, joints) in [(Some(0.21), 1), (Some(0.19), 0), (None, 0)] {
        w.apply(Command::SetGapLimit {
            study,
            gap_limit: limit,
        });
        assert_eq!(w.joints().len(), joints, "{limit:?}");
    }
    // A joint by hand with a limit of its own.
    let near = |w: &World, part: usize, z: f64| {
        let part = w.parts[part];
        let faces = &w.s.project().part(part).unwrap().faces;
        let hit = faces.iter().find(|f| (f.centroid.z - z).abs() < 1e-6);
        Target::Faces {
            part,
            faces: vec![hit.unwrap().id],
        }
    };
    let (a, b) = (near(&w, 0, 10.0), near(&w, 1, 10.2));
    for (gap_limit, touches) in [(0.15, false), (0.25, true)] {
        w.apply(Command::AddJoint {
            study,
            name: "Glue".into(),
            a: a.clone(),
            b: b.clone(),
            kind: JointKind::Bonded,
            gap_limit: Some(gap_limit),
        });
        assert_eq!(w.joints()[0].facts.is_some(), touches);
        w.s.undo().unwrap();
    }
}

#[test]
fn overlaps_just_below_and_above_the_limit() {
    if !gmsh() {
        return;
    }
    let pair = |depth: f64| {
        world(&[
            cube([0.0; 3], [10.0; 3]),
            cube([2.0, 2.0, 10.0 - depth], [6.0, 6.0, 10.0]),
        ])
    };
    let w = pair(0.0099);
    assert!((w.facts().overlap - 0.0099).abs() < 1e-9);
    close(w.facts().area, 36.0, 1e-9);
    assert!(w.overlaps().is_empty());
    let w = pair(0.0101);
    let o = w.overlaps()[0];
    assert!((o.depth - 0.0101).abs() < 1e-6, "{o:?}");
    close(o.volume, 36.0 * 0.0101, 1e-5);
    let line = &run_problems(w.s.project(), w.study)[0];
    assert!(
        line.contains("'Body 1' and 'Body 2' go into each other by 0.0101 mm"),
        "{line}"
    );
    // Deep ones: a bar straight through a block, and a ball half inside it.
    let bar = cube([4.0, 4.0, -5.0], [2.0, 2.0, 20.0]);
    let w = world(&[cube([0.0; 3], [10.0; 3]), bar]);
    let o = w.overlaps()[0];
    close(o.volume, 40.0, 1e-6);
    close(o.depth, 4.0, 1e-6); // the sides of the bar are 4 mm from the sides of the block
    let w = world(&[
        cube([0.0; 3], [20.0; 3]),
        Solid::sphere([10.0, 10.0, 20.0], 4.0),
    ]);
    let o = w.overlaps()[0];
    close(o.volume, 2.0 / 3.0 * PI * 64.0, 1e-4);
    close(o.depth, 4.0, 0.02);
}

#[test]
fn three_parts_meeting_at_one_edge() {
    if !gmsh() {
        return;
    }
    // Seen from the front: one wide block below, two blocks side by side on it. The third
    // pair of tests has only an edge in common.
    let w = world(&[
        cube([0.0; 3], [20.0, 10.0, 10.0]),
        cube([0.0, 0.0, 10.0], [10.0; 3]),
        cube([10.0, 0.0, 10.0], [10.0; 3]),
    ]);
    assert_eq!(w.joints().len(), 3);
    for (a, b) in [(0, 1), (0, 2), (1, 2)] {
        close(w.joint(a, b).unwrap().facts.unwrap().area, 100.0, 1e-9);
    }
    let w = world(&[
        cube([0.0; 3], [10.0; 3]),
        cube([10.0, 0.0, 0.0], [10.0; 3]),
        cube([10.0, 0.0, 10.0], [10.0; 3]),
    ]);
    assert!(w.joint(0, 1).is_some() && w.joint(1, 2).is_some());
    assert!(w.joint(0, 2).is_none(), "an edge is no joint");
    assert!(w.overlaps().is_empty());
}

#[test]
fn turned_parts_and_other_round_faces_touch() {
    if !gmsh() {
        return;
    }
    // Both blocks turned and moved together still touch exactly.
    let mut w = world(&[cube([0.0; 3], [10.0; 3]), cube([0.0, 0.0, 10.0], [10.0; 3])]);
    let placement = Placement {
        offset: v(7.0, -3.0, 11.0),
        angles_deg: [20.0, 35.0, 50.0],
    };
    let commands = [0, 1].map(|i| Command::SetPartPlacement {
        part: w.parts[i],
        placement: Some(placement),
    });
    apply_with_joints(&mut w.s, commands.to_vec()).unwrap();
    close(w.facts().area, 100.0, 1e-6);
    assert!(w.facts().gap < 1e-9);
    // A ball in a cup of the same radius: half a sphere.
    let ball = Solid::sphere([0.0, 0.0, 10.0], 5.0);
    let cup = cube([-10.0, -10.0, 0.0], [20.0, 20.0, 10.0]).cut(ball.clone());
    let w = world(&[cup, ball]);
    close(w.facts().area, 2.0 * PI * 25.0, 0.03);
    assert!(w.overlaps().is_empty());
    // A round bar in half a groove, 3 mm of its length.
    let bar = Solid::cylinder([0.0, 0.0, 5.0], [100.0, 0.0, 0.0], 5.0);
    let groove = cube([50.0, -10.0, -5.0], [3.0, 20.0, 10.0]).cut(bar.clone());
    let w = world(&[bar, groove]);
    close(w.facts().area, PI * 5.0 * 3.0, 0.03);
}

#[test]
fn changes_and_joints_are_one_undo_step() {
    if !gmsh() {
        return;
    }
    let mut w = world(&[cube([0.0; 3], [10.0; 3]), cube([0.0, 0.0, 10.0], [10.0; 3])]);
    let mut sliding = w.joints()[0].clone();
    sliding.kind = JointKind::Sliding;
    let c = Command::UpdateJoint {
        id: sliding.id,
        name: sliding.name.clone(),
        a: sliding.a.clone(),
        b: sliding.b.clone(),
        kind: sliding.kind,
        gap_limit: None,
    };
    w.apply(c);
    let before = w.s.project().clone();
    // Slid by half its width: the joint keeps its type and gets its new area.
    w.place(1, Placement::moved(v(5.0, 0.0, 0.0)));
    assert_eq!(w.joints()[0].kind, JointKind::Sliding);
    close(w.facts().area, 50.0, 1e-9);
    w.s.undo().unwrap();
    assert_eq!(w.s.project(), &before);
    // A part from another file joins the study and is joined to what it touches.
    let lid = build_step(&cube([0.0, 0.0, 20.0], [10.0, 10.0, 1.0])).unwrap();
    let c = import(w.s.project(), "lid.step", &lid, w.study);
    w.apply(c);
    assert_eq!(w.joints().len(), 2);
    assert_eq!(w.joints()[1].name, "Body 2 \u{2013} lid");
    w.s.undo().unwrap();
    assert_eq!(w.s.project(), &before);
    // A changed file: the upper block is wider, and its type of joint stays.
    let changed = [
        cube([0.0; 3], [10.0; 3]),
        cube([0.0, 0.0, 10.0], [10.0, 12.0, 10.0]),
    ];
    let bytes = build_step_bodies(&changed).unwrap();
    let update = replace_file(w.s.project(), w.parts[0], "v2.step", &bytes).unwrap();
    let c = update.command(vec![w.study]);
    w.apply(c);
    assert_eq!(w.joints()[0].kind, JointKind::Sliding);
    close(w.facts().area, 100.0, 1e-9);
    // Nothing to refresh: no commands. Out of date after a plain command: one.
    assert!(
        with_joints(w.s.project(), vec![])
            .unwrap()
            .commands
            .is_empty()
    );
    let placement = Some(Placement::moved(v(0.0, 0.0, 3.0)));
    let part = w.parts[1];
    w.s.apply(Command::SetPartPlacement { part, placement })
        .unwrap();
    let lines = run_problems(w.s.project(), w.study);
    assert!(
        lines[0].contains("do not match its parts any more"),
        "{lines:?}"
    );
    assert_eq!(
        with_joints(w.s.project(), vec![]).unwrap().commands.len(),
        1
    );
}

#[test]
fn a_part_that_touches_nothing_is_named() {
    if !gmsh() {
        return;
    }
    let mut w = world(&[
        cube([0.0; 3], [10.0; 3]),
        cube([0.0, 0.0, 10.0], [10.0; 3]),
        cube([0.0, 0.0, 25.0], [10.0; 3]),
    ]);
    let part = w.parts[0];
    let face = w.s.project().part(part).unwrap().faces[0].id;
    w.apply(Command::AddFixture {
        study: w.study,
        name: "Base".into(),
        target: Target::Faces {
            part,
            faces: vec![face],
        },
        kind: FixtureKind::Fixed,
    });
    assert_eq!(
        run_problems(w.s.project(), w.study),
        [
            "The part 'Body 3' is not held or joined. Add a joint, a connector or a fixture, or \
          remove it from this study."
        ]
    );
    w.place(2, Placement::moved(v(0.0, 0.0, -5.0)));
    assert!(run_problems(w.s.project(), w.study).is_empty());
}

#[test]
fn one_body_can_be_used_twice() {
    if !gmsh() {
        return;
    }
    let mut w = world(&[cube([0.0; 3], [10.0; 3]), cube([30.0, 0.0, 0.0], [5.0; 3])]);
    // The same file again; its first body is put on top of the first part.
    let bytes = w.s.project().part(w.parts[0]).unwrap().step.bytes.clone();
    let c = import(w.s.project(), "all.step", &bytes, w.study);
    let (out, _) = apply_with_joints(&mut w.s, vec![c]).unwrap();
    // The copies fill the same space as the originals; also when they are moved by less than
    // the gap limit.
    assert_eq!(w.overlaps().len(), 2);
    assert!(w.overlaps()[0].depth > 1.0, "{:?}", w.overlaps());
    w.apply(Command::SetPartPlacement {
        part: PartId(out[0].created[0]),
        placement: Some(Placement::moved(v(0.002, 0.0, 0.0))),
    });
    assert_eq!(w.overlaps().len(), 2);
    assert!(w.overlaps()[0].depth > 1.0, "{:?}", w.overlaps());
    for (id, x) in out[0].created.iter().zip([0.0, 1.0]) {
        w.apply(Command::SetPartPlacement {
            part: PartId(*id),
            placement: Some(Placement::moved(v(x, 0.0, 10.0))),
        });
    }
    assert!(w.overlaps().is_empty(), "{:?}", w.overlaps());
    let first = w.joints().iter().find(|j| j.name.starts_with("Body 1"));
    close(first.unwrap().facts.unwrap().area, 100.0, 1e-9);
    let found = find_joints(w.s.project(), w.study).unwrap().unwrap();
    assert_eq!(
        found.pairs.len(),
        w.joints().iter().filter(|j| j.facts.is_some()).count()
    );
}
