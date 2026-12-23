//! The piece of a part inside a box, for fine models (issue #354). Reference values are
//! exact geometry (rectangles, circles, cylinders), derived here.
//!
//! Tests that need Gmsh are skipped with a note when it is missing, but fail when
//! `SIMPLESIM_REQUIRE_GMSH=1` (CI sets it).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, HashMap};
use std::f64::consts::PI;

use simplesim_core::placement::Placement;
use simplesim_core::run::{FeMesh, Point, RunControl, TET_EDGES, tet_volume};
use simplesim_core::*;
use simplesim_mesh::{
    BoxSide, CUT_FACES_FROM, FaceInBox, FineArea, FineAreaMesh, MeshError, Solid, build_step,
    import_cad, mesh_fine_area, mesh_part, split,
};

/// Relative tolerance of what OpenCASCADE and flat-sided meshes have exactly.
const EXACT: f64 = 1e-9;
/// Relative tolerance of CAD areas with curved borders (integrated numerically).
const CURVED: f64 = 1e-6;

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

fn near(a: f64, b: f64, rel: f64) {
    assert!((a - b).abs() <= rel * b.abs().max(1.0), "{a} is not {b}");
}

struct World {
    s: Session,
    part: PartId,
}

impl World {
    fn new(solid: &Solid) -> Self {
        let bytes = build_step(solid).unwrap();
        let cad = import_cad("part.step", &bytes).unwrap();
        let mut s = Session::new(Project::new("Fine"));
        let part = Command::AddPart {
            name: "Part".into(),
            step: StepFile::new("part.step", bytes),
            faces: cad.faces,
            edges: cad.edges,
        };
        let part = PartId(s.apply(part).unwrap().created[0]);
        Self { s, part }
    }

    fn part(&self) -> &Part {
        self.s.project().part(self.part).unwrap()
    }

    fn split(&mut self, faces: Vec<FaceId>, axis: PartAxis, position: f64) {
        let plane = SplitPlane::Axis { axis, position };
        let kind = SplitLineKind::Plane { faces, plane };
        let c = split::add_line(self.s.project(), self.part, "Line", kind).unwrap();
        self.s.apply(c).unwrap();
    }

    fn place(&mut self, offset: Point, angles_deg: Point) {
        let c = Command::SetPartPlacement {
            part: self.part,
            placement: Some(Placement {
                offset: Vec3::new(offset[0], offset[1], offset[2]),
                angles_deg,
            }),
        };
        self.s.apply(c).unwrap();
    }

    /// The flat face with its centre at `c`.
    fn flat(&self, c: Point) -> FaceId {
        let at = Vec3::new(c[0], c[1], c[2]);
        let mut found = (self.part().faces.iter())
            .filter(|f| f.kind == FaceKind::Plane && f.centroid.minus(at).length() < 1e-6);
        let id = found.next().unwrap().id;
        assert!(found.next().is_none());
        id
    }

    fn round(&self) -> FaceId {
        let mut faces = self.part().faces.iter();
        faces.find(|f| f.kind == FaceKind::Cylinder).unwrap().id
    }

    fn try_cut(&self, low: Point, high: Point, size: f64) -> Result<FineAreaMesh, MeshError> {
        mesh_fine_area(
            self.part(),
            &area(low, high, Some(size)),
            &RunControl::new(),
        )
    }

    /// Cuts, and checks what must hold for every piece.
    fn cut(&self, low: Point, high: Point, size: f64) -> FineAreaMesh {
        let out = self.try_cut(low, high, size).unwrap();
        check(&out, self.part());
        out
    }

    fn refusal(&self, low: Point, high: Point) -> String {
        match self.try_cut(low, high, 3.0) {
            Err(MeshError::Input(text)) => text,
            other => panic!("{other:?}"),
        }
    }
}

fn area(low: Point, high: Point, size: Option<f64>) -> FineArea<'static> {
    FineArea {
        low,
        high,
        size,
        element: ElementOrder::Quadratic,
        full_mesh: None,
    }
}

fn sorted(mut t: [usize; 3]) -> [usize; 3] {
    t.sort_unstable();
    t
}

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] - b[k])
}

/// Twice the area vector of a triangle.
fn normal(m: &FeMesh, t: &[usize; 3]) -> Point {
    let (u, v) = (
        sub(m.nodes[t[1]], m.nodes[t[0]]),
        sub(m.nodes[t[2]], m.nodes[t[0]]),
    );
    [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ]
}

fn mesh_area(m: &FeMesh, face: FaceId) -> f64 {
    let double = |t: &[usize; 3]| normal(m, t).iter().map(|v| v * v).sum::<f64>().sqrt();
    m.face_tris[&face].iter().map(double).sum::<f64>() / 2.0
}

fn mesh_volume(m: &FeMesh) -> f64 {
    m.tets.iter().map(|t| tet_volume(&m.nodes, t)).sum()
}

/// Every node on a face, mid-edge nodes too.
fn face_nodes(m: &FeMesh, face: FaceId) -> Vec<Point> {
    let mut mids: HashMap<[usize; 2], usize> = HashMap::new();
    for (t, mid) in m.tets.iter().zip(&m.mid) {
        for ([a, b], n) in TET_EDGES.iter().zip(mid) {
            mids.insert([t[*a].min(t[*b]), t[*a].max(t[*b])], *n);
        }
    }
    let mut out = Vec::new();
    for t in &m.face_tris[&face] {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            out.push(m.nodes[a]);
            out.extend(mids.get(&[a.min(b), a.max(b)]).map(|n| m.nodes[*n]));
        }
    }
    out
}

/// What must hold for every piece: each triangle of its surface is on exactly one face, which
/// is a cut face or one of the part's; normals point outward; cut faces lie on their side of
/// the box; flat faces of the part lie in their own plane; the shares fit the mesh.
fn check(out: &FineAreaMesh, part: &Part) {
    let m = &out.mesh;
    m.validate().unwrap();
    let mut count: HashMap<[usize; 3], usize> = HashMap::new();
    for t in &m.tets {
        for k in 0..4 {
            let f = sorted([t[(k + 1) % 4], t[(k + 2) % 4], t[(k + 3) % 4]]);
            *count.entry(f).or_default() += 1;
        }
    }
    let surface = count.values().filter(|n| **n == 1).count();
    let mut seen: HashMap<[usize; 3], FaceId> = HashMap::new();
    let mut closed = [0.0; 3];
    for (id, tris) in &m.face_tris {
        assert!(!tris.is_empty());
        for t in tris {
            assert_eq!(count[&sorted(*t)], 1, "a triangle inside the piece");
            assert_eq!(
                seen.insert(sorted(*t), *id),
                None,
                "a triangle on two faces"
            );
            let n = normal(m, t);
            closed = std::array::from_fn(|k| closed[k] + n[k]);
        }
    }
    assert_eq!(seen.len(), surface, "a triangle on no face");
    let total = seen.len() as f64
        * m.nodes
            .iter()
            .flatten()
            .fold(1.0, |a: f64, v| a.max(v.abs()));
    assert!(closed.iter().all(|v| v.abs() < 1e-9 * total), "{closed:?}");

    let ids: Vec<FaceId> = part.faces.iter().map(|f| f.id).collect();
    assert_eq!(out.faces.keys().copied().collect::<Vec<_>>(), {
        let mut ids = ids.clone();
        ids.sort_unstable();
        ids
    });
    let cut: BTreeMap<FaceId, BoxSide> = out.cut_faces.iter().map(|c| (c.id, c.side)).collect();
    assert_eq!(cut.len(), out.cut_faces.len());
    for id in m.face_tris.keys() {
        assert!(ids.contains(id) != cut.contains_key(id), "{id:?}");
    }
    for c in &out.cut_faces {
        assert!(c.id.0 >= CUT_FACES_FROM);
        let k = c.side.axis();
        let at = if c.side.is_high() { out.high } else { out.low }[k];
        assert!(face_nodes(m, c.id).iter().all(|p| (p[k] - at).abs() < 1e-7));
        let outward = normal(m, &m.face_tris[&c.id][0])[k];
        assert_eq!(outward > 0.0, c.side.is_high());
    }
    for f in part.faces.iter() {
        let share = out.faces[&f.id];
        near(share.whole_area, f.area, CURVED);
        assert_eq!(share.place == FaceInBox::Outside, share.area == 0.0);
        assert_eq!(
            share.place == FaceInBox::Outside,
            !m.face_tris.contains_key(&f.id)
        );
        match share.place {
            FaceInBox::Whole => assert_eq!(share.area, share.whole_area),
            FaceInBox::Partly => assert!(share.area < share.whole_area),
            FaceInBox::Outside => continue,
        }
        if f.kind == FaceKind::Plane {
            let n = f.normal.unwrap().to_array();
            let c = f.centroid.to_array();
            for p in face_nodes(m, f.id) {
                let off: f64 = (0..3).map(|k| (p[k] - c[k]) * n[k]).sum();
                assert!(off.abs() < 1e-6, "face {} is not there: {off}", f.id.0);
            }
        }
    }
    for id in m.edge_lines.keys() {
        assert!(part.edges.iter().any(|e| e.id == *id));
    }
}

/// (side, area) of every cut face.
fn cuts(out: &FineAreaMesh) -> Vec<(BoxSide, f64)> {
    out.cut_faces.iter().map(|c| (c.side, c.area)).collect()
}

fn same_cuts(out: &FineAreaMesh, want: &[(BoxSide, f64)], rel: f64) {
    let got = cuts(out);
    assert_eq!(got.len(), want.len(), "{got:?}");
    for ((a, x), (b, y)) in got.iter().zip(want) {
        assert_eq!(a, b);
        near(*x, *y, rel);
    }
}

fn block() -> World {
    World::new(&Solid::cuboid([0.0; 3], [100.0, 20.0, 10.0]))
}

/// A plate 60 × 40 × 5 with a hole of radius 6 through its middle.
fn plate() -> World {
    World::new(
        &Solid::cuboid([0.0; 3], [60.0, 40.0, 5.0]).cut(Solid::cylinder(
            [30.0, 20.0, -1.0],
            [0.0, 0.0, 7.0],
            6.0,
        )),
    )
}

fn share(out: &FineAreaMesh, id: FaceId) -> (FaceInBox, f64) {
    (out.faces[&id].place, out.faces[&id].area)
}

#[test]
fn a_corner_of_a_block() {
    if !gmsh_ready() {
        return;
    }
    let w = block();
    let out = w.cut([-5.0, -5.0, -5.0], [30.0, 12.0, 20.0], 4.0);
    near(out.volume, 30.0 * 12.0 * 10.0, EXACT);
    near(mesh_volume(&out.mesh), out.volume, EXACT);
    same_cuts(
        &out,
        &[(BoxSide::XHigh, 120.0), (BoxSide::YHigh, 300.0)],
        EXACT,
    );
    for c in &out.cut_faces {
        near(mesh_area(&out.mesh, c.id), c.area, EXACT);
    }
    assert_eq!((out.low, out.high), ([-5.0; 3], [30.0, 12.0, 20.0]));
    let (x0, x1) = (w.flat([0.0, 10.0, 5.0]), w.flat([100.0, 10.0, 5.0]));
    let (y0, y1) = (w.flat([50.0, 0.0, 5.0]), w.flat([50.0, 20.0, 5.0]));
    let (z0, z1) = (w.flat([50.0, 10.0, 0.0]), w.flat([50.0, 10.0, 10.0]));
    for (id, area, whole) in [
        (x0, 120.0, 200.0),
        (y0, 300.0, 1000.0),
        (z0, 360.0, 2000.0),
        (z1, 360.0, 2000.0),
    ] {
        assert_eq!(out.faces[&id].place, FaceInBox::Partly);
        near(out.faces[&id].area, area, EXACT);
        near(out.faces[&id].whole_area, whole, EXACT);
        near(mesh_area(&out.mesh, id), area, EXACT);
    }
    assert_eq!(share(&out, x1), (FaceInBox::Outside, 0.0));
    assert_eq!(share(&out, y1), (FaceInBox::Outside, 0.0));
    // The edges: three go on from the corners of x = 0, y = 0, and are cut at 30, 12 or whole.
    let mut lengths: Vec<f64> = (out.mesh.edge_lines.values())
        .map(|l| {
            (l.iter())
                .map(|[a, b]| {
                    let d = sub(out.mesh.nodes[*a], out.mesh.nodes[*b]);
                    d.iter().map(|v| v * v).sum::<f64>().sqrt()
                })
                .sum()
        })
        .collect();
    lengths.sort_by(f64::total_cmp);
    assert_eq!(lengths.len(), 5);
    for (a, b) in lengths.iter().zip([10.0, 12.0, 12.0, 30.0, 30.0]) {
        near(*a, b, EXACT);
    }
}

#[test]
fn a_box_inside_the_part_has_six_cut_faces() {
    if !gmsh_ready() {
        return;
    }
    let w = block();
    let out = w.cut([40.0, 5.0, 3.0], [50.0, 12.0, 8.0], 2.0);
    near(out.volume, 350.0, EXACT);
    let want = BoxSide::ALL.map(|s| (s, [35.0, 50.0, 70.0][s.axis()]));
    same_cuts(&out, &want, EXACT);
    assert!(out.faces.values().all(|f| f.place == FaceInBox::Outside));
    assert!(out.mesh.edge_lines.is_empty());
}

#[test]
fn a_cut_through_the_axis_of_a_hole() {
    if !gmsh_ready() {
        return;
    }
    let w = plate();
    let hole = w.round();
    let out = w.cut([30.0, 10.0, -1.0], [50.0, 30.0, 6.0], 2.0);
    let volume = (400.0 - PI * 18.0) * 5.0;
    near(out.volume, volume, CURVED);
    // Straight-sided volume of curved elements: a little off.
    near(mesh_volume(&out.mesh), volume, 0.01);
    use BoxSide::*;
    same_cuts(
        &out,
        &[
            (XLow, 20.0),
            (XLow, 20.0),
            (XHigh, 100.0),
            (YLow, 100.0),
            (YHigh, 100.0),
        ],
        EXACT,
    );
    assert_eq!(out.faces[&hole].place, FaceInBox::Partly);
    near(out.faces[&hole].area, PI * 30.0, CURVED);
    near(out.faces[&hole].whole_area, PI * 60.0, CURVED);
    let nodes = face_nodes(&out.mesh, hole);
    assert!(nodes.len() > 50);
    for p in nodes {
        assert!(
            (f64::hypot(p[0] - 30.0, p[1] - 20.0) - 6.0).abs() < 1e-6,
            "{p:?}"
        );
    }

    // The hole as a whole.
    let out = w.cut([20.0, 10.0, -1.0], [40.0, 30.0, 6.0], 2.0);
    near(out.volume, (400.0 - PI * 36.0) * 5.0, CURVED);
    assert_eq!(out.faces[&hole].place, FaceInBox::Whole);
    same_cuts(&out, &[XLow, XHigh, YLow, YHigh].map(|s| (s, 100.0)), EXACT);
}

#[test]
fn a_quarter_and_a_slice_of_a_cylinder() {
    if !gmsh_ready() {
        return;
    }
    use BoxSide::*;
    let w = World::new(&Solid::cylinder([0.0; 3], [0.0, 0.0, 30.0], 10.0));
    let side = w.round();
    let out = w.cut([0.0, 0.0, 10.0], [20.0, 20.0, 20.0], 2.0);
    near(out.volume, PI * 250.0, CURVED);
    let quarter = PI * 25.0;
    let want = [
        (XLow, 100.0),
        (YLow, 100.0),
        (ZLow, quarter),
        (ZHigh, quarter),
    ];
    same_cuts(&out, &want, CURVED);
    assert_eq!(out.faces[&side].place, FaceInBox::Partly);
    near(out.faces[&side].area, PI * 50.0, CURVED);

    // Four sides touch the round face along a line and cut nothing.
    let out = w.cut([-10.0, -10.0, 10.0], [10.0, 10.0, 20.0], 2.0);
    near(out.volume, PI * 1000.0, CURVED);
    same_cuts(&out, &[(ZLow, PI * 100.0), (ZHigh, PI * 100.0)], CURVED);
    near(out.faces[&side].area, PI * 200.0, CURVED);

    // One end in the box.
    let out = w.cut([-20.0, -20.0, 25.0], [20.0, 20.0, 40.0], 2.0);
    same_cuts(&out, &[(ZLow, PI * 100.0)], CURVED);
    assert_eq!(share(&out, w.flat([0.0, 0.0, 0.0])).0, FaceInBox::Outside);
    assert_eq!(share(&out, w.flat([0.0, 0.0, 30.0])).0, FaceInBox::Whole);
}

#[test]
fn balls_and_roundings() {
    if !gmsh_ready() {
        return;
    }
    // Half a ball, then a cap of height 4: volume π h² (3 r − h) / 3, area 2 π r h.
    let w = World::new(&Solid::sphere([0.0; 3], 10.0));
    let ball = w.part().faces[0].id;
    for h in [10.0, 4.0] {
        let out = w.cut([-20.0, -20.0, 10.0 - h], [20.0, 20.0, 20.0], 2.0);
        near(out.volume, PI * h * h * (30.0 - h) / 3.0, CURVED);
        near(out.faces[&ball].area, 20.0 * PI * h, CURVED);
        let r2 = 100.0 - (10.0 - h) * (10.0 - h);
        same_cuts(&out, &[(BoxSide::ZLow, PI * r2)], CURVED);
    }
    // A rounding of radius 3 cut across, with a side where the rounding starts.
    let w = World::new(&Solid::cuboid([0.0; 3], [40.0, 20.0, 20.0]).fillet([20.0, 0.0, 20.0], 3.0));
    let round = w.round();
    let out = w.cut([10.0, -1.0, 17.0], [20.0, 10.0, 21.0], 1.0);
    near(out.faces[&round].area, PI / 2.0 * 3.0 * 10.0, CURVED);
    near(out.volume, (30.0 - 9.0 + PI * 9.0 / 4.0) * 10.0, CURVED);
}

#[test]
fn a_box_side_on_a_face_keeps_the_face() {
    if !gmsh_ready() {
        return;
    }
    let w = block();
    let end = w.flat([100.0, 10.0, 5.0]);
    // 1e-6 of the diagonal is 1.02e-4 mm.
    for off in [0.0, 5e-5, -5e-5, 3e-8] {
        let out = w.cut([80.0, 0.0, 0.0], [100.0 + off, 20.0, 10.0 - off], 4.0);
        near(out.volume, 4000.0, EXACT);
        same_cuts(&out, &[(BoxSide::XLow, 200.0)], EXACT);
        assert_eq!(share(&out, end).0, FaceInBox::Whole);
        near(out.high[0], 100.0, 1e-12);
        near(out.high[2], 10.0, 1e-12);
    }
    // Further off, the box is taken as it is: the face is outside.
    let out = w.cut([80.0, 0.0, 0.0], [99.99, 20.0, 10.0], 4.0);
    assert_eq!(share(&out, end), (FaceInBox::Outside, 0.0));
    assert_eq!(out.high[0], 99.99);
}

#[test]
fn a_box_side_on_a_step() {
    if !gmsh_ready() {
        return;
    }
    // 20 high up to x = 40, then 10 high.
    let outline = [
        [0.0, 0.0],
        [80.0, 0.0],
        [80.0, 10.0],
        [40.0, 10.0],
        [40.0, 20.0],
        [0.0, 20.0],
    ];
    let w = World::new(&Solid::prism(outline.to_vec(), 0.0, 10.0));
    let step = w.flat([40.0, 15.0, 5.0]);
    // The box beyond the step: its side cuts below the step, and the step is outside.
    let out = w.cut([40.0, -1.0, -1.0], [60.0, 30.0, 11.0], 3.0);
    near(out.volume, 2000.0, EXACT);
    assert_eq!(share(&out, step), (FaceInBox::Outside, 0.0));
    same_cuts(
        &out,
        &[(BoxSide::XLow, 100.0), (BoxSide::XHigh, 100.0)],
        EXACT,
    );
    // The box before it: the same side has the step and a cut face, next to each other.
    let out = w.cut([20.0, -1.0, -1.0], [40.0, 30.0, 11.0], 3.0);
    near(out.volume, 4000.0, EXACT);
    assert_eq!(share(&out, step).0, FaceInBox::Whole);
    near(mesh_area(&out.mesh, step), 100.0, EXACT);
    same_cuts(
        &out,
        &[(BoxSide::XLow, 200.0), (BoxSide::XHigh, 100.0)],
        EXACT,
    );
}

#[test]
fn split_lines_stay() {
    if !gmsh_ready() {
        return;
    }
    let mut w = block();
    let top = w.flat([50.0, 10.0, 10.0]);
    w.split(vec![top], PartAxis::X, 30.0);
    let (a, b) = (w.flat([15.0, 10.0, 10.0]), w.flat([65.0, 10.0, 10.0]));
    // A box across the split line, and one with a side on it.
    let out = w.cut([20.0, -1.0, -1.0], [50.0, 21.0, 11.0], 4.0);
    assert_eq!(out.faces[&a].place, FaceInBox::Partly);
    near(out.faces[&a].area, 200.0, EXACT);
    near(out.faces[&a].whole_area, 600.0, EXACT);
    near(out.faces[&b].area, 400.0, EXACT);
    near(mesh_area(&out.mesh, a), 200.0, EXACT);
    near(mesh_area(&out.mesh, b), 400.0, EXACT);
    // The split line is an edge of the part, and of the mesh.
    let line = (w.part().edges.iter())
        .find(|e| e.midpoint.minus(Vec3::new(30.0, 10.0, 10.0)).length() < 1e-6)
        .unwrap();
    assert!(out.mesh.edge_lines.contains_key(&line.id));

    let out = w.cut([-1.0, -1.0, -1.0], [30.0 + 4e-5, 21.0, 11.0], 4.0);
    assert_eq!(share(&out, a).0, FaceInBox::Whole);
    assert_eq!(share(&out, b).0, FaceInBox::Outside);
    near(out.high[0], 30.0, 1e-12);

    // A split round face: pieces can go over the seam.
    let mut w = plate();
    let hole = w.round();
    w.split(vec![hole], PartAxis::Y, 23.0);
    let out = w.cut([20.0, 23.0, -1.0], [40.0, 35.0, 6.0], 2.0);
    let angle = 2.0 * (0.5_f64).acos();
    let pieces = w.part().pieces_of(hole).unwrap();
    let mut inside: Vec<_> = pieces.iter().map(|p| share(&out, *p)).collect();
    inside.sort_by(|a, b| a.1.total_cmp(&b.1));
    assert_eq!(inside[0], (FaceInBox::Outside, 0.0));
    assert_eq!(inside[1].0, FaceInBox::Whole);
    near(inside[1].1, angle * 6.0 * 5.0, CURVED);
}

#[test]
fn a_moved_part_is_cut_where_it_is() {
    if !gmsh_ready() {
        return;
    }
    let mut w = plate();
    // A quarter turn about Z and a move: (x, y, z) goes to (100 − y, 50 + x, z − 3).
    w.place([100.0, 50.0, -3.0], [0.0, 0.0, 90.0]);
    let hole = w.round();
    let out = w.cut([80.0, 60.0, -4.0], [90.0, 100.0, 3.0], 2.0);
    near(out.volume, (400.0 - PI * 18.0) * 5.0, CURVED);
    near(out.faces[&hole].area, PI * 30.0, CURVED);
    for p in face_nodes(&out.mesh, hole) {
        assert!(
            (f64::hypot(p[0] - 80.0, p[1] - 80.0) - 6.0).abs() < 1e-6,
            "{p:?}"
        );
    }
    // Turned by 30 degrees: the side x = 0 cuts the block (100 × 20 × 10, turned about its
    // corner) between its long faces, along 20 / cos 30°.
    let mut w = block();
    w.place([0.0; 3], [0.0, 0.0, 30.0]);
    let slope = 20.0 / (PI / 6.0).cos();
    let out = w.cut([30.0, -100.0, -1.0], [50.0, 100.0, 11.0], 3.0);
    near(out.volume, slope * 20.0 * 10.0, CURVED);
    let want = [
        (BoxSide::XLow, slope * 10.0),
        (BoxSide::XHigh, slope * 10.0),
    ];
    same_cuts(&out, &want, CURVED);
}

#[test]
fn draft_quality_and_the_same_mesh_twice() {
    if !gmsh_ready() {
        return;
    }
    let w = plate();
    let mut a = area([30.0, 10.0, -1.0], [50.0, 30.0, 6.0], Some(2.0));
    a.element = ElementOrder::Linear;
    let one = mesh_fine_area(w.part(), &a, &RunControl::new()).unwrap();
    check(&one, w.part());
    assert!(one.mesh.mid.is_empty());
    let two = mesh_fine_area(w.part(), &a, &RunControl::new()).unwrap();
    assert_eq!(one, two);
}

/// The angle of the material at the rim (90°) and the floor (270°) of a blind hole, where the
/// box leaves several pieces of each circle; and at an edge of the block.
#[test]
fn the_angles_of_the_part_are_read() {
    if !gmsh_ready() {
        return;
    }
    let hole = Solid::cylinder([20.0, 20.0, 10.0], [0.0, 0.0, 15.0], 6.0);
    let w = World::new(&Solid::cuboid([0.0; 3], [40.0, 40.0, 20.0]).cut(hole));
    let out = w.cut([10.0, 17.0, -1.0], [30.0, 23.0, 21.0], 1.5);
    let mut seen = [0, 0];
    for (id, pieces) in &out.mesh.edge_lines {
        for (i, &[a, b]) in pieces.iter().enumerate() {
            let p = out.mesh.nodes[a];
            // The seam of the hole runs between the circles; it is no real edge.
            let seam = (out.mesh.nodes[b][2] - p[2]).abs() > 1e-9;
            if seam || (f64::hypot(p[0] - 20.0, p[1] - 20.0) - 6.0).abs() > 1e-6 {
                continue;
            }
            let angle = out.mesh.cad_angles.lines[id][i];
            for (k, (z, want)) in [(20.0, 90.0), (10.0, 270.0)].into_iter().enumerate() {
                if (p[2] - z).abs() < 1e-9 {
                    near(angle.unwrap(), want, 1e-6);
                    // On both sides of the hole.
                    seen[k] |= if p[0] < 20.0 { 1 } else { 2 };
                }
            }
        }
    }
    assert_eq!(seen, [3, 3]);
    assert!(out.mesh.notes.is_empty(), "{:?}", out.mesh.notes);
}

#[test]
fn what_cannot_be_cut_is_refused_in_plain_words() {
    if !gmsh_ready() {
        return;
    }
    let w = block();
    let says = |text: String, what: &str| assert!(text.contains(what), "{text}");
    let missed = "misses the part";
    says(w.refusal([200.0, 0.0, 0.0], [210.0, 5.0, 5.0]), missed);
    says(w.refusal([10.0, 21.0, 2.0], [20.0, 25.0, 8.0]), missed);
    // It touches the end from outside.
    says(w.refusal([100.0, -1.0, -1.0], [110.0, 30.0, 30.0]), missed);
    let whole = "holds the whole part";
    says(w.refusal([-1.0; 3], [101.0, 21.0, 11.0]), whole);
    says(w.refusal([0.0; 3], [100.0, 20.0, 10.0]), whole);
    says(
        w.refusal([99.9, -1.0, -1.0], [120.0, 30.0, 30.0]),
        "thin slice of the part along X",
    );
    says(w.refusal([5.0; 3], [5.001; 3]), "too small");
    says(w.refusal([5.0; 3], [5.0, 9.0, 9.0]), "more than zero");
    says(w.refusal([5.0; 3], [f64::NAN, 9.0, 9.0]), "more than zero");
    let bad = w.try_cut([-1.0; 3], [20.0; 3], 0.0);
    says(bad.unwrap_err().to_string(), "more than zero");

    // The two legs of a U, and three teeth.
    let u = Solid::cuboid([0.0; 3], [50.0, 10.0, 40.0])
        .cut(Solid::cuboid([10.0, -1.0, 10.0], [30.0, 12.0, 40.0]));
    let w = World::new(&u);
    says(
        w.refusal([-1.0, -1.0, 20.0], [60.0, 20.0, 50.0]),
        "2 separate pieces",
    );
    let comb = (Solid::cuboid([0.0; 3], [50.0, 10.0, 40.0]))
        .cut(Solid::cuboid([10.0, -1.0, 10.0], [10.0, 12.0, 40.0]))
        .cut(Solid::cuboid([30.0, -1.0, 10.0], [10.0, 12.0, 40.0]));
    let w = World::new(&comb);
    says(
        w.refusal([-1.0, -1.0, 20.0], [60.0, 20.0, 50.0]),
        "3 separate pieces",
    );

    // A side that touches the hole from inside the box, or almost does.
    let w = plate();
    for x in [24.0, 23.99] {
        let text = w.refusal([x, 5.0, -1.0], [45.0, 35.0, 6.0]);
        says(text.clone(), "low X side");
        says(text, &format!("next to face {}", w.round().0));
    }
    // A little into the hole, or touching it from the other side, is fine.
    w.cut([24.05, 5.0, -1.0], [45.0, 35.0, 6.0], 3.0);
    let out = w.cut([5.0, 5.0, -1.0], [24.0, 35.0, 6.0], 3.0);
    near(out.volume, 19.0 * 30.0 * 5.0, EXACT);
}

#[test]
fn cancel_stops_it() {
    if !gmsh_ready() {
        return;
    }
    let control = RunControl::new();
    control.cancel();
    let a = area([-1.0; 3], [20.0; 3], None);
    let r = mesh_fine_area(block().part(), &a, &control);
    assert_eq!(r.unwrap_err(), MeshError::Cancelled);
}

fn elements_inside(m: &FeMesh, low: Point, high: Point) -> usize {
    let middle = |t: &[usize; 4], k: usize| t.iter().map(|n| m.nodes[*n][k]).sum::<f64>() / 4.0;
    (m.tets.iter())
        .filter(|t| (0..3).all(|k| (low[k]..=high[k]).contains(&middle(t, k))))
        .count()
}

#[test]
fn the_automatic_mesh_is_finer_than_the_full_run() {
    if !gmsh_ready() {
        return;
    }
    let bracket = Solid::cuboid([0.0; 3], [80.0, 40.0, 8.0])
        .fuse(Solid::cuboid([0.0; 3], [8.0, 40.0, 60.0]))
        .fillet([8.0, 20.0, 8.0], 4.0);
    let cases = [
        ("block", block(), [40.0, -1.0, -1.0], [60.0, 21.0, 11.0]),
        ("plate", plate(), [18.0, 8.0, -1.0], [42.0, 32.0, 6.0]),
        (
            "bracket",
            World::new(&bracket),
            [-1.0, 10.0, -1.0],
            [25.0, 30.0, 25.0],
        ),
    ];
    for (name, w, low, high) in cases {
        let settings = MeshSettings {
            element: ElementOrder::Quadratic,
            ..Default::default()
        };
        let full = mesh_part(w.part(), &settings, &RunControl::new()).unwrap();
        let before = elements_inside(&full, low, high);
        for with_full in [true, false] {
            let mut a = area(low, high, None);
            a.full_mesh = with_full.then_some(&full);
            let out = mesh_fine_area(w.part(), &a, &RunControl::new()).unwrap();
            check(&out, w.part());
            let (nodes, tets) = (out.mesh.nodes.len(), out.mesh.tets.len());
            println!(
                "{name}, full run given {with_full}: full {} nodes, {before} elements in the box; \
                 fine {nodes} nodes, {tets} elements, size {:.3}, {:?}",
                full.nodes.len(),
                out.element_size,
                out.mesh.notes
            );
            // Half the size is eight times as many; clearly finer is at least four times.
            assert!(tets >= 4 * before, "{name}: {tets} against {before}");
            assert!(nodes <= 300_000);
        }
    }
}

#[test]
fn a_fine_spot_of_the_full_run_is_finer_still() {
    if !gmsh_ready() {
        return;
    }
    let w = block();
    let centre = [50.0, 10.0, 10.0];
    let settings = MeshSettings {
        element: ElementOrder::Linear,
        controls: vec![MeshControl {
            region: MeshRegion::Sphere {
                centre: Vec3::new(50.0, 10.0, 10.0),
                radius: 2.0,
            },
            size: 0.5,
            growth: 1.5,
        }],
        ..Default::default()
    };
    let full = mesh_part(w.part(), &settings, &RunControl::new()).unwrap();
    let (low, high) = ([40.0, -1.0, -1.0], [60.0, 21.0, 11.0]);
    let mut a = area(low, high, None);
    a.element = ElementOrder::Linear;
    a.full_mesh = Some(&full);
    let out = mesh_fine_area(w.part(), &a, &RunControl::new()).unwrap();
    let spot = |m| elements_inside(m, centre.map(|v| v - 1.5), centre.map(|v| v + 1.5));
    let (before, after) = (spot(&full), spot(&out.mesh));
    println!(
        "in the spot {before} -> {after}; in all {} nodes, {} elements, {:?}",
        out.mesh.nodes.len(),
        out.mesh.tets.len(),
        out.mesh.notes
    );
    assert!(after >= 4 * before, "{after} against {before}");
}

/// A bracket with a rounding and a hole, turned about all three axes: two boxes that meet
/// share out every face, edge and the volume between them.
#[test]
fn two_boxes_side_by_side_make_the_whole_part() {
    if !gmsh_ready() {
        return;
    }
    let bracket = Solid::cuboid([0.0; 3], [80.0, 40.0, 8.0])
        .fuse(Solid::cuboid([0.0; 3], [8.0, 40.0, 60.0]))
        .fillet([8.0, 20.0, 8.0], 4.0)
        .cut(Solid::cylinder([50.0, 20.0, -1.0], [0.0, 0.0, 10.0], 9.0));
    let mut w = World::new(&bracket);
    w.place([13.0, -7.0, 31.0], [17.0, 38.0, -53.0]);
    let whole = |w: &World| {
        let settings = MeshSettings {
            element: ElementOrder::Linear,
            ..Default::default()
        };
        mesh_part(w.part(), &settings, &RunControl::new()).unwrap()
    };
    let full = whole(&w);
    let bounds = |k: usize| {
        let along = full.nodes.iter().map(|p| p[k]);
        (
            along.clone().fold(f64::INFINITY, f64::min) - 5.0,
            along.fold(f64::NEG_INFINITY, f64::max) + 5.0,
        )
    };
    let [x, y, z] = [0, 1, 2].map(bounds);
    let (low, high) = ([x.0, y.0, z.0], [x.1, y.1, z.1]);
    let volume = 80.0 * 40.0 * 8.0 + 8.0 * 40.0 * 52.0 + (16.0 - PI * 4.0) * 40.0 - PI * 648.0;
    let mut cut = 0;
    for axis in 0..3 {
        for part in [0.35, 0.5, 0.62] {
            let at = low[axis] + part * (high[axis] - low[axis]);
            let (mut a, mut b) = (high, low);
            (a[axis], b[axis]) = (at, at);
            let two = [w.try_cut(low, a, 5.0), w.try_cut(b, high, 5.0)];
            let [Ok(one), Ok(two)] = two else {
                // The bracket can fall apart, and only that.
                for r in two {
                    if let Err(e) = r {
                        assert!(e.to_string().contains("separate pieces"), "{e}");
                    }
                }
                continue;
            };
            cut += 1;
            check(&one, w.part());
            check(&two, w.part());
            near(one.volume + two.volume, volume, CURVED);
            let total = |o: &FineAreaMesh| o.cut_faces.iter().map(|c| c.area).sum::<f64>();
            near(total(&one), total(&two), CURVED);
            for f in w.part().faces.iter() {
                let (s, t) = (&one.faces[&f.id], &two.faces[&f.id]);
                near(s.area + t.area, f.area, CURVED);
                assert_eq!(s.place == FaceInBox::Whole, t.place == FaceInBox::Outside);
                assert_eq!(t.place == FaceInBox::Whole, s.place == FaceInBox::Outside);
            }
        }
    }
    println!("{cut} of 9 cuts gave two pieces");
    assert!(cut >= 5);
}
