//! Split lines and split points (issue #327): the pieces, their ids, and everything that
//! reads them. Reference values are exact geometry (areas and lengths of rectangles,
//! circles and cylinders), not published results.
//!
//! Tests that need Gmsh are skipped with a note when it is missing, but fail when
//! `SIMPLESIM_REQUIRE_GMSH=1` (CI sets it).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::f64::consts::PI;

use simplesim_core::run::{FeMesh, RunControl, study_inputs_hash, tri_area};
use simplesim_core::split::plan;
use simplesim_core::*;
use simplesim_mesh::{MeshError, Pick, Solid, build_step, import_cad, mesh_part, split};

fn gmsh_ready() -> bool {
    if simplesim_mesh::is_available() {
        return true;
    }
    if std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1") {
        panic!("Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded");
    }
    eprintln!("SKIPPED: the Gmsh library is not available");
    false
}

fn near(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} is not within {tol} of {b}");
}

const UP: [f64; 3] = [0.0, 0.0, 1.0];

/// A project with one part and one 3D study.
struct World {
    s: Session,
    part: PartId,
    study: StudyId,
}

impl World {
    fn new(solid: &Solid) -> Self {
        let bytes = build_step(solid).unwrap();
        let cad = import_cad("part.step", &bytes).unwrap();
        let mut s = Session::new(Project::new("Splits"));
        let part = Command::AddPart {
            name: "Part".into(),
            step: StepFile::new("part.step", bytes),
            faces: cad.faces,
            edges: cad.edges,
        };
        let part = PartId(s.apply(part).unwrap().created[0]);
        let study = Command::NewStudy {
            name: "Static".into(),
            dimension: Dimension::Solid3d,
            part: Some(part),
            section: None,
        };
        let study = StudyId(s.apply(study).unwrap().created[0]);
        Self { s, part, study }
    }

    fn p(&self) -> &Project {
        self.s.project()
    }

    fn part(&self) -> &Part {
        self.p().part(self.part).unwrap()
    }

    /// The whole flat face with this outward normal.
    fn flat(&self, n: [f64; 3]) -> FaceId {
        let found = self.part().whole_faces().iter().find(|f| {
            f.normal
                .is_some_and(|m| m.minus(Vec3::new(n[0], n[1], n[2])).length() < 1e-9)
        });
        found.unwrap().id
    }

    fn round(&self) -> FaceId {
        let mut faces = self.part().whole_faces().iter();
        faces.find(|f| f.kind == FaceKind::Cylinder).unwrap().id
    }

    fn try_add(&mut self, name: &str, kind: SplitLineKind) -> Result<SplitId, MeshError> {
        let cmd = split::add_line(self.p(), self.part, name, kind)?;
        let out = self.s.apply(cmd).unwrap();
        assert_eq!(self.p().validate(), Vec::new());
        Ok(SplitId(out.created[0]))
    }

    fn add(&mut self, name: &str, kind: SplitLineKind) -> SplitId {
        self.try_add(name, kind).unwrap()
    }

    fn update(&mut self, id: SplitId, kind: SplitLineKind) {
        let cmd = split::update_line(self.p(), id, kind).unwrap();
        self.s.apply(cmd).unwrap();
        assert_eq!(self.p().validate(), Vec::new());
    }

    fn delete(&mut self, id: SplitId) {
        let cmd = split::delete_line(self.p(), id).unwrap();
        self.s.apply(cmd).unwrap();
        assert_eq!(self.p().validate(), Vec::new());
    }

    fn area(&self, id: FaceId) -> f64 {
        self.part().find_face(id).unwrap().area
    }

    /// The areas of the pieces of a face, smallest first.
    fn areas(&self, face: FaceId) -> Vec<f64> {
        let pieces = self.part().pieces_of(face).unwrap_or(vec![face]);
        let mut a: Vec<f64> = pieces.iter().map(|f| self.area(*f)).collect();
        a.sort_by(f64::total_cmp);
        a
    }

    fn pressure(&mut self, name: &str, faces: Vec<FaceId>) {
        let part = self.part;
        self.s
            .apply(Command::AddLoad {
                study: self.study,
                name: name.into(),
                target: Target::Faces { part, faces },
                kind: LoadKind::Pressure { value: 1.0.into() },
            })
            .unwrap();
    }

    fn loaded(&self, name: &str) -> Vec<FaceId> {
        let mut all = self.p().load_cells.iter().flat_map(|c| &c.loads);
        match &all.find(|l| l.name == name).unwrap().target {
            Target::Faces { faces, .. } => faces.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn mesh(&self, size: f64) -> FeMesh {
        let settings = MeshSettings {
            size: MeshSize::Value { size },
            element: ElementOrder::Linear,
            ..Default::default()
        };
        mesh_part(self.part(), &settings, &RunControl::new()).unwrap()
    }
}

fn plane(faces: Vec<FaceId>, axis: PartAxis, position: f64) -> SplitLineKind {
    SplitLineKind::Plane {
        faces,
        plane: SplitPlane::Axis { axis, position },
    }
}

fn circle(face: FaceId, centre: [f64; 3], diameter: f64) -> SplitLineKind {
    SplitLineKind::Circle {
        face,
        centre: Vec3::new(centre[0], centre[1], centre[2]),
        diameter,
    }
}

/// 40 × 30 × 10 plate.
fn plate() -> Solid {
    Solid::cuboid([0.0; 3], [40.0, 30.0, 10.0])
}

/// The plate with a Ø12 hole through its middle.
fn plate_with_hole() -> Solid {
    plate().cut(Solid::cylinder([20.0, 15.0, -1.0], [0.0, 0.0, 12.0], 6.0))
}

/// Ø20 × 50 rod along Z.
fn rod() -> Solid {
    Solid::cylinder([0.0; 3], [0.0, 0.0, 50.0], 10.0)
}

fn triangle_area(m: &FeMesh, t: &[usize; 3]) -> f64 {
    let p = t.map(|i| m.nodes[i]);
    let d = |a: [f64; 3], b: [f64; 3]| [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let (u, v) = (d(p[0], p[1]), d(p[0], p[2]));
    let n = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    0.5 * (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt()
}

/// Checks everything that must hold on any divided part: the pieces fill their face, the
/// volume and outer box are those of the undivided part, faces that are not split are
/// untouched, and the mesh, the drawing and the edges use exactly the part's ids.
/// `curved` is how much smaller than the true area the flat triangles may be: 12 of them
/// round a circle cover 6 sin(30°) / π = 95.5 % of it.
fn check(w: &World, curved: f64) {
    let part = w.part();
    let whole = part.without_splits();
    for f in whole.faces.iter() {
        match part.pieces_of(f.id) {
            None => assert!(part.faces.contains(f)),
            Some(pieces) => {
                let sum: f64 = pieces.iter().map(|p| w.area(*p)).sum();
                near(sum, f.area, 1e-9 * f.area);
            }
        }
    }
    for e in whole.edges.iter() {
        match part.edge_pieces_of(e.id) {
            None => assert!(part.edges.contains(e)),
            Some(pieces) => {
                let length = |p: &PartEdgeId| part.find_edge(*p).unwrap().length;
                let sum: f64 = pieces.iter().map(length).sum();
                near(sum, e.length, 1e-6 * e.length);
            }
        }
    }
    let measured = simplesim_mesh::measure(part, &[], None).unwrap().part;
    let before = simplesim_mesh::measure(&whole, &[], None).unwrap().part;
    near(measured.volume, before.volume, 1e-9 * before.volume);
    near(
        measured.surface_area,
        before.surface_area,
        1e-9 * before.surface_area,
    );

    let mesh = w.mesh(4.0);
    let ids: Vec<FaceId> = mesh.face_tris.keys().copied().collect();
    let mut wanted: Vec<FaceId> = part.faces.iter().map(|f| f.id).collect();
    wanted.sort();
    assert_eq!(ids, wanted);
    for f in part.faces.iter() {
        let a: f64 = mesh.face_tris[&f.id]
            .iter()
            .map(|t| triangle_area(&mesh, t))
            .sum();
        near(
            a,
            f.area,
            if f.kind == FaceKind::Plane && curved == 0.0 {
                1e-9
            } else {
                curved
            } * f.area,
        );
    }
    for (id, segments) in &mesh.edge_lines {
        let e = part.edges.iter().find(|e| e.id == *id).unwrap();
        if e.kind == EdgeKind::Line {
            let d = |[a, b]: &[usize; 2]| {
                let (p, q) = (mesh.nodes[*a], mesh.nodes[*b]);
                ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
            };
            near(segments.iter().map(d).sum(), e.length, 1e-9 * e.length);
        }
    }
    assert_eq!(mesh.edge_lines.len(), part.edges.len());
    let plain = {
        let settings = MeshSettings {
            size: MeshSize::Value { size: 4.0 },
            element: ElementOrder::Linear,
            ..Default::default()
        };
        mesh_part(&whole, &settings, &RunControl::new()).unwrap()
    };
    let bounds = |m: &FeMesh| simplesim_core::run::bounds_of(&m.nodes).unwrap();
    let ((a, b), (c, d)) = (bounds(&mesh), bounds(&plain));
    for k in 0..3 {
        // A corner of a split line can lie further out than the flat sides of the mesh of
        // a round part.
        near(a[k], c[k], 1e-9 + curved * 40.0);
        near(b[k], d[k], 1e-9 + curved * 40.0);
    }

    let drawn = split::import_part(part).unwrap();
    assert_eq!(&drawn.faces, &*part.faces);
    assert_eq!(&drawn.edges, &*part.edges);
    let mut shown = drawn.display.triangle_faces.clone();
    shown.sort();
    shown.dedup();
    assert_eq!(shown, wanted);

    let topology = simplesim_mesh::solid_topology(part).unwrap();
    let mut edges: Vec<u32> = part.edges.iter().map(|e| e.id.0).collect();
    edges.sort();
    assert_eq!(
        topology.edges.iter().map(|e| e.id).collect::<Vec<_>>(),
        edges
    );

    // Saved and opened again, everything is found under the same ids.
    let back = file::from_bytes(&file::to_bytes(w.p()).unwrap()).unwrap();
    let opened = back.part(w.part).unwrap();
    let ids = |p: &Part| p.faces.iter().map(|f| f.id).collect::<Vec<_>>();
    assert_eq!(ids(opened), ids(part));
    let settings = MeshSettings {
        size: MeshSize::Value { size: 4.0 },
        element: ElementOrder::Linear,
        ..Default::default()
    };
    let again = mesh_part(opened, &settings, &RunControl::new()).unwrap();
    assert!(again.face_tris.keys().eq(mesh.face_tris.keys()));
    assert!(again.edge_lines.keys().eq(mesh.edge_lines.keys()));
    assert_eq!(w.mesh(4.0), mesh);
}

#[test]
fn a_plane_cut_on_a_flat_face() {
    if !gmsh_ready() {
        return;
    }
    let mut w = World::new(&plate());
    let top = w.flat(UP);
    w.add("Cut", plane(vec![top], PartAxis::X, 13.0));
    let a = w.areas(top);
    assert_eq!(a.len(), 2);
    near(a[0], 13.0 * 30.0, 1e-9);
    near(a[1], 27.0 * 30.0, 1e-9);
    // Two edges of the top are cut in two and there is one new edge.
    let d = w.part().division.clone().unwrap();
    assert_eq!(d.edge_pieces.len(), 2);
    assert_eq!(w.part().edges.len(), 12 + 2 + 1);
    check(&w, 0.0);
}

#[test]
fn a_plane_parallel_to_a_face_cuts_the_faces_picked_and_no_other() {
    if !gmsh_ready() {
        return;
    }
    let mut w = World::new(&plate());
    let end = w.flat([-1.0, 0.0, 0.0]);
    let sides = vec![
        w.flat(UP),
        w.flat([0.0, -1.0, 0.0]),
        w.flat([0.0, 1.0, 0.0]),
    ];
    let kind = SplitLineKind::Plane {
        faces: sides.clone(),
        plane: SplitPlane::Parallel {
            to: end,
            distance: 8.0,
        },
    };
    w.add("Cut", kind);
    for f in sides {
        let whole = w.area(f);
        near(w.areas(f)[0], whole * 8.0 / 40.0, 1e-9);
    }
    assert_eq!(w.part().division.as_ref().unwrap().face_pieces.len(), 3);
    check(&w, 0.0);
}

#[test]
fn a_circle_on_a_flat_face_inside_over_the_border_and_round_a_hole() {
    if !gmsh_ready() {
        return;
    }
    let mut w = World::new(&plate());
    let top = w.flat(UP);
    // The centre is moved onto the face.
    let id = w.add("Pad", circle(top, [20.0, 15.0, 3.0], 10.0));
    near(w.areas(top)[0], 25.0 * PI, 1e-9);
    check(&w, 0.05);
    // Half of the circle hangs over the edge x = 0.
    w.update(id, circle(top, [0.0, 15.0, 10.0], 10.0));
    near(w.areas(top)[0], 12.5 * PI, 1e-9);
    check(&w, 0.05);

    let mut w = World::new(&plate_with_hole());
    let top = w.flat(UP);
    w.add("Washer", circle(top, [20.0, 15.0, 10.0], 20.0));
    near(w.areas(top)[0], (100.0 - 36.0) * PI, 1e-9);
    check(&w, 0.05);
    // A circle that crosses the hole.
    w.add("Off", circle(top, [26.0, 15.0, 10.0], 6.0));
    check(&w, 0.05);
}

#[test]
fn a_line_between_two_points_runs_on_to_the_edges() {
    if !gmsh_ready() {
        return;
    }
    let mut w = World::new(&plate());
    let top = w.flat(UP);
    let kind = SplitLineKind::Line {
        face: top,
        from: Vec3::new(10.0, 10.0, 0.0),
        to: Vec3::new(12.0, 12.0, 10.0),
    };
    w.add("Line", kind);
    // y = x cuts off a right triangle with legs of 30 mm.
    near(w.areas(top)[0], 450.0, 1e-9);
    check(&w, 0.0);
}

#[test]
fn an_offset_from_a_straight_edge_and_from_a_round_one() {
    if !gmsh_ready() {
        return;
    }
    let mut w = World::new(&plate_with_hole());
    let top = w.flat(UP);
    let edge = |w: &World, kind: EdgeKind, at: Vec3| {
        let mut edges = w.part().whole_edges().iter();
        edges
            .find(|e| {
                e.kind == kind
                    && match e.circle {
                        Some(c) => c.centre.minus(at).length() < 1e-6,
                        None => e.midpoint.minus(at).length() < 1e-6,
                    }
            })
            .unwrap()
            .id
    };
    let side = edge(&w, EdgeKind::Line, Vec3::new(0.0, 15.0, 10.0));
    let rim = edge(&w, EdgeKind::Arc, Vec3::new(20.0, 15.0, 10.0));
    let offset = |edge, distance| SplitLineKind::Offset {
        face: top,
        edge,
        distance,
    };
    let id = w.add("Strip", offset(side, 5.0));
    near(w.areas(top)[0], 5.0 * 30.0, 1e-9);
    w.add("Ring", offset(rim, 2.0));
    near(w.areas(top)[0], (64.0 - 36.0) * PI, 1e-9);
    check(&w, 0.05);
    // The strip's edge is now in pieces; the whole edge is still the one it is made from.
    w.update(id, offset(side, 6.0));
    assert_eq!(w.areas(top).len(), 3);
    near(w.areas(top)[1], 180.0, 1e-9);

    // On a round end the edge is the outside, and the line is inside it.
    let mut w = World::new(&rod());
    let end = w.flat(UP);
    let rim = edge(&w, EdgeKind::Arc, Vec3::new(0.0, 0.0, 50.0));
    let offset = |distance| SplitLineKind::Offset {
        face: end,
        edge: rim,
        distance,
    };
    let why = w.try_add("Ring", offset(10.0)).unwrap_err().to_string();
    assert!(why.contains("less than the radius"), "{why}");
    w.add("Ring", offset(4.0));
    near(w.areas(end)[0], 36.0 * PI, 1e-9);
    check(&w, 0.05);
}

#[test]
fn plane_cuts_on_round_faces_ignore_the_seam() {
    if !gmsh_ready() {
        return;
    }
    let mut w = World::new(&rod());
    let side = w.round();
    // Across: two shorter cylinders.
    let id = w.add("Band", plane(vec![side], PartAxis::Z, 20.0));
    let a = w.areas(side);
    assert_eq!(a.len(), 2);
    near(a[0], 2.0 * PI * 10.0 * 20.0, 1e-6);
    check(&w, 0.05);
    // Along, off the middle: the arc beyond x = 5 is a third of the circle.
    w.update(id, plane(vec![side], PartAxis::X, 5.0));
    let a = w.areas(side);
    assert_eq!(a.len(), 2, "{a:?}");
    near(a[0], 2.0 * PI * 10.0 * 50.0 / 3.0, 1e-6);
    check(&w, 0.05);
    // Along, through the seam (the seam of an OpenCASCADE cylinder along Z is at +X).
    w.update(id, plane(vec![side], PartAxis::Y, 0.0));
    let a = w.areas(side);
    assert_eq!(a.len(), 2, "{a:?}");
    near(a[0], PI * 10.0 * 50.0, 1e-6);
    check(&w, 0.05);
    // And a band as well: four pieces.
    w.add("Band", plane(vec![side], PartAxis::Z, 20.0));
    assert_eq!(w.areas(side).len(), 4);
    check(&w, 0.05);
    // The bore of a hole.
    let mut w = World::new(&plate_with_hole());
    let bore = w.round();
    w.add("Half", plane(vec![bore, w.flat(UP)], PartAxis::X, 20.0));
    near(w.areas(bore)[0], PI * 6.0 * 10.0, 1e-6);
    check(&w, 0.05);
}

#[test]
fn a_ball_and_a_cone_like_part_can_be_cut() {
    if !gmsh_ready() {
        return;
    }
    let mut w = World::new(&Solid::sphere([0.0; 3], 10.0));
    let ball = w.part().faces[0].id;
    // Archimedes: a zone of height h has the area 2 pi r h.
    let id = w.add("Zone", plane(vec![ball], PartAxis::Z, 3.0));
    near(w.areas(ball)[0], 2.0 * PI * 10.0 * 7.0, 1e-5);
    w.update(id, plane(vec![ball], PartAxis::X, 0.0));
    let a = w.areas(ball);
    assert_eq!(a.len(), 2, "{a:?}");
    near(a[0], 2.0 * PI * 10.0 * 10.0, 1e-5);
    w.mesh(4.0);
}

#[test]
fn lines_that_do_not_divide_a_face_are_refused_in_plain_words() {
    if !gmsh_ready() {
        return;
    }
    let mut w = World::new(&plate_with_hole());
    let top = w.flat(UP);
    let refused = |w: &mut World, kind: SplitLineKind, words: &str| {
        let before = w.p().clone();
        let shown = split::preview_line(w.part(), "Try", &kind, None)
            .unwrap_err()
            .to_string();
        let why = w.try_add("Try", kind).unwrap_err().to_string();
        assert_eq!(shown, why);
        assert!(why.contains(words), "{why}");
        assert_eq!(w.p(), &before);
    };
    let not = "does not divide face";
    refused(&mut w, plane(vec![top], PartAxis::X, 45.0), not);
    refused(&mut w, plane(vec![top], PartAxis::X, 40.0), not);
    refused(&mut w, plane(vec![top], PartAxis::Z, 10.0), not);
    // One of two faces is missed.
    let left = w.flat([-1.0, 0.0, 0.0]);
    refused(&mut w, plane(vec![top, left], PartAxis::X, 10.0), not);
    // A circle inside the hole, one on the rim, and one that holds the whole face.
    refused(&mut w, circle(top, [20.0, 15.0, 10.0], 4.0), not);
    refused(&mut w, circle(top, [20.0, 15.0, 10.0], 12.0), not);
    refused(&mut w, circle(top, [20.0, 15.0, 10.0], 80.0), not);
    refused(
        &mut w,
        plane(vec![top], PartAxis::X, 0.002),
        "too narrow to mesh",
    );
    let bore = w.round();
    refused(&mut w, circle(bore, [20.0, 15.0, 10.0], 4.0), "not flat");
    let same = SplitLineKind::Line {
        face: top,
        from: Vec3::new(5.0, 5.0, 10.0),
        to: Vec3::new(5.0, 5.0, 0.0),
    };
    refused(&mut w, same, "at the same place");
    let far = w.part().edges.iter().find(|e| {
        e.kind == EdgeKind::Line && e.midpoint.minus(Vec3::new(0.0, 15.0, 0.0)).length() < 1e-6
    });
    let far = SplitLineKind::Offset {
        face: top,
        edge: far.unwrap().id,
        distance: 5.0,
    };
    refused(&mut w, far, "not an edge of face");
    // The same line twice.
    w.add("First", plane(vec![top], PartAxis::X, 5.0));
    refused(
        &mut w,
        plane(vec![top], PartAxis::X, 5.0),
        "runs along another split line",
    );
    let again = SplitLineKind::Line {
        face: top,
        from: Vec3::new(5.0, 1.0, 10.0),
        to: Vec3::new(5.0, 2.0, 10.0),
    };
    refused(&mut w, again, "runs along another split line");
}

#[test]
fn pieces_keep_their_ids_when_another_split_is_added_or_removed() {
    if !gmsh_ready() {
        return;
    }
    let mut w = World::new(&plate());
    let top = w.flat(UP);
    let pad = w.add("Pad", circle(top, [30.0, 15.0, 10.0], 8.0));
    let by_area = |w: &World, a: f64| {
        let pieces = w.part().pieces_of(top).unwrap();
        *pieces
            .iter()
            .find(|f| (w.area(**f) - a).abs() < 1e-6)
            .unwrap()
    };
    let disc = by_area(&w, 16.0 * PI);
    let disc_facts = w.part().find_face(disc).unwrap().clone();
    let rest = by_area(&w, 1200.0 - 16.0 * PI);
    w.pressure("Disc", vec![disc]);
    w.pressure("Rest", vec![rest]);
    w.pressure("Side", vec![w.flat([-1.0, 0.0, 0.0])]);
    // A second split away from the disc: the disc is the same piece, the rest is cut.
    let cut = w.add("Cut", plane(vec![top], PartAxis::X, 13.0));
    assert_eq!(w.part().find_face(disc), Some(&disc_facts));
    assert_eq!(w.loaded("Disc"), vec![disc]);
    let two = w.loaded("Rest");
    assert_eq!(two.len(), 2);
    near(
        two.iter().map(|f| w.area(*f)).sum(),
        1200.0 - 16.0 * PI,
        1e-9,
    );
    check(&w, 0.05);
    // Taken away again, the rest is one piece with one load.
    w.delete(cut);
    assert_eq!(w.loaded("Disc"), vec![disc]);
    let one = w.loaded("Rest");
    assert_eq!(one.len(), 1);
    near(w.area(one[0]), 1200.0 - 16.0 * PI, 1e-9);
    // Without the circle the disc's load is on only a piece of the face: it needs faces.
    let cmd = split::delete_line(w.p(), pad).unwrap();
    let lines = plan(w.p(), &cmd).unwrap().lines;
    assert_eq!(lines.len(), 2, "{lines:?}");
    w.delete(pad);
    assert!(w.loaded("Disc").is_empty());
    assert!(w.loaded("Rest").is_empty());
    assert_eq!(w.loaded("Side").len(), 1);
    assert_eq!(w.part(), &w.part().without_splits());
    // Every step is one undo.
    for _ in 0..3 {
        w.s.undo().unwrap();
    }
    assert_eq!(w.loaded("Disc"), vec![disc]);
    assert_eq!(w.loaded("Rest"), vec![rest]);
}

#[test]
fn a_load_on_a_whole_face_stays_on_all_its_pieces_while_splits_change() {
    if !gmsh_ready() {
        return;
    }
    let mut w = World::new(&plate());
    let top = w.flat(UP);
    w.pressure("Top", vec![top]);
    let total = |w: &World| w.loaded("Top").iter().map(|f| w.area(*f)).sum::<f64>();
    let a = w.add("A", plane(vec![top], PartAxis::X, 13.0));
    let b = w.add("B", plane(vec![top], PartAxis::Y, 11.0));
    let c = w.add("C", circle(top, [13.0, 11.0, 10.0], 9.0));
    assert_eq!(w.loaded("Top").len(), 8);
    near(total(&w), 1200.0, 1e-9);
    // Moved: old and new pieces overlap in every way.
    w.update(a, plane(vec![top], PartAxis::X, 21.0));
    assert_eq!(w.loaded("Top").len(), 6);
    near(total(&w), 1200.0, 1e-9);
    w.update(c, circle(top, [21.0, 11.0, 10.0], 9.0));
    assert_eq!(w.loaded("Top").len(), 8);
    // A load on the pieces left of x = 21, then that line moves: only that load is lost.
    let left: Vec<FaceId> = {
        let pieces = w.part().pieces_of(top).unwrap();
        let x = |f: &FaceId| w.part().find_face(*f).unwrap().centroid.x;
        pieces.into_iter().filter(|f| x(f) < 21.0).collect()
    };
    near(left.iter().map(|f| w.area(*f)).sum(), 21.0 * 30.0, 1e-9);
    w.pressure("Left", left);
    let circle_moved = split::update_line(w.p(), c, circle(top, [21.0, 11.0, 10.0], 5.0)).unwrap();
    assert!(plan(w.p(), &circle_moved).unwrap().lines.is_empty());
    w.s.apply(circle_moved).unwrap();
    near(
        w.loaded("Left").iter().map(|f| w.area(*f)).sum(),
        21.0 * 30.0,
        1e-9,
    );
    w.update(a, plane(vec![top], PartAxis::X, 15.0));
    assert!(w.loaded("Left").is_empty());
    assert!(w.p().warnings().iter().any(|l| l.message.contains("Left")));
    near(total(&w), 1200.0, 1e-9);
    for id in [a, b, c] {
        w.delete(id);
    }
    assert_eq!(w.loaded("Top"), vec![top]);
}

#[test]
fn supports_on_edges_follow_their_edge() {
    if !gmsh_ready() {
        return;
    }
    let mut w = World::new(&plate());
    let top = w.flat(UP);
    let front = Vec3::new(20.0, 0.0, 10.0);
    let find = |w: &World, at: Vec3| {
        let mut edges = w.part().edges.iter();
        edges
            .find(|e| e.midpoint.minus(at).length() < 1e-6)
            .unwrap()
            .id
    };
    let (front, back) = (find(&w, front), find(&w, Vec3::new(20.0, 30.0, 0.0)));
    let part = w.part;
    let fix = |w: &mut World, name: &str, edges: Vec<PartEdgeId>| {
        w.s.apply(Command::AddFixture {
            study: w.study,
            name: name.into(),
            target: Target::PartEdges { part, edges },
            kind: FixtureKind::Fixed,
        })
        .unwrap();
    };
    fix(&mut w, "Front", vec![front]);
    fix(&mut w, "Back", vec![back]);
    let on = |w: &World, name: &str| {
        let mut all = w.p().fixture_cells.iter().flat_map(|c| &c.fixtures);
        match &all.find(|f| f.name == name).unwrap().target {
            Target::PartEdges { edges, .. } => edges.clone(),
            other => panic!("{other:?}"),
        }
    };
    let a = w.add("A", plane(vec![top], PartAxis::X, 13.0));
    assert_eq!(on(&w, "Back"), vec![back]);
    let pieces = on(&w, "Front");
    assert_eq!(Some(pieces.clone()), w.part().edge_pieces_of(front));
    // A support on the new edge itself: it follows when another line cuts it.
    let line = find(&w, Vec3::new(13.0, 15.0, 10.0));
    fix(&mut w, "Line", vec![line]);
    let b = w.add("B", plane(vec![top], PartAxis::Y, 10.0));
    let halves = on(&w, "Line");
    assert_eq!(halves.len(), 2);
    let length = |w: &World, e: &PartEdgeId| w.part().find_edge(*e).unwrap().length;
    near(halves.iter().map(|e| length(&w, e)).sum(), 30.0, 1e-9);
    w.delete(b);
    let line = on(&w, "Line");
    assert_eq!(line.len(), 1);
    near(length(&w, &line[0]), 30.0, 1e-9);
    // Moving the line takes that edge away; the front edge is still all of the front.
    w.update(a, plane(vec![top], PartAxis::X, 20.0));
    assert!(on(&w, "Line").is_empty());
    near(
        on(&w, "Front").iter().map(|e| length(&w, e)).sum(),
        40.0,
        1e-9,
    );
    w.delete(a);
    assert_eq!(on(&w, "Front"), vec![front]);
    assert_eq!(on(&w, "Back"), vec![back]);
}

#[test]
fn a_part_without_splits_is_meshed_as_before() {
    if !gmsh_ready() {
        return;
    }
    let mut w = World::new(&plate_with_hole());
    let settings = MeshSettings::default();
    let mesh = |p: &Part| mesh_part(p, &settings, &RunControl::new()).unwrap();
    let before = mesh(w.part());
    let hash = study_inputs_hash(w.p(), w.study).unwrap();
    let top = w.flat(UP);
    let id = w.add("Cut", plane(vec![top], PartAxis::X, 5.0));
    assert_ne!(study_inputs_hash(w.p(), w.study).unwrap(), hash);
    assert_ne!(mesh(w.part()), before);
    // The automatic size is that of the whole part, and so is the note about it.
    assert_eq!(
        simplesim_mesh::automatic_element_size(w.part()).unwrap(),
        simplesim_mesh::automatic_element_size(&w.part().without_splits()).unwrap()
    );
    w.delete(id);
    assert_eq!(study_inputs_hash(w.p(), w.study).unwrap(), hash);
    assert_eq!(mesh(w.part()), before);
}

#[test]
fn a_mesh_control_on_a_piece_makes_only_that_piece_fine() {
    if !gmsh_ready() {
        return;
    }
    let mut w = World::new(&rod());
    let side = w.round();
    w.add("Band", plane(vec![side], PartAxis::X, 5.0));
    let small = w.part().pieces_of(side).unwrap();
    let small = *small
        .iter()
        .min_by(|a, b| w.area(**a).total_cmp(&w.area(**b)))
        .unwrap();
    // The larger piece goes over the seam and is two surfaces in Gmsh.
    for piece in w.part().pieces_of(side).unwrap() {
        let settings = MeshSettings {
            size: MeshSize::Value { size: 5.0 },
            element: ElementOrder::Linear,
            controls: vec![MeshControl {
                region: MeshRegion::Target {
                    target: Target::Faces {
                        part: w.part,
                        faces: vec![piece],
                    },
                },
                size: 1.5,
                growth: 2.0,
            }],
            ..Default::default()
        };
        let mesh = mesh_part(w.part(), &settings, &RunControl::new()).unwrap();
        let mean = |f: FaceId| w.area(f) / mesh.face_tris[&f].len() as f64;
        for other in w.part().pieces_of(side).unwrap() {
            if other != piece {
                assert!(mean(other) > 2.0 * mean(piece), "{piece:?} {small:?}");
            }
        }
        let count = simplesim_mesh::estimate_element_count(w.part(), &settings).unwrap();
        assert!(count > 1000, "{count}");
    }
}

#[test]
fn the_measure_tool_sees_the_pieces() {
    if !gmsh_ready() {
        return;
    }
    let mut w = World::new(&rod());
    let side = w.round();
    w.add("Half", plane(vec![side], PartAxis::X, 0.0));
    let pieces = w.part().pieces_of(side).unwrap();
    assert_eq!(pieces.len(), 2);
    for f in &pieces {
        let m = simplesim_mesh::measure(w.part(), &[Pick::Face(*f)], None).unwrap();
        near(m.items[0].area.unwrap(), PI * 10.0 * 50.0, 1e-6);
        near(
            m.items[0].perimeter.unwrap(),
            2.0 * (PI * 10.0 + 50.0),
            1e-6,
        );
    }
    let whole = simplesim_mesh::measure(w.part(), &[Pick::Face(side)], None);
    assert!(whole.unwrap_err().to_string().contains("no face number"));
    let both = [Pick::Face(pieces[0]), Pick::Face(w.flat(UP))];
    let m = simplesim_mesh::measure(w.part(), &both, None).unwrap();
    near(m.pair.unwrap().distance, 0.0, 1e-9);
}

#[test]
fn things_made_from_a_face_stay_as_they_are_when_it_is_split() {
    if !gmsh_ready() {
        return;
    }
    let mut w = World::new(&rod());
    let (part, study) = (w.part, w.study);
    let (side, end) = (w.round(), w.flat(UP));
    let rim = {
        let mut edges = w.part().edges.iter();
        edges.find(|e| e.kind == EdgeKind::Arc).unwrap().id
    };
    let axis = SpinAxis::Face { part, face: side };
    let group = Command::AddFaceGroup {
        name: "Side".into(),
        part,
        faces: vec![side],
    };
    let group = FaceGroupId(w.s.apply(group).unwrap().created[0]);
    let system = Command::AddCoordinateSystem {
        name: "Rod".into(),
        definition: CsDefinition::FaceEdge {
            part,
            face: side,
            edge: rim,
        },
    };
    let system = CsId(w.s.apply(system).unwrap().created[0]);
    let spin = Command::AddLoad {
        study,
        name: "Spin".into(),
        target: Target::Body,
        kind: LoadKind::Centrifugal {
            rpm: 100.0,
            axis,
            angular_acceleration: 0.0,
        },
    };
    w.s.apply(spin).unwrap();
    let cell = w.p().study(study).unwrap().material_cell;
    let grain = |face: FaceId| Command::SetMaterialOrientation {
        cell,
        orientation: OrientationSource::Face {
            part,
            face: Some(face),
            normal_is: NormalIs::Direction1,
            other: PartAxis::X,
        },
    };
    w.s.apply(grain(end)).unwrap();

    let facts = |w: &World| {
        let mut loads = w.p().load_cells.iter().flat_map(|c| &c.loads);
        let LoadKind::Centrifugal { axis, .. } = &loads.next().unwrap().kind else {
            panic!("not a centrifugal load");
        };
        let axis = simplesim_core::coords::spin_axis(w.p(), axis).unwrap();
        let frame = w.p().coordinate_system(system).unwrap().frame;
        let o = &w.p().material_cell(cell).unwrap().orientation;
        (axis, frame, [o.direction1, o.direction2, o.direction3])
    };
    let before = facts(&w);
    let start = w.p().clone();

    let id = w.add("Half", plane(vec![side, end], PartAxis::X, 1.0));
    assert_eq!(facts(&w), before);
    let members = |w: &World| w.p().face_group(group).unwrap().faces.clone();
    assert_eq!(members(&w), w.part().pieces_of(side).unwrap());
    w.mesh(4.0);

    // The same things picked again on pieces give the same axes, and deleting the split
    // puts them back on the whole faces.
    let piece = w.part().pieces_of(end).unwrap()[1];
    w.s.apply(grain(piece)).unwrap();
    assert_eq!(facts(&w), before);
    w.delete(id);
    assert_eq!(facts(&w), before);
    assert_eq!(members(&w), vec![side]);
    assert_eq!(w.p().material_cells, start.material_cells);
    assert_eq!(w.p().load_cells, start.load_cells);
    assert_eq!(w.p().coordinate_systems, start.coordinate_systems);
    assert_eq!(w.p().parts, start.parts);
}

/// A part from a file made before SimpleSim kept the CAD edges.
#[test]
fn a_part_whose_edges_are_not_known_can_be_split_too() {
    if !gmsh_ready() {
        return;
    }
    let bytes = build_step(&plate()).unwrap();
    let cad = import_cad("part.step", &bytes).unwrap();
    let mut s = Session::new(Project::new("Old"));
    let part = Command::AddPart {
        name: "Part".into(),
        step: StepFile::new("part.step", bytes),
        faces: cad.faces.clone(),
        edges: Vec::new(),
    };
    let part = PartId(s.apply(part).unwrap().created[0]);
    let study = Command::NewStudy {
        name: "Static".into(),
        dimension: Dimension::Solid3d,
        part: Some(part),
        section: None,
    };
    let study = StudyId(s.apply(study).unwrap().created[0]);
    let mut w = World { s, part, study };
    let top = w.flat(UP);
    let along_x = |e: &&PartEdge| e.midpoint.y.abs() < 1e-9 && (e.midpoint.z - 10.0).abs() < 1e-9;
    let edge = cad.edges.iter().find(along_x).unwrap().id;
    let a = w.add("Cut", plane(vec![top], PartAxis::X, 13.0));
    let b = w.add(
        "Offset",
        SplitLineKind::Offset {
            face: top,
            edge,
            distance: 5.0,
        },
    );
    assert_eq!(w.areas(top).len(), 4);
    check(&w, 0.0);
    w.delete(b);
    w.delete(a);
    assert_eq!(*w.part().faces, cad.faces);
    w.mesh(6.0);
}

#[test]
fn a_changed_file_takes_the_split_points_of_its_sections_away() {
    if !gmsh_ready() {
        return;
    }
    let mut w = World::new(&plate());
    let id = section(&mut w, None);
    let mut edges = w.p().section(id).unwrap().edges.iter();
    let edge = edges.find(|e| e.midpoint.y.abs() < 1e-9).unwrap().id;
    let at = SplitAt::Distance { distance: 7.0 };
    let point = split::add_point(w.p(), id, "Point", place(edge, EdgeEnd::Start, at)).unwrap();
    w.s.apply(point).unwrap();
    let pieces = w.p().section(id).unwrap().pieces_of(edge).unwrap();
    let study = Command::NewStudy {
        name: "2D".into(),
        dimension: Dimension::PlaneStress { thickness: 2.0 },
        part: Some(w.part),
        section: Some(id),
    };
    let study = StudyId(w.s.apply(study).unwrap().created[0]);
    w.s.apply(Command::AddLoad {
        study,
        name: "Piece".into(),
        target: Target::Edges {
            section: id,
            edges: vec![pieces[0]],
        },
        kind: LoadKind::Pressure { value: 1.0.into() },
    })
    .unwrap();
    let before = w.p().clone();
    // A hole more: the outer edges are as before.
    let hole = Solid::cylinder([20.0, 15.0, -1.0], [0.0, 0.0, 12.0], 4.0);
    let bytes = build_step(&plate().cut(hole)).unwrap();
    let cad = import_cad("part.step", &bytes).unwrap();
    let step = StepFile::new("part.step", bytes);
    let sections = simplesim_mesh::reimport_sections(&before, w.part, &step, &cad.faces);
    assert_eq!(sections.kept, Vec::<String>::new());
    w.s.apply(Command::ReplacePartGeometry {
        part: w.part,
        step,
        faces: cad.faces,
        edges: cad.edges,
        sections: sections.edges,
    })
    .unwrap();
    let now = w.p().section(id).unwrap();
    assert!(now.split_points.is_empty());
    assert_eq!(now.edges.len(), 5);
    // The hole's edge got the number of a piece that is gone; the load must not go there.
    assert!(now.edge(pieces[0]).is_some());
    let target = |w: &World| w.p().load_cells.last().unwrap().loads[0].target.clone();
    let none = Target::Edges {
        section: id,
        edges: Vec::new(),
    };
    assert_eq!(target(&w), none);
    assert_eq!(w.p().validate(), Vec::new());
    w.s.undo().unwrap();
    assert_eq!(w.p(), &before);
}

#[test]
fn the_same_file_again_changes_nothing() {
    if !gmsh_ready() {
        return;
    }
    let mut w = World::new(&plate());
    let top = w.flat(UP);
    w.add("Pad", circle(top, [30.0, 15.0, 10.0], 8.0));
    let id = section(&mut w, None);
    let edge = w.p().section(id).unwrap().edges[0].id;
    let at = SplitAt::Distance { distance: 7.0 };
    let point = split::add_point(w.p(), id, "Point", place(edge, EdgeEnd::Start, at)).unwrap();
    w.s.apply(point).unwrap();
    let before = w.p().clone();
    let step = w.part().step.clone();
    let cad = import_cad("part.step", &step.bytes).unwrap();
    let sections = simplesim_mesh::reimport_sections(&before, w.part, &step, &cad.faces);
    w.s.apply(Command::ReplacePartGeometry {
        part: w.part,
        step,
        faces: cad.faces,
        edges: cad.edges,
        sections: sections.edges,
    })
    .unwrap();
    assert_eq!(w.p().sections, before.sections);
    assert_eq!(w.p().parts, before.parts);
}

#[test]
fn a_changed_file_takes_the_splits_away_and_one_undo_brings_them_back() {
    if !gmsh_ready() {
        return;
    }
    let mut w = World::new(&plate());
    let top = w.flat(UP);
    w.add("Pad", circle(top, [30.0, 15.0, 10.0], 8.0));
    let disc = w.part().pieces_of(top).unwrap();
    let disc = *disc
        .iter()
        .min_by(|a, b| w.area(**a).total_cmp(&w.area(**b)))
        .unwrap();
    w.pressure("Disc", vec![disc]);
    // The new file has two more faces, so new faces take the numbers of the pieces.
    let hole = |x: f64| Solid::cylinder([x, 15.0, -1.0], [0.0, 0.0, 12.0], 3.0);
    let block = Solid::cuboid([0.0; 3], [44.0, 30.0, 10.0]);
    let bytes = build_step(&block.cut(hole(8.0)).cut(hole(36.0))).unwrap();
    let cad = import_cad("part.step", &bytes).unwrap();
    assert!(cad.faces.iter().any(|f| f.id == disc));
    let before = w.p().clone();
    w.s.apply(Command::ReplacePartGeometry {
        part: w.part,
        step: StepFile::new("part.step", bytes),
        faces: cad.faces,
        edges: cad.edges,
        sections: Vec::new(),
    })
    .unwrap();
    assert!(w.part().split_lines.is_empty());
    assert!(w.loaded("Disc").is_empty());
    assert_eq!(w.p().validate(), Vec::new());
    w.mesh(6.0);
    w.s.undo().unwrap();
    assert_eq!(w.p(), &before);
}

#[test]
fn a_part_whose_pieces_do_not_match_is_refused_not_guessed() {
    if !gmsh_ready() {
        return;
    }
    let mut w = World::new(&plate());
    let top = w.flat(UP);
    w.add("Cut", plane(vec![top], PartAxis::X, 13.0));
    let mut part = w.part().clone();
    part.split_lines[0].kind = plane(vec![top], PartAxis::X, 14.0);
    let r = mesh_part(&part, &MeshSettings::default(), &RunControl::new());
    let why = r.unwrap_err().to_string();
    assert!(why.contains("no longer match"), "{why}");
}

// ------------------------------------------------------------------------ 2D sections

/// Adds a section through z = 5 of the part, or the axisymmetric half of a round part.
fn section(w: &mut World, axis: Option<Axis>) -> SectionId {
    let (source, axes) = match axis {
        None => (
            SectionSource::Plane {
                origin: Vec3::new(0.0, 0.0, 5.0),
                normal: Vec3::new(0.0, 0.0, 1.0),
            },
            InPlaneAxes {
                u: Vec3::new(1.0, 0.0, 0.0),
                v: Vec3::new(0.0, 1.0, 0.0),
            },
        ),
        Some(a) => {
            let source = simplesim_mesh::plane_from_axis(&a).unwrap();
            let axes = simplesim_mesh::suggest_axes(w.part(), &source, Some(&a)).unwrap();
            (source, axes)
        }
    };
    let shape = simplesim_mesh::section_shape(w.part(), &source, &axes, axis.as_ref()).unwrap();
    let cmd = Command::AddSection {
        name: "Cut".into(),
        part: w.part,
        source,
        axes,
        axis,
        edges: shape.edges,
    };
    SectionId(w.s.apply(cmd).unwrap().created[0])
}

fn place(edge: EdgeId, from: EdgeEnd, at: SplitAt) -> SplitPointPlace {
    SplitPointPlace { edge, from, at }
}

fn mesh_2d(w: &World, id: SectionId, element: ElementOrder) -> FeMesh {
    let settings = MeshSettings {
        element,
        ..Default::default()
    };
    let sec = w.p().section(id).unwrap();
    simplesim_mesh::mesh_section(w.part(), sec, &settings, &RunControl::new()).unwrap()
}

#[test]
fn a_split_point_by_distance_and_by_percent() {
    if !gmsh_ready() {
        return;
    }
    let mut w = World::new(&plate_with_hole());
    let id = section(&mut w, None);
    let sec = |w: &World| w.p().section(id).unwrap().clone();
    let bottom = sec(&w);
    let bottom = bottom
        .edges
        .iter()
        .find(|e| e.midpoint.y < 1e-9)
        .unwrap()
        .clone();
    near(bottom.start.x, 0.0, 1e-9);
    let before = mesh_2d(&w, id, ElementOrder::Quadratic);
    let ten = SplitAt::Distance { distance: 10.0 };
    let add = |w: &mut World, name: &str, p: SplitPointPlace| {
        let cmd = split::add_point(w.p(), id, name, p)?;
        let out = w.s.apply(cmd).unwrap();
        assert_eq!(w.p().validate(), Vec::new());
        Ok::<_, MeshError>(SplitId(out.created[0]))
    };
    let shown = split::preview_point(
        w.part(),
        &sec(&w),
        "A",
        &place(bottom.id, EdgeEnd::End, ten),
        None,
    );
    let at = shown.unwrap().at;
    near(at[0], 30.0, 1e-9);
    let a = add(&mut w, "A", place(bottom.id, EdgeEnd::End, ten)).unwrap();
    let quarter = SplitAt::Percent { percent: 25.0 };
    let b = add(&mut w, "B", place(bottom.id, EdgeEnd::Start, quarter)).unwrap();
    let pieces = sec(&w).pieces_of(bottom.id).unwrap();
    let length = |w: &World, e: EdgeId| {
        let s = sec(w);
        s.edges.iter().find(|x| x.id == e).unwrap().length
    };
    let lengths: Vec<f64> = pieces.iter().map(|e| length(&w, *e)).collect();
    for (l, want) in lengths.iter().zip([10.0, 20.0, 10.0]) {
        near(*l, want, 1e-9);
    }
    // The hole: one point makes two pieces, and the edge starts where the circle does.
    let hole = sec(&w)
        .edges
        .iter()
        .find(|e| e.kind == EdgeKind::Arc)
        .unwrap()
        .clone();
    let c = add(&mut w, "C", place(hole.id, EdgeEnd::Start, quarter)).unwrap();
    let arcs = sec(&w).pieces_of(hole.id).unwrap();
    near(length(&w, arcs[0]), 3.0 * PI, 1e-9);
    near(length(&w, arcs[1]), 9.0 * PI, 1e-9);

    // The mesh and the drawing use the pieces; the area and the size are the same.
    let mesh = mesh_2d(&w, id, ElementOrder::Quadratic);
    let ids: Vec<EdgeId> = mesh.edge_segs.keys().copied().collect();
    let mut wanted: Vec<EdgeId> = sec(&w).edges.iter().map(|e| e.id).collect();
    wanted.sort();
    assert_eq!(ids, wanted);
    let area = |m: &FeMesh| -> f64 {
        let f = m.plane.unwrap();
        m.tris.iter().map(|t| tri_area(&f, &m.nodes, t)).sum()
    };
    near(area(&mesh), area(&before), 0.01 * area(&before));
    let (few, many) = (before.tris.len() as f64, mesh.tris.len() as f64);
    assert!((many / few - 1.0).abs() < 0.1, "{few} {many}");
    let shape = split::divided_section_shape(w.part(), &sec(&w)).unwrap();
    assert_eq!(shape.edges.len(), wanted.len());
    for (e, line) in shape.edges.iter().zip(&shape.outline) {
        let stored = sec(&w).edges.iter().find(|x| x.id == e.id).unwrap().clone();
        near(stored.length, e.length, 1e-9);
        assert!(line.len() >= 2);
    }

    // Refusals.
    let no = |w: &mut World, p: SplitPointPlace, words: &str| {
        let why = add(w, "D", p).unwrap_err().to_string();
        assert!(why.contains(words), "{why}");
    };
    no(
        &mut w,
        place(bottom.id, EdgeEnd::Start, ten),
        "at the same place",
    );
    let long = SplitAt::Distance { distance: 40.0 };
    no(
        &mut w,
        place(bottom.id, EdgeEnd::Start, long),
        "less than the length",
    );
    let thin = SplitAt::Distance { distance: 1e-4 };
    no(
        &mut w,
        place(bottom.id, EdgeEnd::Start, thin),
        "too close to an end",
    );

    // A load on the last two pieces follows a move of the first point, and needs edges
    // when the point between its pieces and the others moves.
    let part = w.part;
    let study = Command::NewStudy {
        name: "Flat".into(),
        dimension: Dimension::PlaneStress { thickness: 1.0 },
        part: Some(part),
        section: Some(id),
    };
    let study = StudyId(w.s.apply(study).unwrap().created[0]);
    w.s.apply(Command::AddLoad {
        study,
        name: "Right".into(),
        target: Target::Edges {
            section: id,
            edges: pieces[1..].to_vec(),
        },
        kind: LoadKind::Pressure { value: 1.0.into() },
    })
    .unwrap();
    let on = |w: &World| {
        let mut all = w.p().load_cells.iter().flat_map(|c| &c.loads);
        match &all.find(|l| l.name == "Right").unwrap().target {
            Target::Edges { edges, .. } => edges.clone(),
            other => panic!("{other:?}"),
        }
    };
    let twelve = SplitAt::Distance { distance: 12.0 };
    let cmd = split::update_point(w.p(), a, place(bottom.id, EdgeEnd::End, twelve)).unwrap();
    w.s.apply(cmd).unwrap();
    near(on(&w).iter().map(|e| length(&w, *e)).sum(), 30.0, 1e-9);
    let cmd = split::update_point(w.p(), b, place(bottom.id, EdgeEnd::Start, twelve)).unwrap();
    w.s.apply(cmd).unwrap();
    assert!(on(&w).is_empty());
    for x in [a, b, c] {
        let cmd = split::delete_point(w.p(), x).unwrap();
        w.s.apply(cmd).unwrap();
        assert_eq!(w.p().validate(), Vec::new());
    }
    assert_eq!(sec(&w), sec(&w).without_splits());
    assert_eq!(mesh_2d(&w, id, ElementOrder::Quadratic), before);
}

#[test]
fn a_split_point_on_the_edge_of_a_round_body() {
    if !gmsh_ready() {
        return;
    }
    let mut w = World::new(&rod());
    let axis = Axis {
        origin: Vec3::default(),
        direction: Vec3::new(0.0, 0.0, 1.0),
    };
    let id = section(&mut w, Some(axis));
    let edges = w.p().section(id).unwrap().edges.clone();
    let side = edges.iter().find(|e| {
        let (a, b) = (e.start, e.end);
        (a.x.hypot(a.y) - 10.0).abs() < 1e-9 && (b.x.hypot(b.y) - 10.0).abs() < 1e-9
    });
    let side = side.unwrap().id;
    let forty = SplitAt::Percent { percent: 40.0 };
    let cmd = split::add_point(w.p(), id, "P", place(side, EdgeEnd::Start, forty)).unwrap();
    w.s.apply(cmd).unwrap();
    let mesh = mesh_2d(&w, id, ElementOrder::Linear);
    let pieces = w.p().section(id).unwrap().pieces_of(side).unwrap();
    for (e, want) in pieces.iter().zip([20.0, 30.0]) {
        let length: f64 = mesh.edge_segs[e]
            .iter()
            .map(|[a, b]| (mesh.nodes[*a][2] - mesh.nodes[*b][2]).abs())
            .sum();
        near(length, want, 1e-9);
    }
}

#[test]
fn a_section_made_from_a_split_face_is_the_whole_face() {
    if !gmsh_ready() {
        return;
    }
    let mut w = World::new(&plate_with_hole());
    let top = w.flat(UP);
    w.add("Cut", plane(vec![top], PartAxis::X, 5.0));
    let piece = w.part().pieces_of(top).unwrap()[0];
    let axes = InPlaneAxes {
        u: Vec3::new(1.0, 0.0, 0.0),
        v: Vec3::new(0.0, 1.0, 0.0),
    };
    for face in [top, piece] {
        let source = SectionSource::FlatFace { face };
        let shape = simplesim_mesh::section_shape(w.part(), &source, &axes, None).unwrap();
        near(shape.area, 1200.0 - 36.0 * PI, 1e-9);
        assert_eq!(shape.edges.len(), 5);
    }
}
