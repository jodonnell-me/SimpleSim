//! The thickness of curved sheets that are thicker in one place, and of curved sheets with real
//! ribs, measured from the inside and from the outside (issue #363, third review). All reference
//! values are the sizes of the shapes drawn here.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::f64::consts::PI;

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
    assert_eq!(bodies.len(), 1);
    let mut s = Session::new(Project::new("t"));
    s.apply(Command::AddBodies {
        step: StepFile::new("part.step", bytes),
        bodies: new_bodies(s.project(), "part.step", &bodies, &[0]),
        studies: vec![],
    })
    .unwrap();
    s.project().parts[0].clone()
}

/// The largest round face with this radius.
fn round(p: &Part, r: f64) -> FaceId {
    (p.faces.iter())
        .filter(|f| f.radius.is_some_and(|x| (x - r).abs() < 1e-6))
        .max_by(|a, b| a.area.total_cmp(&b.area))
        .unwrap_or_else(|| panic!("no face with radius {r}: {:#?}", p.faces))
        .id
}

fn picked(p: &Part, f: FaceId) -> (FaceThickness, PickedShell) {
    let r = pick_shell(
        p,
        &[f],
        DisplayUnits::default(),
        &run::RunControl::default(),
    )
    .unwrap();
    (r.measured[0].clone(), r)
}

/// What is wrong with the answer for a sheet of `t` that is `more` in one place.
fn wrong(p: &Part, f: FaceId, t: f64, more: f64) -> Option<String> {
    let (m, r) = picked(p, f);
    let from_to = matches!(m.found, SheetThickness::Varies(a, b)
        if (a - t).abs() < 1e-6 * t && (b - more).abs() < 1e-3 * t);
    let words = r.notes.len() == 1 && r.notes[0].contains("not equally thick");
    let open = r.faces[0].thickness().is_none();
    (!(from_to && words && open)).then(|| format!("{:?}, {:?}", m.found, r.notes))
}

/// `Box`es and round pieces in Gmsh's script language, joined and cut.
struct Script(String, usize);

impl Script {
    fn new() -> Self {
        Self(String::new(), 0)
    }

    /// A cylinder along Z from `z` with this height, radius and angle.
    fn round(&mut self, z: f64, height: f64, r: f64, angle: f64) -> usize {
        self.add(&format!(
            "Cylinder(#) = {{0,0,{z}, 0,0,{height}, {r}, {angle}}};"
        ))
    }

    fn block(&mut self, at: [f64; 3], size: [f64; 3]) -> usize {
        let [x, y, z] = at;
        let [a, b, c] = size;
        self.add(&format!("Box(#) = {{{x},{y},{z}, {a},{b},{c}}};"))
    }

    fn add(&mut self, line: &str) -> usize {
        self.1 += 1;
        self.0 += &line.replace('#', &self.1.to_string());
        self.0.push('\n');
        self.1
    }

    fn two(&mut self, what: &str, a: usize, b: usize) -> usize {
        self.1 += 1;
        self.0 += &format!(
            "Boolean{what}({}) = {{ Volume{{{a}}}; Delete; }}{{ Volume{{{b}}}; Delete; }};\n",
            self.1
        );
        self.1
    }

    fn part(&self) -> Part {
        solid(&self.0)
    }
}

/// A tube, or a piece of one with this angle: a wall of `t` outside radius `r`, `more` thick in
/// the first `share` of its angle or its length; the step is on the outside or the inside.
#[allow(clippy::too_many_arguments)]
fn tube(
    r: f64,
    t: f64,
    more: f64,
    angle: f64,
    length: f64,
    share: f64,
    along: bool,
    outside: bool,
) -> Part {
    let (part_angle, part_length) = if along {
        (angle, share * length)
    } else {
        (share * angle, length)
    };
    let mut s = Script::new();
    if outside {
        let wall = s.round(0.0, length, r + t, angle);
        let thick = s.round(0.0, part_length, r + more, part_angle);
        let all = s.two("Union", wall, thick);
        let bore = s.round(-1.0, length + 2.0, r, 2.0 * PI);
        s.two("Difference", all, bore);
    } else {
        // The same wall, from r + e to r + e + t, with the step inwards.
        let e = more - t;
        let wall = s.round(0.0, length, r + e + t, angle);
        let bore = s.round(-1.0, length + 2.0, r + e, 2.0 * PI);
        let wall = s.two("Difference", wall, bore);
        let thick = s.round(0.0, part_length, r + e + t / 2.0, part_angle);
        let bore = s.round(-1.0, length + 2.0, r, 2.0 * PI);
        let thick = s.two("Difference", thick, bore);
        s.two("Union", wall, thick);
    }
    s.part()
}

/// A bent sheet with flat arms of 20 on both sides, thicker over the first `share` of its width.
fn bracket(r: f64, t: f64, more: f64, width: f64, share: f64, outside: bool) -> Part {
    let mut s = Script::new();
    // The sheet, and the thicker part of it, each as a bend with its arms.
    let mut piece = |r: f64, t: f64, width: f64| {
        let bend = s.round(0.0, width, r + t, PI / 2.0);
        let bore = s.round(-1.0, width + 2.0, r, 2.0 * PI);
        let bend = s.two("Difference", bend, bore);
        let one = s.block([-20.0, r, 0.0], [20.0, t, width]);
        let other = s.block([r, -20.0, 0.0], [t, 20.0, width]);
        let all = s.two("Union", bend, one);
        s.two("Union", all, other)
    };
    let (thin, thick) = if outside {
        (piece(r, t, width), piece(r, more, share * width))
    } else {
        (piece(r + more - t, t, width), piece(r, more, share * width))
    };
    s.two("Union", thin, thick);
    s.part()
}

const SHARES: [f64; 3] = [0.2, 0.45, 0.55];

/// The four tubes of the review with their own steps, a very small step and one of half the thickness.
/// Every pull request runs a part of them, `nightly` the others: the large step, and those with more than
/// half of the face thicker, but for one tube.
fn thicker_tubes(nightly: bool) {
    if !gmsh() {
        return;
    }
    let mut bad = Vec::new();
    let mut count = 0;
    for (r, t, own) in [
        (10.0, 2.0, 2.5),
        (3.0, 1.0, 1.5),
        (50.0, 5.0, 6.0),
        (20.0, 3.0, 3.4),
    ] {
        for share in SHARES {
            for more in [own, 1.1 * t, 1.5 * t] {
                let late = more == 1.5 * t || share > 0.5 && r != 10.0;
                if late != nightly {
                    continue;
                }
                // The step of the review itself at one share is enough.
                if more == own && share != 0.45 {
                    continue;
                }
                for along in [false, true] {
                    for outside in [true, false] {
                        // Each thicker part is wider than three times the thickness.
                        let p = tube(r, t, more, 2.0 * PI, 20.0 * t, share, along, outside);
                        // The face without the step: the inner one, or the outer one.
                        let f = round(&p, if outside { r } else { r + more });
                        count += 1;
                        if let Some(why) = wrong(&p, f, t, more) {
                            bad.push(format!(
                                "R{r} t {t}, {more:.2} over {share} along {along} outside \
                                 {outside}: {why}"
                            ));
                        }
                    }
                }
            }
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {count}:\n{}",
        bad.len(),
        bad.join("\n")
    );
}

#[test]
fn tubes_that_are_thicker_on_one_side_have_no_one_thickness() {
    thicker_tubes(false);
}

#[test]
#[ignore = "nightly: a minute"]
fn more_tubes_that_are_thicker_on_one_side() {
    thicker_tubes(true);
}

#[test]
fn bends_that_are_thicker_over_a_part_have_no_one_thickness() {
    // Radius 4, 2 thick, 60 wide, and 3 thick over 24.
    thicker_bends(4.0, 2.0);
}

#[test]
#[ignore = "nightly: half a minute"]
fn tight_bends_that_are_thicker_over_a_part() {
    thicker_bends(0.4, 2.0);
}

fn thicker_bends(r: f64, t: f64) {
    if !gmsh() {
        return;
    }
    let mut bad = Vec::new();
    for share in [0.2, 0.4, 0.45, 0.55] {
        for more in [1.1 * t, 1.5 * t] {
            for outside in [true, false] {
                let p = bracket(r, t, more, 60.0, share, outside);
                let f = round(&p, if outside { r } else { r + more });
                if let Some(why) = wrong(&p, f, t, more) {
                    bad.push(format!("{more:.1} over {share} outside {outside}: {why}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn balls_with_a_thicker_cap_have_no_one_thickness() {
    if !gmsh() {
        return;
    }
    let mut bad = Vec::new();
    for share in SHARES {
        for more in [2.2, 2.5, 3.0] {
            for outside in [true, false] {
                // The step runs at the height above which this share of the ball lies.
                let e = more - 2.0;
                let (r, back) = if outside {
                    (10.0, 12.0)
                } else {
                    (10.0 + e, 10.0 + e)
                };
                let height = back * (1.0 - 2.0 * share);
                let mut s = Script::new();
                let ball = |s: &mut Script, r: f64| s.add(&format!("Sphere(#) = {{0,0,0, {r}}};"));
                let wall = ball(&mut s, r + 2.0);
                let bore = ball(&mut s, r);
                let wall = s.two("Difference", wall, bore);
                let cap = ball(&mut s, if outside { 10.0 + more } else { r + 1.0 });
                let bore = ball(&mut s, if outside { 11.0 } else { 10.0 });
                let cap = s.two("Difference", cap, bore);
                let above = s.block([-20.0, -20.0, height], [40.0, 40.0, 40.0]);
                let cap = s.two("Intersection", cap, above);
                s.two("Union", wall, cap);
                let p = s.part();
                let f = round(&p, if outside { 10.0 } else { r + 2.0 });
                if let Some(why) = wrong(&p, f, 2.0, more) {
                    bad.push(format!("{more} over {share} outside {outside}: {why}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.join("\n"));
}

/// The thickness is `t`, and about `share` of the face has walls behind it, each between two
/// different faces.
fn ribbed(what: &str, p: &Part, f: FaceId, t: f64, share: f64) {
    let (m, r) = picked(p, f);
    println!(
        "{what}: {:?}, covered {:.4} of {share:.4}",
        m.found, m.covered
    );
    assert!(
        (m.constant().expect(what) - t).abs() < 1e-6 * t,
        "{what}: {m:?}"
    );
    assert!(
        m.extra.iter().all(|w| w.sides[0] != w.sides[1]),
        "{what}: {m:?}"
    );
    assert!((m.covered - share).abs() < 0.03, "{what}: {}", m.covered);
    assert!(r.notes[0].contains("wall or rib"), "{what}: {:?}", r.notes);
}

#[test]
fn real_ribs_on_curved_sheets_leave_the_thickness_as_it_is() {
    if !gmsh() {
        return;
    }
    for (r, t, w) in [(20.0, 3.0, 3.0), (10.0, 2.0, 3.0), (50.0, 5.0, 4.0)] {
        let around = 2.0 * PI;
        let long = 100.0;
        // Along the tube, on the outside and on the inside.
        let mut s = Script::new();
        let tube = s.round(0.0, long, r + t, around);
        let rib = s.block([0.0, -w / 2.0, 0.0], [r + t + 4.0 * t, w, long]);
        let all = s.two("Union", tube, rib);
        let bore = s.round(-1.0, long + 2.0, r, around);
        s.two("Difference", all, bore);
        let p = s.part();
        ribbed("rib outside", &p, round(&p, r), t, w / (around * (r + t)));
        let mut s = Script::new();
        let tube = s.round(0.0, long, r + t, around);
        let bore = s.round(-1.0, long + 2.0, r, around);
        let room = s.block([0.4 * r, -w / 2.0, -1.0], [2.0 * r, w, long + 2.0]);
        let bore = s.two("Difference", bore, room);
        s.two("Difference", tube, bore);
        let p = s.part();
        ribbed("rib inside", &p, round(&p, r + t), t, w / (around * r));

        // Round the tube.
        let mut s = Script::new();
        let tube = s.round(0.0, long, r + t, around);
        let ring = s.round(40.0, w, r + 5.0 * t, around);
        let all = s.two("Union", tube, ring);
        let bore = s.round(-1.0, long + 2.0, r, around);
        s.two("Difference", all, bore);
        let p = s.part();
        ribbed("ring outside", &p, round(&p, r), t, w / long);
        let mut s = Script::new();
        let tube = s.round(0.0, long, r + t, around);
        let one = s.round(-1.0, 41.0, r, around);
        let other = s.round(40.0 + w, long, r, around);
        let rest = s.round(-1.0, long + 2.0, 0.4 * r, around);
        let one = s.two("Union", one, rest);
        let bore = s.two("Union", one, other);
        s.two("Difference", tube, bore);
        let p = s.part();
        ribbed("ring inside", &p, round(&p, r + t), t, w / long);
    }
}

#[test]
fn webs_and_round_ribs_leave_the_thickness_as_it_is() {
    if !gmsh() {
        return;
    }
    for (r, t, w) in [(10.0, 2.0, 2.0), (4.0, 2.0, 3.0), (30.0, 3.0, 3.0)] {
        let quarter = PI / 2.0;
        let mut s = Script::new();
        let bend = s.round(0.0, 60.0, r + t, quarter);
        let web = s.round(25.0, w, r + 5.0 * t, quarter);
        let all = s.two("Union", bend, web);
        let bore = s.round(-1.0, 62.0, r, 2.0 * PI);
        s.two("Difference", all, bore);
        let p = s.part();
        ribbed("web outside", &p, round(&p, r), t, w / 60.0);
        let mut s = Script::new();
        let bend = s.round(0.0, 60.0, r + t, quarter);
        let one = s.round(-1.0, 26.0, r, 2.0 * PI);
        let other = s.round(25.0 + w, 60.0, r, 2.0 * PI);
        let bend = s.two("Difference", bend, one);
        s.two("Difference", bend, other);
        let p = s.part();
        ribbed("web inside", &p, round(&p, r + t), t, w / 60.0);
    }
}

#[test]
fn a_rib_with_round_ends_is_a_wall() {
    if !gmsh() {
        return;
    }
    let mut s = Script::new();
    let plate = s.block([0.0, 0.0, 0.0], [80.0, 60.0, 2.0]);
    let rib = s.block([20.0, 28.0, -8.0], [40.0, 4.0, 8.0]);
    let one = s.add("Cylinder(#) = {20,30,-8, 0,0,8, 2};");
    let other = s.add("Cylinder(#) = {60,30,-8, 0,0,8, 2};");
    let rib = s.two("Union", rib, one);
    let rib = s.two("Union", rib, other);
    s.two("Union", plate, rib);
    let p = s.part();
    let top = |p: &Part| {
        (p.faces.iter())
            .find(|f| f.normal.is_some_and(|n| n.z > 0.9) && f.centroid.z > 1.9)
            .unwrap()
            .id
    };
    ribbed("round ends", &p, top(&p), 2.0, (160.0 + 4.0 * PI) / 4800.0);
}

#[test]
fn a_thicker_bend_that_goes_on_into_the_arms_is_no_wall_behind_the_arms() {
    if !gmsh() {
        return;
    }
    // The bend is 3 thick and so are the first few mm of both arms. Behind an arm alone that is a
    // narrow strip, but the thicker part is much wider.
    for strip in [2.0, 3.0, 4.0, 5.0] {
        for outside in [true, false] {
            let (r, t, more) = (6.0, 2.0, 3.0);
            // The radius of the face that has no step.
            let smooth = if outside { r } else { r + more };
            let mut s = Script::new();
            let mut piece = |r: f64, t: f64, arm: f64| {
                let bend = s.round(0.0, 40.0, r + t, PI / 2.0);
                let bore = s.round(-1.0, 42.0, r, 2.0 * PI);
                let bend = s.two("Difference", bend, bore);
                let one = s.block([-arm, r, 0.0], [arm, t, 40.0]);
                let other = s.block([r, -arm, 0.0], [t, arm, 40.0]);
                let all = s.two("Union", bend, one);
                s.two("Union", all, other)
            };
            let thin = piece(if outside { r } else { r + 1.0 }, t, 40.0);
            let thick = piece(r, more, strip);
            s.two("Union", thin, thick);
            let p = s.part();
            let arm = (p.faces.iter())
                .find(|f| {
                    f.normal.is_some_and(|n| n.y.abs() > 0.9)
                        && (f.centroid.y - smooth).abs() < 1e-6
                })
                .unwrap()
                .id;
            assert_eq!(
                wrong(&p, arm, t, more),
                None,
                "strip {strip} outside {outside}"
            );
        }
    }
}

#[test]
fn a_thicker_arm_that_goes_on_into_the_bend_is_no_wall_behind_the_bend() {
    if !gmsh() {
        return;
    }
    // One arm is 3 thick, and so are the first degrees of the bend.
    for degrees in [15.0, 25.0, 40.0] {
        let (r, t, more) = (6.0, 2.0, 3.0);
        let mut s = Script::new();
        let bend = s.round(0.0, 40.0, r + t, PI / 2.0);
        let thick = s.round(0.0, 40.0, r + more, degrees * PI / 180.0);
        let bend = s.two("Union", bend, thick);
        let bore = s.round(-1.0, 42.0, r, 2.0 * PI);
        let bend = s.two("Difference", bend, bore);
        let one = s.block([-40.0, r, 0.0], [40.0, t, 40.0]);
        let other = s.block([r, -40.0, 0.0], [more, 40.0, 40.0]);
        let all = s.two("Union", bend, one);
        s.two("Union", all, other);
        let p = s.part();
        assert_eq!(wrong(&p, round(&p, r), t, more), None, "{degrees}");
    }
}

#[test]
fn a_web_along_a_bracket_is_a_wall_behind_the_bend_and_the_arms() {
    if !gmsh() {
        return;
    }
    let (r, t, w) = (6.0, 2.0, 3.0);
    let mut s = Script::new();
    let mut piece = |t: f64, z: f64, width: f64| {
        let bend = s.round(z, width, r + t, PI / 2.0);
        let bore = s.round(-1.0, 42.0, r, 2.0 * PI);
        let bend = s.two("Difference", bend, bore);
        let one = s.block([-30.0, r, z], [30.0, t, width]);
        let other = s.block([r, -30.0, z], [t, 30.0, width]);
        let all = s.two("Union", bend, one);
        s.two("Union", all, other)
    };
    let sheet = piece(t, 0.0, 40.0);
    let web = piece(5.0 * t, 18.0, w);
    s.two("Union", sheet, web);
    let p = s.part();
    ribbed("web behind the bend", &p, round(&p, r), t, w / 40.0);
    let arm = (p.faces.iter())
        .find(|f| f.normal.is_some_and(|n| n.y < -0.9) && (f.centroid.y - r).abs() < 1e-6)
        .unwrap()
        .id;
    ribbed("web behind an arm", &p, arm, t, w / 40.0);
}

#[test]
fn a_rib_with_a_wider_foot_and_a_slant_is_a_wall() {
    if !gmsh() {
        return;
    }
    // 3 wide at its end, 3.6 near the plate, and a slanting foot from there to 4.8.
    let p = solid(
        "Point(1) = {0,0,2};
Point(2) = {80,0,2};
Point(3) = {80,0,0};
Point(4) = {42.4,0,0};
Point(5) = {41.8,0,-0.6};
Point(6) = {41.5,0,-9};
Point(7) = {38.5,0,-9};
Point(8) = {38.2,0,-0.6};
Point(9) = {37.6,0,0};
Point(10) = {0,0,0};
Line(1) = {1,2};
Line(2) = {2,3};
Line(3) = {3,4};
Line(4) = {4,5};
Line(5) = {5,6};
Line(6) = {6,7};
Line(7) = {7,8};
Line(8) = {8,9};
Line(9) = {9,10};
Line(10) = {10,1};
Curve Loop(1) = {1,2,3,4,5,6,7,8,9,10};
Plane Surface(1) = {1};
Extrude {0,50,0} { Surface{1}; }
Recursive Delete { Surface{1}; }",
    );
    let top = (p.faces.iter())
        .find(|f| f.normal.is_some_and(|n| n.z > 0.9))
        .unwrap()
        .id;
    ribbed("slanting rib", &p, top, 2.0, 4.8 / 80.0);
}

/// A plate of 80 × 60, 2 thick, with round pieces of radius `r` and 8 high below it.
fn studs(at: &[(f64, f64)], r: f64) -> Part {
    let mut s = Script::new();
    let mut plate = s.block([0.0, 0.0, 0.0], [80.0, 60.0, 2.0]);
    for (x, y) in at {
        let stud = s.add(&format!("Cylinder(#) = {{{x},{y},-8, 0,0,8, {r}}};"));
        plate = s.two("Union", plate, stud);
    }
    s.part()
}

fn top(p: &Part) -> FaceId {
    (p.faces.iter())
        .find(|f| f.normal.is_some_and(|n| n.z > 0.9) && f.centroid.z > 1.9)
        .unwrap()
        .id
}

/// The thickness is 2, and bosses cover this share of the face and are told.
fn bossed(what: &str, p: &Part, share: f64) {
    let (m, r) = picked(p, top(p));
    println!(
        "{what}: {:?}, covered {:.4} of {share:.4}, {:?}",
        m.found, m.covered, r.notes
    );
    assert!((m.constant().expect(what) - 2.0).abs() < 1e-9);
    assert!((m.covered - share).abs() < 0.002, "{what}: {}", m.covered);
    assert_eq!(r.notes.len(), 1);
    assert!(r.notes[0].contains("leaves it out"), "{:?}", r.notes);
}

#[test]
fn round_bosses_on_a_flat_sheet_are_left_out_and_told() {
    if !gmsh() {
        return;
    }
    let area = |r: f64| PI * r * r / 4800.0;
    let one = studs(&[(20.0, 30.0)], 2.0);
    bossed("one", &one, area(2.0));
    let (_, r) = picked(&one, top(&one));
    assert!(
        r.notes[0].starts_with("A boss stands behind"),
        "{:?}",
        r.notes
    );
    let many: Vec<(f64, f64)> = (0..12)
        .map(|i| {
            (
                10.0 + 20.0 * f64::from(i % 4),
                10.0 + 20.0 * f64::from(i / 4),
            )
        })
        .collect();
    bossed("twelve", &studs(&many, 2.5), 12.0 * area(2.5));
    // Three thicknesses are 6: just below it is a boss, and just above a thicker place.
    bossed("5.8 wide", &studs(&[(20.0, 30.0)], 2.9), area(2.9));
    for r in [3.05, 3.5, 8.0] {
        let p = studs(&[(20.0, 30.0)], r);
        assert_eq!(wrong(&p, top(&p), 2.0, 10.0), None, "{r}");
    }

    // Slightly conical.
    let mut s = Script::new();
    let plate = s.block([0.0, 0.0, 0.0], [80.0, 60.0, 2.0]);
    let boss = s.add("Cone(#) = {20,30,-8, 0,0,8, 2, 2.4};");
    s.two("Union", plate, boss);
    bossed("conical", &s.part(), area(2.4));
    // 2 wide at the sheet and 16 at its other end: there is material behind the sheet beside its foot.
    let mut s = Script::new();
    let plate = s.block([0.0, 0.0, 0.0], [80.0, 60.0, 2.0]);
    let boss = s.add("Cone(#) = {20,30,-8, 0,0,8, 8, 1};");
    s.two("Union", plate, boss);
    let p = s.part();
    let (_, r) = picked(&p, top(&p));
    println!("flared: {:?}", r.notes);
    assert!(!r.notes.iter().any(|n| n.contains("boss")), "{:?}", r.notes);

    // Hollow: a nut with a thread hole through the sheet, and one up to the sheet.
    for depth in [12.0, 8.0] {
        let mut s = Script::new();
        let plate = s.block([0.0, 0.0, 0.0], [80.0, 60.0, 2.0]);
        let boss = s.add("Cylinder(#) = {20,30,-8, 0,0,8, 4};");
        let all = s.two("Union", plate, boss);
        let bore = s.add(&format!("Cylinder(#) = {{20,30,-8, 0,0,{depth}, 2}};"));
        s.two("Difference", all, bore);
        let through = if depth > 8.0 { area(2.0) } else { 0.0 };
        let share = (area(4.0) - area(2.0)) / (1.0 - through);
        bossed("hollow", &s.part(), share);
    }
}

#[test]
fn a_boss_needs_a_flat_sheet_and_a_full_round() {
    if !gmsh() {
        return;
    }
    // Half of a round pad at the edge of the sheet.
    let mut s = Script::new();
    let plate = s.block([0.0, 0.0, 0.0], [80.0, 60.0, 2.0]);
    let pad = s.add("Cylinder(#) = {40,0,-8, 0,0,8, 2.5, Pi};");
    s.two("Union", plate, pad);
    let p = s.part();
    let (m, r) = picked(&p, top(&p));
    println!("half: {:?} {:?}", m.found, r.notes);
    assert_eq!(wrong(&p, top(&p), 2.0, 10.0), None);
    // On a tube, seen from the inside and as a peg on the inside.
    let mut s = Script::new();
    let tube = s.round(0.0, 60.0, 23.0, 2.0 * PI);
    let boss = s.add("Cylinder(#) = {0,0,30, 32,0,0, 2.5};");
    let all = s.two("Union", tube, boss);
    let bore = s.round(-1.0, 62.0, 20.0, 2.0 * PI);
    s.two("Difference", all, bore);
    let p = s.part();
    let (m, r) = picked(&p, round(&p, 20.0));
    println!("on a tube: {:?} {:?}", m.found, r.notes);
    assert!(matches!(m.found, SheetThickness::Varies(a, _) if (a - 3.0).abs() < 1e-6));
    assert_eq!(r.faces[0].thickness(), None);
}
