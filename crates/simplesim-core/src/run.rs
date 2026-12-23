//! Meshes, results and run control, shared by the mesher, the solver and the app.
//!
//! Nothing here is saved in `project.json`: a run lives in memory (see
//! `docs/DATA_MODEL.md`, "Runs"). Units: mm, N, MPa; Z is up.

use crate::ids::{
    BeamId, BeamPointId, EdgeId, FaceId, FixtureId, FrameId, PartEdgeId, PartId, StudyId,
};
use crate::model::{Dimension, Fixture, FixtureKind, Load, LoadKind, Project, Section, Target};
use crate::stress::{FosCriterion, MissingStrength, Strengths, principal_stresses};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// A point in mm.
pub type Point = [f64; 3];

/// The edges of a tetrahedron, as corner pairs, in the order the mid-edge nodes of a
/// Tet10 are stored: (0,1), (1,2), (0,2), (0,3), (1,3), (2,3). This is VTK's
/// quadratic-tetra order (Gmsh lists the last two the other way round: the mesher
/// converts).
pub const TET_EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [0, 2], [0, 3], [1, 3], [2, 3]];

/// Triangulated surface of a part, for drawing and face picking. Made at import; not
/// saved (it is rebuilt from the embedded STEP file when a project is opened).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DisplayMesh {
    /// Vertex positions (mm).
    pub positions: Vec<Point>,
    /// Outward vertex normals (unit), one per position.
    pub normals: Vec<Point>,
    /// Triangles (indices into `positions`), counter-clockwise seen from outside.
    pub triangles: Vec<[u32; 3]>,
    /// The CAD face each triangle belongs to (same length as `triangles`).
    pub triangle_faces: Vec<FaceId>,
    /// CAD edges as polylines (mm), drawn as dark lines over the shaded part.
    pub edges: Vec<Vec<Point>>,
}

impl DisplayMesh {
    /// Axis-aligned bounding box (min, max), or `None` if there are no positions.
    pub fn bounds(&self) -> Option<(Point, Point)> {
        bounds_of(&self.positions)
    }
}

/// Axis-aligned bounding box of points, or `None` if empty.
pub fn bounds_of(points: &[Point]) -> Option<(Point, Point)> {
    let first = *points.first()?;
    let mut lo = first;
    let mut hi = first;
    for p in points {
        for d in 0..3 {
            lo[d] = lo[d].min(p[d]);
            hi[d] = hi[d].max(p[d]);
        }
    }
    Some((lo, hi))
}

/// The plane of a 2D mesh: an origin and two unit in-plane directions, in world
/// coordinates (mm). Local coordinates are (s, t) = ((p − origin)·u, (p − origin)·v).
/// For an axisymmetric study the origin is on the symmetry axis, `u` is the radial
/// direction and `v` points along the axis, so (s, t) = (r, a).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlaneFrame {
    /// A point on the plane (mm); the axis origin for axisymmetric studies.
    pub origin: Point,
    /// First in-plane direction (unit); radial for axisymmetric studies.
    pub u: Point,
    /// Second in-plane direction (unit); along the axis for axisymmetric studies.
    pub v: Point,
}

fn dot3(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl PlaneFrame {
    /// The frame of a section: the axis origin (if it has a symmetry axis), else the
    /// cutting plane's origin or the flat face's centre; directions from `section.axes`.
    /// `None` if the plane of a flat-face section is not known.
    pub fn for_section(project: &Project, section: &Section) -> Option<Self> {
        let origin = match section.axis {
            Some(a) => a.origin,
            None => project.section_plane(section)?.0,
        };
        Some(Self {
            origin: origin.to_array(),
            u: section.axes.u.to_array(),
            v: section.axes.v.to_array(),
        })
    }

    /// The plane normal u × v.
    pub fn normal(&self) -> Point {
        let (u, v) = (self.u, self.v);
        [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ]
    }

    /// Local (s, t) coordinates of a world point (mm). Points off the plane are
    /// projected onto it.
    pub fn to_local(&self, p: Point) -> [f64; 2] {
        let d = [
            p[0] - self.origin[0],
            p[1] - self.origin[1],
            p[2] - self.origin[2],
        ];
        [dot3(d, self.u), dot3(d, self.v)]
    }

    /// The world point (mm) at local coordinates (s, t).
    pub fn to_world(&self, st: [f64; 2]) -> Point {
        let [s, t] = st;
        [
            self.origin[0] + s * self.u[0] + t * self.v[0],
            self.origin[1] + s * self.u[1] + t * self.v[1],
            self.origin[2] + s * self.u[2] + t * self.v[2],
        ]
    }

    /// A 2D stress state (σuu, σvv, σnn, τuv) in MPa, where n = u × v (axisymmetric:
    /// σrr, σaa, σθθ, τra), rotated into world components (xx, yy, zz, xy, yz, zx).
    ///
    /// Second-order tensor transformation: σ = Σ σ_ab a ⊗ b over the orthonormal frame
    /// (u, v, n), i.e. σ_world = R σ_local Rᵀ with R = [u v n] as columns (e.g.
    /// Timoshenko & Goodier, *Theory of Elasticity*, 3rd ed., ch. 9 — chapter to be
    /// checked). Out-of-plane shears are zero for a 2D state.
    pub fn stress_to_world(&self, s: [f64; 4]) -> [f64; 6] {
        let [suu, svv, snn, tuv] = s;
        let (u, v, n) = (self.u, self.v, self.normal());
        let c = |i: usize, j: usize| {
            suu * u[i] * u[j]
                + svv * v[i] * v[j]
                + snn * n[i] * n[j]
                + tuv * (u[i] * v[j] + v[i] * u[j])
        };
        [c(0, 0), c(1, 1), c(2, 2), c(0, 1), c(1, 2), c(2, 0)]
    }

    /// A 2D strain (εuu, εvv, εnn, γuv) in world components (εxx, εyy, εzz, γxy, γyz,
    /// γzx), engineering shears. Same tensor rule as [`PlaneFrame::stress_to_world`] on
    /// the tensor strain (shear γ / 2), with the world shears doubled back.
    pub fn strain_to_world(&self, e: [f64; 4]) -> [f64; 6] {
        let t = self.stress_to_world([e[0], e[1], e[2], 0.5 * e[3]]);
        [t[0], t[1], t[2], 2.0 * t[3], 2.0 * t[4], 2.0 * t[5]]
    }

    /// World stress components (xx, yy, zz, xy, yz, zx) in MPa resolved in the section
    /// frame: (σuu, σvv, σnn, τuv), where n = u × v (axisymmetric: σrr, σaa, σθθ, τra).
    /// The inverse of [`PlaneFrame::stress_to_world`] for a 2D state: σ_ab = aᵀ σ b
    /// (same tensor transformation rule).
    pub fn stress_to_section(&self, s: &[f64; 6]) -> [f64; 4] {
        let [xx, yy, zz, xy, yz, zx] = *s;
        let m = [[xx, xy, zx], [xy, yy, yz], [zx, yz, zz]];
        let quad = |a: Point, b: Point| {
            let mut sum = 0.0;
            for i in 0..3 {
                for j in 0..3 {
                    sum += a[i] * m[i][j] * b[j];
                }
            }
            sum
        };
        let n = self.normal();
        [
            quad(self.u, self.u),
            quad(self.v, self.v),
            quad(n, n),
            quad(self.u, self.v),
        ]
    }
}

/// Signed area (mm²) of the triangle with corners `t` (half the 2D cross product of two
/// edge vectors), measured in the (u, v) plane of
/// `frame`: positive when the corners run counter-clockwise seen from the normal
/// u × v. Indices must be in range.
pub fn tri_area(frame: &PlaneFrame, nodes: &[Point], t: &[usize; 3]) -> f64 {
    let [a, b, c] = t.map(|i| frame.to_local(nodes[i]));
    0.5 * ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]))
}

/// A finite element mesh: tetrahedra (Tet4 / Tet10) for 3D studies, or triangles
/// (Tri3 / Tri6) on a section plane for 2D studies. A 2D mesh has `plane` set, fills
/// `tris` (and `tri_mid` for Tri6) and `edge_segs`, and leaves the 3D fields empty.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FeMesh {
    /// Node coordinates (mm): corner nodes and, for Tet10, mid-edge nodes.
    pub nodes: Vec<Point>,
    /// Corner nodes of each tetrahedron, positively oriented (positive volume).
    pub tets: Vec<[usize; 4]>,
    /// Mid-edge nodes of each tetrahedron in [`TET_EDGES`] order. Empty for Tet4;
    /// otherwise one entry per tetrahedron.
    pub mid: Vec<[usize; 6]>,
    /// Boundary triangles (corner nodes, outward normal by the right-hand rule),
    /// grouped by the CAD face they lie on. Fixtures and loads find their nodes here.
    /// For Tet10 the triangle's mid-edge nodes are found from `tets`/`mid` through
    /// [`TET_EDGES`] (an edge → mid-node map).
    pub face_tris: BTreeMap<FaceId, Vec<[usize; 3]>>,
    /// 3D: mesh segments (corner nodes) along each CAD edge of the part, keyed by the
    /// edge's id (as in `Part::edges`). Supports on edges find their nodes here. For
    /// Tet10 the segment's mid-node is found from `tets`/`mid` through [`TET_EDGES`], as
    /// for `face_tris`. Empty for 2D meshes.
    pub edge_lines: BTreeMap<PartEdgeId, Vec<[usize; 2]>>,
    /// Plain-English notes from the mesher about this mesh (for example that the
    /// automatic size was kept coarser than thin walls need), and from the run (for
    /// example that the stress criteria treat an orthotropic material as isotropic).
    /// Empty when there is nothing to say. Runs are not saved, so this is not part of the file format.
    pub notes: Vec<String>,
    /// 2D: corner nodes of each triangle, counter-clockwise in the (u, v) plane of
    /// `plane` (positive [`tri_area`]). Empty for 3D meshes.
    pub tris: Vec<[usize; 3]>,
    /// 2D: mid-edge nodes of each triangle, of edges (0,1), (1,2), (2,0). Empty for Tri3;
    /// otherwise one entry per triangle.
    pub tri_mid: Vec<[usize; 3]>,
    /// 2D: boundary segments (corner nodes) grouped by the section edge they lie on.
    /// Fixtures and loads find their nodes here. For Tri6 the segment's mid-node is found
    /// from `tris`/`tri_mid`.
    pub edge_segs: BTreeMap<EdgeId, Vec<[usize; 2]>>,
    /// 2D: the section plane. Nodes stay in world coordinates (on this plane). `None`
    /// for 3D meshes.
    pub plane: Option<PlaneFrame>,
    /// The angle of the material at the edges and corners of the CAD shape. Only a mesh
    /// made for adaptive meshing or for a fine model has it (it tells a sharp corner from a
    /// rounding).
    pub cad_angles: CadAngles,
    /// Studies with several parts: which nodes, elements, faces and edges belong to which
    /// part. Empty for a mesh of one part. Face and edge ids repeat from part to part, so
    /// `face_tris` and `edge_lines` of such a mesh use **keys** (still a [`FaceId`] and a
    /// [`PartEdgeId`]): see [`FeMesh::face_key`] and [`FeMesh::cad_face`].
    pub parts: Vec<MeshPart>,
    /// Studies with several parts: the triangles of joined faces that have the same nodes
    /// on both sides. Every part has nodes of its own, also there.
    pub matched: Vec<MatchedFaces>,
    /// The shell elements of parts calculated as shells. Their nodes are in `nodes`, and
    /// `face_tris` and `edge_lines` have their faces and edges too.
    pub shells: ShellMesh,
    /// The beam elements of frames. Their nodes are in `nodes`.
    pub beams: BeamMesh,
}

/// Shell elements: triangles with 3 or 6 nodes on the CAD faces.
///
/// The nodes lie on the CAD face itself, which is the middle, the top or the bottom of the
/// sheet ([`ShellFaceMesh::position`]). The **top** of a sheet is the side its normals point
/// to, and the side from which the corners of every triangle run anticlockwise. All faces of
/// one connected sheet have the same side as their top. For picked faces of a solid the top is
/// the outside of the solid.
///
/// The normals are those of the CAD face, per element and node, so the faces on both sides of
/// a fold keep their own. Every node between two corners lies halfway along the arc between
/// them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShellMesh {
    /// Corner nodes of each triangle.
    pub tris: Vec<[usize; 3]>,
    /// Nodes on the edges (0,1), (1,2), (2,0) of each triangle. Empty for elements with 3
    /// nodes; otherwise one entry per triangle.
    pub tri_mid: Vec<[usize; 3]>,
    /// Unit normal at each corner of each triangle.
    pub normals: Vec<[Point; 3]>,
    /// Unit normal at each node on an edge; empty like `tri_mid`.
    pub mid_normals: Vec<[Point; 3]>,
    /// The elements of each CAD face, with its thickness, in order of the elements.
    pub faces: Vec<ShellFaceMesh>,
    /// The nodes and elements of each part, in order of the elements.
    pub parts: Vec<ShellPartMesh>,
}

/// The elements of one CAD face of a shell.
#[derive(Debug, Clone, PartialEq)]
pub struct ShellFaceMesh {
    /// The face: its key, as in [`FeMesh::face_tris`].
    pub face: FaceId,
    /// Its elements in [`ShellMesh::tris`].
    pub elements: std::ops::Range<usize>,
    /// Thickness of the sheet (mm).
    pub thickness: f64,
    /// Where the nodes are in the sheet.
    pub position: crate::shell::SurfacePosition,
}

/// One part calculated as a shell.
#[derive(Debug, Clone, PartialEq)]
pub struct ShellPartMesh {
    /// The part.
    pub part: PartId,
    /// Its nodes.
    pub nodes: std::ops::Range<usize>,
    /// Its elements in [`ShellMesh::tris`].
    pub elements: std::ops::Range<usize>,
}

impl ShellMesh {
    /// The nodes of an element: 3 corners, then the nodes on its edges if it has them.
    pub fn nodes_of(&self, element: usize) -> Vec<usize> {
        let mids = self.tri_mid.get(element);
        let corners = self.tris.get(element).into_iter().flatten();
        corners.chain(mids.into_iter().flatten()).copied().collect()
    }

    /// The normals at [`ShellMesh::nodes_of`].
    pub fn normals_of(&self, element: usize) -> Vec<Point> {
        let mids = self.mid_normals.get(element);
        let corners = self.normals.get(element).into_iter().flatten();
        corners.chain(mids.into_iter().flatten()).copied().collect()
    }

    /// The CAD face of an element.
    pub fn face_of(&self, element: usize) -> Option<&ShellFaceMesh> {
        let i = self.faces.partition_point(|f| f.elements.end <= element);
        self.faces.get(i).filter(|f| f.elements.contains(&element))
    }

    /// Where the middle of the sheet is at [`ShellMesh::nodes_of`] (mm).
    pub fn middle_of(&self, element: usize, nodes: &[Point]) -> Option<Vec<Point>> {
        let face = self.face_of(element)?;
        let by = face.position.middle_offset(face.thickness);
        (self.nodes_of(element).into_iter())
            .zip(self.normals_of(element))
            .map(|(n, v)| {
                let p = nodes.get(n)?;
                Some(std::array::from_fn(|k| p[k] + by * v[k]))
            })
            .collect()
    }

    fn check(&self, nodes: &[Point]) -> Result<(), String> {
        let n = self.tris.len();
        let mids = self.tri_mid.len();
        if self.normals.len() != n || self.mid_normals.len() != mids || !(mids == 0 || mids == n) {
            return Err("The shell mesh is inconsistent: nodes or normals are missing.".into());
        }
        let mut next = 0;
        for f in &self.faces {
            if f.elements.start != next || f.elements.end < next {
                return Err("The shell mesh is inconsistent: its faces are not in order.".into());
            }
            next = f.elements.end;
            if !(f.thickness > 0.0 && f.thickness.is_finite()) {
                return Err("A face of a shell has no thickness.".into());
            }
        }
        if next != n {
            return Err("The shell mesh has elements that are on no face.".into());
        }
        let mut turned = 0;
        for (t, normals) in self.tris.iter().zip(&self.normals) {
            let [Some(a), Some(b), Some(c)] = t.map(|i| nodes.get(i)) else {
                return Err("The mesh refers to a node that does not exist.".into());
            };
            let (u, v): (Point, Point) = (
                std::array::from_fn(|k| b[k] - a[k]),
                std::array::from_fn(|k| c[k] - a[k]),
            );
            let facet = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            let on_top = |n: &Point| (0..3).map(|k| n[k] * facet[k]).sum::<f64>() > 0.0;
            turned += usize::from(!normals.iter().all(on_top));
        }
        if turned > 0 {
            return Err(format!(
                "The mesh has {turned} shell element(s) without area or turned over."
            ));
        }
        let mut all = (self.normals.iter().flatten()).chain(self.mid_normals.iter().flatten());
        let unit = |v: &Point| (v.iter().map(|x| x * x).sum::<f64>() - 1.0).abs() < 1e-9;
        if !all.all(unit) || self.tri_mid.iter().flatten().any(|i| *i >= nodes.len()) {
            return Err("The shell mesh has a wrong normal or node.".into());
        }
        Ok(())
    }
}

/// Beam elements: straight pieces between two nodes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BeamMesh {
    /// The two nodes of each element, in the direction of its beam (from point `a` to `b`).
    pub elements: Vec<[usize; 2]>,
    /// The elements of each beam, in order along it. One element is exact for a beam with
    /// loads at its ends or spread evenly along it.
    pub beams: Vec<MeshBeam>,
    /// The nodes and elements of each frame.
    pub frames: Vec<MeshFrame>,
}

/// One beam of a frame.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshBeam {
    /// The frame.
    pub frame: FrameId,
    /// The beam.
    pub beam: BeamId,
    /// Its elements in [`BeamMesh::elements`].
    pub elements: std::ops::Range<usize>,
}

/// One frame.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshFrame {
    /// The frame.
    pub frame: FrameId,
    /// Its nodes: first those at its points, then those inside its beams.
    pub nodes: std::ops::Range<usize>,
    /// The node at each point where a beam ends.
    pub points: BTreeMap<BeamPointId, usize>,
    /// Its elements in [`BeamMesh::elements`].
    pub elements: std::ops::Range<usize>,
}

impl BeamMesh {
    /// The elements of a beam.
    pub fn elements_of(&self, frame: FrameId, beam: BeamId) -> Option<std::ops::Range<usize>> {
        let b = (self.beams.iter()).find(|b| b.frame == frame && b.beam == beam)?;
        Some(b.elements.clone())
    }

    fn check(&self, nodes: &[Point]) -> Result<(), String> {
        for [a, b] in &self.elements {
            let (Some(a), Some(b)) = (nodes.get(*a), nodes.get(*b)) else {
                return Err("The mesh refers to a node that does not exist.".into());
            };
            if a == b {
                return Err("The mesh has a beam element without length.".into());
            }
        }
        Ok(())
    }
}

/// One part of a mesh of several parts.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshPart {
    /// Its number, and what to add to its face and edge ids.
    pub keys: PartKeys,
    /// Its nodes.
    pub nodes: std::ops::Range<usize>,
    /// Its elements in [`FeMesh::tets`]; none for a part calculated as a shell
    /// ([`ShellMesh::parts`] has those).
    pub elements: std::ops::Range<usize>,
}

/// How the faces and edges of a part are numbered in a mesh of several parts: its key is
/// the id plus a fixed number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartKeys {
    /// The part.
    pub part: PartId,
    /// Added to its face ids.
    pub faces: u32,
    /// Added to its edge ids.
    pub edges: u32,
}

impl PartKeys {
    /// The keys of a study's parts, in order (0 is added for the first). The mesher and the
    /// solver both use this.
    pub fn of<'a>(parts: impl IntoIterator<Item = &'a crate::model::Part>) -> Vec<PartKeys> {
        let (mut faces, mut edges) = (0, 0);
        parts
            .into_iter()
            .map(|p| {
                let keys = PartKeys {
                    part: p.id,
                    faces,
                    edges,
                };
                faces += p.faces.iter().map(|f| f.id.0).max().unwrap_or(0);
                edges += p.edges.iter().map(|e| e.id.0).max().unwrap_or(0);
                keys
            })
            .collect()
    }

    /// The key of a face of this part.
    pub fn face(&self, id: FaceId) -> FaceId {
        FaceId(self.faces + id.0)
    }

    /// The key of an edge of this part.
    pub fn edge(&self, id: PartEdgeId) -> PartEdgeId {
        PartEdgeId(self.edges + id.0)
    }
}

/// The triangles of a joint whose two sides have the same mesh.
#[derive(Debug, Clone, PartialEq)]
pub struct MatchedFaces {
    /// The joint.
    pub joint: crate::ids::JointId,
    /// For every triangle its corners on the joint's first side and on its second side:
    /// corner `k` of one lies on corner `k` of the other. The first side's corners run so
    /// that the normal points out of its part.
    pub triangles: Vec<[[usize; 3]; 2]>,
}

/// The angle that the material fills at the edges (3D) and corners (2D) of the shape, in
/// degrees, from the exact CAD geometry and not from the mesh: 90 at the edge of a box, 270
/// at its inside corner, 180 where a rounding meets its neighbour or a split line runs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CadAngles {
    /// 3D: one entry per piece of [`FeMesh::edge_lines`], in the same order; `None` where
    /// it is not known (for example on the seam of a round face).
    pub lines: BTreeMap<PartEdgeId, Vec<Option<f64>>>,
    /// 2D: by corner node, where two different edges of the shape meet. Shells: the angle of the
    /// sheet round a corner of its faces, all faces there together (360 inside the sheet).
    pub corners: BTreeMap<usize, f64>,
    /// Shells: the share of each face (its key) in the angle at such a corner.
    pub of_faces: BTreeMap<(usize, FaceId), f64>,
}

impl FeMesh {
    /// The key of a part's face in `face_tris` (the id itself for a mesh of one part).
    /// `None` when the mesh has several parts and this one is not among them.
    pub fn face_key(&self, part: PartId, face: FaceId) -> Option<FaceId> {
        if self.parts.is_empty() {
            return Some(face);
        }
        let p = self.parts.iter().find(|p| p.keys.part == part)?;
        Some(p.keys.face(face))
    }

    /// The key of a part's edge in `edge_lines`, as [`FeMesh::face_key`].
    pub fn edge_key(&self, part: PartId, edge: PartEdgeId) -> Option<PartEdgeId> {
        if self.parts.is_empty() {
            return Some(edge);
        }
        let p = self.parts.iter().find(|p| p.keys.part == part)?;
        Some(p.keys.edge(edge))
    }

    /// The part and the face id behind a key of `face_tris`. The part is `None` for a mesh
    /// of one part (the key is then the face id).
    pub fn cad_face(&self, key: FaceId) -> (Option<PartId>, FaceId) {
        match self.parts.iter().rev().find(|p| p.keys.faces < key.0) {
            Some(p) => (Some(p.keys.part), FaceId(key.0 - p.keys.faces)),
            None => (None, key),
        }
    }

    /// The part and the edge id behind a key of `edge_lines`, as [`FeMesh::cad_face`].
    pub fn cad_edge(&self, key: PartEdgeId) -> (Option<PartId>, PartEdgeId) {
        match self.parts.iter().rev().find(|p| p.keys.edges < key.0) {
            Some(p) => (Some(p.keys.part), PartEdgeId(key.0 - p.keys.edges)),
            None => (None, key),
        }
    }

    /// The part a node belongs to; `None` for a mesh of one part.
    pub fn part_of_node(&self, node: usize) -> Option<PartId> {
        let p = self.parts.iter().find(|p| p.nodes.contains(&node))?;
        Some(p.keys.part)
    }

    /// The part an element belongs to (a tetrahedron, or a shell element by its
    /// [`FeMesh::shell_number`]); `None` for a mesh of one part.
    pub fn part_of_element(&self, element: usize) -> Option<PartId> {
        if let Some(e) = element.checked_sub(self.tets.len())
            && !self.parts.is_empty()
        {
            let p = (self.shells.parts.iter()).find(|p| p.elements.contains(&e))?;
            return Some(p.part);
        }
        let p = self.parts.iter().find(|p| p.elements.contains(&element))?;
        Some(p.keys.part)
    }

    /// The number of a shell element where the elements of a study are counted together, as in
    /// the error estimate: the tetrahedra come first.
    pub fn shell_number(&self, element: usize) -> usize {
        self.tets.len() + element
    }

    /// True for a 2D (triangle) mesh, i.e. one with a section plane.
    pub fn is_2d(&self) -> bool {
        self.plane.is_some()
    }

    /// True for a Tet10 or Tri6 mesh; for a mesh of shells only, whether those have 6 nodes.
    pub fn is_quadratic(&self) -> bool {
        if self.is_2d() {
            !self.tri_mid.is_empty()
        } else if self.tets.is_empty() {
            !self.shells.tri_mid.is_empty()
        } else {
            !self.mid.is_empty()
        }
    }

    /// "Tet4", "Tet10", "Tri3" or "Tri6" (also for shells); "Beam" for beams only.
    pub fn element_name(&self) -> &'static str {
        if !self.is_2d() && self.tets.is_empty() {
            match (self.shells.tris.is_empty(), self.is_quadratic()) {
                (false, true) => return "Tri6",
                (false, false) => return "Tri3",
                (true, _) if !self.beams.elements.is_empty() => return "Beam",
                (true, _) => {}
            }
        }
        match (self.is_2d(), self.is_quadratic()) {
            (false, false) => "Tet4",
            (false, true) => "Tet10",
            (true, false) => "Tri3",
            (true, true) => "Tri6",
        }
    }

    /// Number of elements.
    pub fn element_count(&self) -> usize {
        if self.is_2d() {
            self.tris.len()
        } else {
            self.tets.len() + self.shells.tris.len() + self.beams.elements.len()
        }
    }

    /// Whether some of it is shells or beams.
    pub fn has_shells_or_beams(&self) -> bool {
        !(self.shells.tris.is_empty() && self.beams.elements.is_empty())
    }

    /// Number of equations (3 per node in 3D, 2 per node in 2D; 6 for the nodes of shells and
    /// beams, which can turn).
    pub fn equation_count(&self) -> usize {
        let per_node = if self.is_2d() { 2 } else { 3 };
        let shells = self.shells.parts.iter().map(|p| p.nodes.len());
        let beams = self.beams.frames.iter().map(|f| f.nodes.len());
        per_node * self.nodes.len() + 3 * shells.chain(beams).sum::<usize>()
    }

    /// Checks the mesh is usable: node indices in range, one mid-node set per element
    /// (quadratic) or none (linear), and every element with positive size (volume for
    /// tetrahedra; area in the (u, v) plane, i.e. counter-clockwise, for triangles).
    /// The mesher calls this before handing a mesh over; the solver calls it again.
    pub fn validate(&self) -> Result<(), String> {
        if let Some(frame) = &self.plane {
            return self.validate_2d(frame);
        }
        let n = self.nodes.len();
        if self.tets.is_empty() && self.shells.tris.is_empty() && self.beams.elements.is_empty() {
            return Err("The mesh has no elements.".into());
        }
        self.shells.check(&self.nodes)?;
        self.beams.check(&self.nodes)?;
        if !self.mid.is_empty() && self.mid.len() != self.tets.len() {
            return Err(format!(
                "The mesh is inconsistent: {} elements but {} sets of mid-edge nodes.",
                self.tets.len(),
                self.mid.len()
            ));
        }
        let in_range = |i: &usize| *i < n;
        let bad_index = self.tets.iter().any(|t| !t.iter().all(in_range))
            || self.mid.iter().any(|m| !m.iter().all(in_range))
            || self
                .face_tris
                .values()
                .flatten()
                .any(|t| !t.iter().all(in_range))
            || self
                .edge_lines
                .values()
                .flatten()
                .any(|l| !l.iter().all(in_range));
        if bad_index {
            return Err("The mesh refers to a node that does not exist.".into());
        }
        let flipped = self
            .tets
            .iter()
            .filter(|t| tet_volume(&self.nodes, t) <= 0.0)
            .count();
        if flipped > 0 {
            return Err(format!(
                "The mesh has {flipped} element(s) with zero or negative volume."
            ));
        }
        Ok(())
    }

    fn validate_2d(&self, frame: &PlaneFrame) -> Result<(), String> {
        let n = self.nodes.len();
        if self.tris.is_empty() {
            return Err("The mesh has no elements.".into());
        }
        if !self.tets.is_empty() {
            return Err("The 2D mesh also has 3D elements.".into());
        }
        if !self.tri_mid.is_empty() && self.tri_mid.len() != self.tris.len() {
            return Err(format!(
                "The mesh is inconsistent: {} elements but {} sets of mid-edge nodes.",
                self.tris.len(),
                self.tri_mid.len()
            ));
        }
        let in_range = |i: &usize| *i < n;
        let bad_index = self.tris.iter().any(|t| !t.iter().all(in_range))
            || self.tri_mid.iter().any(|m| !m.iter().all(in_range))
            || self
                .edge_segs
                .values()
                .flatten()
                .any(|s| !s.iter().all(in_range));
        if bad_index {
            return Err("The mesh refers to a node that does not exist.".into());
        }
        let flipped = self
            .tris
            .iter()
            .filter(|t| {
                tri_area(frame, &self.nodes, t).partial_cmp(&0.0)
                    != Some(std::cmp::Ordering::Greater)
            })
            .count();
        if flipped > 0 {
            return Err(format!(
                "The mesh has {flipped} element(s) with zero or negative area (corners must run anticlockwise)."
            ));
        }
        Ok(())
    }
}

/// Signed volume of the tetrahedron with corners `t` (mm³): (p1−p0)·((p2−p0)×(p3−p0)) / 6.
/// Positive is the orientation SimpleSim uses. Indices must be in range.
pub fn tet_volume(nodes: &[Point], t: &[usize; 4]) -> f64 {
    let p = |i: usize| nodes[t[i]];
    let (p0, p1, p2, p3) = (p(0), p(1), p(2), p(3));
    let a = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
    let b = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
    let c = [p3[0] - p0[0], p3[1] - p0[1], p3[2] - p0[2]];
    let cross = [
        b[1] * c[2] - b[2] * c[1],
        b[2] * c[0] - b[0] * c[2],
        b[0] * c[1] - b[1] * c[0],
    ];
    (a[0] * cross[0] + a[1] * cross[1] + a[2] * cross[2]) / 6.0
}

/// Largest relative residual `|K u - f| / |f|` that counts as an accurate solve.
pub const RESIDUAL_LIMIT: f64 = 1e-6;
/// Largest force imbalance (fraction of the load) that counts as balanced.
pub const FORCE_BALANCE_LIMIT: f64 = 1e-3;

/// Largest moment imbalance (fraction of the moment scale, see
/// [`MomentBalance::imbalance`]) that counts as balanced: 1e-3 (0.1 %), the same as
/// [`FORCE_BALANCE_LIMIT`]. Both imbalances come from the same place: the part of the
/// equations the solver did not meet (the residual at the free unknowns, which the
/// accuracy check holds to 1e-6) and any load or reaction left out of the sums. So a
/// sound run is far below the limit, and a load or support term that is missing from the
/// sums shows up at about its own share of the moment.
pub const MOMENT_BALANCE_LIMIT: f64 = 1e-3;

/// Largest share of the load the soft springs may carry before the checks warn: 1e-3
/// (0.1 %), the same as [`FORCE_BALANCE_LIMIT`]. The spring forces are an extra load on
/// the part that the user did not apply; when they are at most 0.1 % of the applied load
/// they change the stresses by about that much or less, the same accuracy the force
/// balance check accepts.
pub const SOFT_SPRING_SHARE_LIMIT: f64 = 1e-3;

/// Largest share of the load the three hold points of inertia relief may take before the
/// checks warn: 1e-6, the same as [`RESIDUAL_LIMIT`]. With the loads balanced by the
/// part's inertia their reactions are zero up to round-off.
pub const INERTIA_SUPPORT_LIMIT: f64 = 1e-6;

/// How a part without enough fixtures was held in a run (see
/// [`crate::FreeParts`]). Not saved with the project.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FreePartsUsed {
    /// Weak springs to the ground at every node.
    SoftSprings {
        /// The force the springs take, as a share of the applied load (sum of the spring
        /// force magnitudes at the nodes / sum of the applied nodal force magnitudes); a
        /// fraction, OK up to [`SOFT_SPRING_SHARE_LIMIT`].
        spring_share: f64,
        /// How far the part moved as a whole on the springs (mm): the largest movement
        /// of a node in the best-fit rigid-body motion of the displacements (least
        /// squares). It stays in the results (never removed silently); the check warns
        /// when it is larger than `elastic_motion`.
        rigid_motion: f64,
        /// The largest movement of a node once that rigid-body motion is taken away (mm):
        /// the part's own bending and stretching.
        elastic_motion: f64,
    },
    /// The loads balanced by the part's own inertia, held at three points (3-2-1).
    InertiaRelief {
        /// The force the three hold points take, as a share of the applied load (a
        /// fraction, OK up to [`INERTIA_SUPPORT_LIMIT`]).
        support_share: f64,
        /// The part's acceleration at its centre of mass (mm/s², world axes).
        acceleration: Point,
        /// The part's angular acceleration (rad/s², world axes).
        angular_acceleration: Point,
    },
}

impl FreePartsUsed {
    /// True when the springs or hold points take no more than their limit.
    pub fn ok(&self) -> bool {
        match *self {
            Self::SoftSprings {
                spring_share,
                rigid_motion,
                elastic_motion,
            } => spring_share <= SOFT_SPRING_SHARE_LIMIT && rigid_motion <= elastic_motion,
            Self::InertiaRelief { support_share, .. } => support_share <= INERTIA_SUPPORT_LIMIT,
        }
    }

    /// The check line for this run (always shown: the owner asked that every run with
    /// soft springs or inertia relief says so).
    pub fn line(&self) -> CheckLine {
        match *self {
            Self::SoftSprings {
                spring_share,
                rigid_motion,
                elastic_motion,
            } => {
                let moved = format!(
                    "The part moved about {} mm as a whole on the soft springs (its own bending \
                     and stretching: {} mm).",
                    length_text(rigid_motion),
                    length_text(elastic_motion)
                );
                if self.ok() {
                    CheckLine {
                        ok: true,
                        text: format!(
                            "\u{2713} Soft springs on \u{2014} results assume the part is held only \
                             by weak springs. They take {:.4} % of the load. {moved}",
                            spring_share * 100.0
                        ),
                    }
                } else if spring_share > SOFT_SPRING_SHARE_LIMIT {
                    CheckLine {
                        ok: false,
                        text: format!(
                            "\u{26a0} Soft springs on \u{2014} results assume the part is held only \
                             by weak springs, but they take {:.3} % of the load, so the loads do \
                             not balance. {moved} Add fixtures that hold the part, or use inertia \
                             relief.",
                            spring_share * 100.0
                        ),
                    }
                } else {
                    CheckLine {
                        ok: false,
                        text: format!(
                            "\u{26a0} Soft springs on \u{2014} results assume the part is held only \
                             by weak springs. {moved} That is more than the part's own movement, \
                             so the displacement plot shows mostly that drift (the stresses do \
                             not change with it). The loads do not quite balance: check them, \
                             add fixtures, or use inertia relief."
                        ),
                    }
                }
            }
            Self::InertiaRelief { support_share, .. } if self.ok() => CheckLine {
                ok: true,
                text: format!(
                    "\u{2713} Inertia relief on \u{2014} the loads are balanced by the part's own \
                     inertia (it accelerates as a rigid body). The three hold points take \
                     {:.4} % of the load.",
                    support_share * 100.0
                ),
            },
            Self::InertiaRelief { support_share, .. } => CheckLine {
                ok: false,
                text: format!(
                    "\u{26a0} Inertia relief on \u{2014} but the three hold points take {:.4} % of \
                     the load, so the inertia does not balance the loads. Check the loads.",
                    support_share * 100.0
                ),
            },
        }
    }
}

/// A length (mm) in a check line: 3 decimals from 0.001 mm up, else 3 significant figures
/// in powers of ten (so a small value is never written as 0).
fn length_text(v: f64) -> String {
    if v == 0.0 || v.abs() >= 1e-3 {
        format!("{v:.3}")
    } else {
        format!("{v:.2e}")
    }
}

/// One line of the solve checks, ready to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckLine {
    /// True if the check passed (shown with a tick), false for a warning.
    pub ok: bool,
    /// Plain-English text, starting with the tick or warning sign.
    pub text: String,
}

/// The moment balance of a solve: the moments of the applied loads and of the reactions
/// about one reference point. Not saved with the project.
///
/// The reference point is the centre of the mesh's bounding box (2D: of the 2D mesh, in
/// its own plane). So every moment arm is at most half the part's diagonal (or the real
/// distance to a remote load's point), wherever the part sits: moments about the world
/// origin of a part far from it would be large terms that cancel and lose digits.
///
/// - **Applied**: Σ (x − c) × f over the nodal loads (forces, pressures, torques, gravity,
///   bearing loads, flexible remote loads), plus, for each rigid remote load,
///   (p − c) × F + M at its point p.
/// - **Reaction**: Σ (x − c) × r over everything that holds the part: the reaction of every
///   constrained direction (fixtures, prescribed movements, hinges, rollers, supports on
///   edges, the three hold points of inertia relief), the force of every spring on the
///   part (elastic supports and soft springs), and the inertia loads of inertia relief (as
///   in the force balance, the inertia counts with the reactions).
///
/// The two balance: applied + reaction = 0. N·mm, world axes. Plane stress: totals over
/// the thickness; plane strain: per 1 mm of depth (as [`FixtureReaction`]); in 2D only the
/// moment about the section normal is summed (the in-plane moments of a 2D model are not
/// unknowns of the solve), so both vectors lie along the normal. Axisymmetric studies have
/// no moment balance check: every load and reaction is a ring round the axis, whose
/// moment about any point on the axis is zero by symmetry, so there is nothing to check
/// ([`SolveChecks::moment_balance`] is `None`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MomentBalance {
    /// The point the moments are taken about (mm, world).
    pub reference: Point,
    /// Moment of the applied loads about `reference` (N·mm, world axes).
    pub applied: Point,
    /// Moment of the reactions (and inertia loads) about `reference` (N·mm, world axes).
    pub reaction: Point,
    /// The moment scale the imbalance is judged against: Σ |(x − c) × f| over every term
    /// of both sums (each node's applied load, its support force, its spring force and its
    /// inertia load, each rigid remote load's force at its point) plus |M| of each rigid
    /// remote moment (N·mm). In 2D, the sum of the normal parts' sizes. Like the force
    /// scale, it is the moment the loads and supports really apply, so a pure torque
    /// (whose forces cancel) is judged against its own size.
    pub scale: f64,
}

impl MomentBalance {
    /// The moment imbalance |applied + reaction| / scale, as a fraction (0 when the scale
    /// is 0: then there is no load and no reaction, and every term is 0).
    pub fn imbalance(&self) -> f64 {
        let s: Point = std::array::from_fn(|k| self.applied[k] + self.reaction[k]);
        let norm = (s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt();
        if self.scale > 0.0 {
            norm / self.scale
        } else {
            norm
        }
    }
}

/// What was checked after solving. Not saved with the project.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SolveChecks {
    /// Relative residual `|K u - f| / |f|` of the equations that were solved; OK up to
    /// [`RESIDUAL_LIMIT`] (1e-6).
    pub residual: f64,
    /// Force imbalance `|applied + reaction|` divided by the largest of |applied|,
    /// |reaction| and the sum of the nodal force magnitudes (so a pure torque, whose forces
    /// cancel, is judged against the forces it really applies), as a fraction (not a
    /// percentage); OK up to [`FORCE_BALANCE_LIMIT`] (1e-3, i.e. 0.1 %).
    pub force_balance: f64,
    /// The moment balance ([`MomentBalance`]); OK while its imbalance is at most
    /// [`MOMENT_BALANCE_LIMIT`] (1e-3, i.e. 0.1 %). `None` when the moments were not
    /// checked: axisymmetric studies (see [`MomentBalance`]).
    pub moment_balance: Option<MomentBalance>,
    /// Soft springs or inertia relief, when the study used one ("Parts without enough
    /// fixtures"); `None` for a part held by its fixtures only.
    pub free_parts: Option<FreePartsUsed>,
}

impl SolveChecks {
    /// True if the forces balance. (A value that is not a number is not OK.)
    pub fn balance_ok(&self) -> bool {
        self.force_balance <= FORCE_BALANCE_LIMIT
    }

    /// True if the moments balance, or were not checked (axisymmetric). (A value that is
    /// not a number is not OK.)
    pub fn moment_ok(&self) -> bool {
        self.moment_balance
            .is_none_or(|m| m.imbalance() <= MOMENT_BALANCE_LIMIT)
    }

    /// True if the solver answer is accurate.
    pub fn residual_ok(&self) -> bool {
        self.residual <= RESIDUAL_LIMIT
    }

    /// True if every check passed.
    pub fn all_ok(&self) -> bool {
        self.balance_ok()
            && self.moment_ok()
            && self.residual_ok()
            && self.free_parts.is_none_or(|f| f.ok())
    }

    /// One plain-English line per check: force balance first, then moment balance (when
    /// it was checked), solver accuracy and the method for parts without enough fixtures.
    pub fn lines(&self) -> Vec<CheckLine> {
        let balance = if self.balance_ok() {
            CheckLine {
                ok: true,
                text: format!(
                    "\u{2713} Forces balance ({:.3} %)",
                    self.force_balance * 100.0
                ),
            }
        } else {
            CheckLine {
                ok: false,
                text: format!(
                    "\u{26a0} Forces do not balance ({:.3} % off). Check the loads and supports.",
                    self.force_balance * 100.0
                ),
            }
        };
        let accuracy = if self.residual_ok() {
            CheckLine {
                ok: true,
                text: format!(
                    "\u{2713} Solver answer is accurate (residual {:.0e})",
                    self.residual
                ),
            }
        } else {
            CheckLine {
                ok: false,
                text: format!(
                    "\u{26a0} The solver answer is not accurate (residual {:.0e}). Check the mesh for very thin or bad elements.",
                    self.residual
                ),
            }
        };
        let moments = self.moment_balance.map(|m| {
            let share = m.imbalance() * 100.0;
            if self.moment_ok() {
                CheckLine {
                    ok: true,
                    text: format!("\u{2713} Moments balance ({share:.3} %)"),
                }
            } else {
                CheckLine {
                    ok: false,
                    text: format!(
                        "\u{26a0} Moments do not balance ({share:.3} % off). Check the loads \
                         that turn the part (torques, remote loads, bearing loads) and the \
                         supports."
                    ),
                }
            }
        });
        let mut lines = vec![balance];
        lines.extend(moments);
        lines.push(accuracy);
        lines.extend(self.free_parts.map(|f| f.line()));
        lines
    }
}

/// The force and moment one fixture puts on the part (its reaction).
///
/// Force in N, world axes; moment in N·mm about the world origin (Σ x × f over the
/// fixture's nodes). An elastic support's reaction is the force of its springs. 2D
/// studies follow the rules of [`RunResults::reaction_total`]: plane stress forces are
/// totals over the thickness, plane strain forces are per 1 mm of depth (and so are
/// their moments), axisymmetric forces are totals round the circle and only the axial
/// part is kept (the radial ring forces cancel), with the moment of that axial force
/// acting along the axis.
#[derive(Debug, Clone, PartialEq)]
pub struct FixtureReaction {
    /// The fixture.
    pub fixture: FixtureId,
    /// Its name.
    pub name: String,
    /// Reaction force (N, world axes).
    pub force: Point,
    /// Reaction moment about the origin (N·mm, world axes).
    pub moment: Point,
    /// The same reaction in the fixture's own directions, for a fixture that has them (a
    /// set movement along a local coordinate system, or a cylindrical fixture); `None`
    /// for the others, whose directions are the world axes.
    pub own: Option<OwnReaction>,
}

/// A fixture's reaction in its own directions (see [`FixtureReaction::own`]).
///
/// Each part is the sum over the fixture's nodes of the nodal reaction force taken along
/// that node's direction, so it is exact wherever the world reaction is: for a coordinate
/// system it is the world force turned into the system's axes; for a cylindrical fixture
/// the radial part is Σ r̂·F (r̂ the unit direction from the axis to the node), the
/// tangential part is the moment about the axis Σ ((x − o) × F)·â, and the axial part
/// Σ â·F, with â the fixture's axis direction (see `coords::round_faces_axis`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OwnReaction {
    /// Along the x, y and z axes of a coordinate system (N).
    Axes {
        /// The coordinate system.
        system: crate::ids::CsId,
        /// Force along its x, y and z axes (N).
        force: Point,
    },
    /// About the axis of a cylindrical fixture.
    Cylindrical {
        /// Sum of the radial forces (N; outward positive).
        radial: f64,
        /// Moment about the axis (N·mm; right-handed about the axis direction).
        torque: f64,
        /// Force along the axis (N).
        axial: f64,
    },
}

/// Results of one run of a study. Per-node values are indexed like `mesh.nodes`.
#[derive(Debug, Clone)]
pub struct RunResults {
    /// The study that was run.
    pub study: StudyId,
    /// The study's dimension (3D, plane stress, plane strain or axisymmetric) when it
    /// was run.
    pub dimension: Dimension,
    /// [`study_inputs_hash`] when the run started: if it no longer matches, the results
    /// are out of date.
    pub inputs_hash: String,
    /// The mesh used.
    pub mesh: Arc<FeMesh>,
    /// Displacement of each node (mm).
    pub displacement: Vec<Point>,
    /// Stress at each node, averaged from the elements around it (MPa), in world
    /// components in the order xx, yy, zz, xy, yz, zx. For 2D studies this is the
    /// in-plane state rotated into world axes, with the out-of-plane component along the
    /// section normal: σzz of plane strain, the hoop stress σθθ of axisymmetric, 0 for
    /// plane stress (see [`RunResults::section_components`]).
    pub stress: Vec<[f64; 6]>,
    /// Von Mises stress at each node (MPa), from `stress`.
    pub von_mises: Vec<f64>,
    /// Strain at each node (dimensionless), averaged from the element strains B·u around
    /// it like `stress` (computed from the displacements, not from the stress), in world
    /// components xx, yy, zz, xy, yz, zx. The shears are **engineering** shear strains
    /// γ = 2 ε (γxy = ∂ux/∂y + ∂uy/∂x). 2D studies: the in-plane strain rotated into world
    /// axes, with the out-of-plane strain along the section normal: −ν/(1−ν)(εuu + εvv) in
    /// plane stress, 0 in plane strain, the hoop strain u_r / r in axisymmetric studies.
    /// See [`crate::strain`] for principal and equivalent strain.
    pub strain: Vec<[f64; 6]>,
    /// The reaction of each (not suppressed) fixture, in fixture-list order.
    pub reactions: Vec<FixtureReaction>,
    /// Yield strength of the material (MPa), if known; used for the factor of safety.
    pub yield_strength: Option<f64>,
    /// Ultimate (tensile) strength of the material (MPa), if known; used by the
    /// brittle factor-of-safety criteria.
    pub ultimate_strength: Option<f64>,
    /// Ultimate compressive strength of the material (MPa, positive), if known; used by
    /// the brittle factor-of-safety criteria.
    pub compressive_strength: Option<f64>,
    /// Sum of the reaction forces at the fixtures (N).
    pub reaction_total: Point,
    /// Sum of the applied loads (N).
    pub applied_total: Point,
    /// The checks made after solving.
    pub checks: SolveChecks,
    /// Time spent meshing (s).
    pub mesh_seconds: f64,
    /// Time spent solving (s).
    pub solve_seconds: f64,
    /// The Zienkiewicz–Zhu error estimate (where the mesh is too coarse), a guide that
    /// changes no other result; see [`crate::error_estimate`]. `None` when it was not
    /// worked out.
    pub error_estimate: Option<crate::error_estimate::ErrorEstimate>,
    /// Adaptive meshing: the numbers of every pass, why it stopped and the sharp corners.
    /// These results are those of the last pass. `None` for a run without it.
    pub adaptive: Option<Box<crate::adaptive::AdaptiveOutcome>>,
    /// A study with several parts or connectors: the numbers per part, joint and connector,
    /// the areas where the stress is not reliable, and the notes. `None` for one part.
    pub assembly: Option<Box<crate::assembly_results::AssemblyResults>>,
    /// A study with shells or frames of beams: turns, stress at both sides of every sheet,
    /// forces and stress along every beam, warnings and notes. `None` for solids only.
    pub thin: Option<Box<crate::thin_results::ThinResults>>,
}

impl RunResults {
    /// The highest von Mises stress (MPa). For beams it can be between two nodes, where
    /// `von_mises` does not have it.
    pub fn highest_von_mises(&self) -> f64 {
        let nodes = self.von_mises.iter().copied().fold(0.0, f64::max);
        let place = self.thin.as_ref().and_then(|t| t.highest_stress());
        place.map_or(nodes, |p| nodes.max(p.value))
    }

    /// The lowest factor of safety against yield anywhere, also between the nodes of beams;
    /// `None` as for [`RunResults::factor_of_safety`], infinite without any stress.
    pub fn lowest_factor_of_safety(&self) -> Option<f64> {
        let nodes = (self.factor_of_safety()?.iter().copied()).fold(f64::INFINITY, f64::min);
        let place = self.thin.as_ref().and_then(|t| t.lowest_factor_of_safety());
        Some(place.map_or(nodes, |p| nodes.min(p.0)))
    }

    /// Displacement magnitude at each node (mm).
    pub fn displacement_magnitude(&self) -> Vec<f64> {
        self.displacement
            .iter()
            .map(|u| (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt())
            .collect()
    }

    /// For 2D results, the stress at each node in the section frame: (σuu, σvv, σnn,
    /// τuv), MPa — for axisymmetric (σrr, σaa, σθθ, τra). `None` for 3D results or a mesh
    /// without a section plane.
    pub fn section_components(&self) -> Option<Vec<[f64; 4]>> {
        if !self.dimension.is_2d() {
            return None;
        }
        let frame = self.mesh.plane?;
        Some(
            self.stress
                .iter()
                .map(|s| frame.stress_to_section(s))
                .collect(),
        )
    }

    /// Equivalent (von Mises) strain at each node, from `strain`
    /// ([`crate::strain::equivalent_strain`]).
    pub fn equivalent_strain(&self) -> Vec<f64> {
        self.strain
            .iter()
            .map(crate::strain::equivalent_strain)
            .collect()
    }

    /// Principal strains at each node, E1 ≥ E2 ≥ E3, from `strain`
    /// ([`crate::strain::principal_strains`]).
    pub fn principal_strains(&self) -> Vec<[f64; 3]> {
        self.strain
            .iter()
            .map(crate::strain::principal_strains)
            .collect()
    }

    /// The hoop (circumferential) stress σθθ at each node, MPa. Axisymmetric results
    /// only; `None` otherwise.
    pub fn hoop_stress(&self) -> Option<Vec<f64>> {
        if !matches!(self.dimension, Dimension::Axisymmetric) {
            return None;
        }
        Some(self.section_components()?.iter().map(|c| c[2]).collect())
    }

    /// The material strengths the results were made with. With several parts: the strengths
    /// they all share (a value that differs is `None`); each part's own are in
    /// [`crate::assembly_results::PartResult::strengths`], and the factors of safety use
    /// those.
    pub fn strengths(&self) -> Strengths {
        Strengths {
            yield_strength: self.yield_strength,
            tensile_strength: self.ultimate_strength,
            compressive_strength: self.compressive_strength,
        }
    }

    /// Principal stresses at each node, P1 ≥ P2 ≥ P3 (MPa), from `stress`. For 2D
    /// results the out-of-plane stress is one of them (0 for plane stress). For shells and beams
    /// P1 is the largest and P3 the smallest on both sides or round the section, and P2 that at
    /// the place of the highest von Mises stress.
    pub fn principal_stresses(&self) -> Vec<[f64; 3]> {
        let mut out: Vec<[f64; 3]> = self.stress.iter().map(principal_stresses).collect();
        if let Some(t) = &self.thin {
            t.each_state(|node, p, _| {
                if let Some(to) = out.get_mut(node) {
                    to[0] = to[0].max(p[0]);
                    to[2] = to[2].min(p[2]);
                }
            });
        }
        out
    }

    /// Tresca stress P1 − P3 at each node (MPa): twice the maximum shear stress. For shells and
    /// beams the highest one on either side or round the section.
    pub fn tresca(&self) -> Vec<f64> {
        let one = |p: [f64; 3]| p[0] - p[2];
        let mut out: Vec<f64> = (self.stress.iter())
            .map(|s| one(principal_stresses(s)))
            .collect();
        if let Some(t) = &self.thin {
            t.each_state(|node, p, _| {
                if let Some(to) = out.get_mut(node) {
                    *to = to.max(one(p));
                }
            });
        }
        out
    }

    /// Whether `criterion` has every strength it needs, or the plain-English reason why not:
    /// true exactly when [`RunResults::factor_of_safety_by`] gives values. With several
    /// parts, shells or frames each one's own strengths are checked, not
    /// [`RunResults::strengths`].
    pub fn check_strengths(&self, criterion: FosCriterion) -> Result<(), MissingStrength> {
        if let Some(t) = &self.thin {
            return (t.items.iter()).try_for_each(|item| criterion.check(&item.strengths));
        }
        match self.assembly.as_deref().filter(|a| a.parts.len() > 1) {
            Some(a) => a
                .parts
                .iter()
                .try_for_each(|p| criterion.check(&p.strengths)),
            None => criterion.check(&self.strengths()),
        }
    }

    /// Factor of safety at each node by `criterion`, or the plain-English reason the
    /// material lacks a strength it needs. Where the stress does not count towards
    /// failure the value is `f64::INFINITY`. With several parts every node uses the
    /// strengths of its own part, and a strength that any of them lacks is an error (use
    /// [`RunResults::part_factor_of_safety`] for one part).
    pub fn factor_of_safety_by(
        &self,
        criterion: FosCriterion,
    ) -> Result<Vec<f64>, MissingStrength> {
        if let Some(t) = &self.thin {
            // Every part and frame with its own strengths, by its nodes.
            let mut out = vec![f64::INFINITY; self.von_mises.len()];
            for item in &t.items {
                criterion.check(&item.strengths)?;
                for i in item.nodes.clone() {
                    let vm = self.von_mises.get(i).copied().unwrap_or(f64::NAN);
                    let p = self.stress.get(i).map_or([f64::NAN; 3], principal_stresses);
                    if let Some(to) = out.get_mut(i) {
                        *to = criterion.factor_of_safety_from(p, vm, &item.strengths)?;
                    }
                }
            }
            let mut of = vec![None; self.von_mises.len()];
            for item in &t.items {
                let own = of.get_mut(item.nodes.clone());
                own.into_iter()
                    .for_each(|own| own.fill(Some(&item.strengths)));
            }
            Self::count_all_states(t, criterion, |node| *of.get(node)?, &mut out)?;
            return Ok(out);
        }
        if let Some(a) = self.assembly.as_deref().filter(|a| a.parts.len() > 1) {
            let mut out = Vec::with_capacity(self.von_mises.len());
            for p in &a.parts {
                out.extend(self.part_factor_of_safety(p, criterion)?);
            }
            return Ok(out);
        }
        let strengths = self.strengths();
        criterion.check(&strengths)?;
        // One value per node of `von_mises`. Von Mises needs no principal stresses; a node
        // without a stress tensor gives NaN for the other criteria (never a silent skip).
        self.von_mises
            .iter()
            .enumerate()
            .map(|(i, &vm)| {
                let principal = match criterion {
                    FosCriterion::VonMises => [0.0; 3],
                    _ => self.stress.get(i).map_or([f64::NAN; 3], principal_stresses),
                };
                criterion.factor_of_safety_from(principal, vm, &strengths)
            })
            .collect()
    }

    /// Lowers the factors of safety `out` of all nodes to that of the worst state on either side of
    /// a sheet or round the section of a beam, at the nodes for which `strengths` gives some.
    fn count_all_states<'s>(
        t: &crate::thin_results::ThinResults,
        criterion: FosCriterion,
        strengths: impl Fn(usize) -> Option<&'s Strengths>,
        out: &mut [f64],
    ) -> Result<(), MissingStrength> {
        if criterion == FosCriterion::VonMises {
            // The von Mises stress of a node is the highest of all its states already.
            return Ok(());
        }
        let mut wrong = None;
        t.each_state(|node, p, vm| {
            let (Some(to), Some(s)) = (out.get_mut(node), strengths(node)) else {
                return;
            };
            match criterion.factor_of_safety_from(p, vm, s) {
                Ok(v) if v < *to || v.is_nan() => *to = v,
                Ok(_) => {}
                Err(e) => wrong = Some(e),
            }
        });
        wrong.map_or(Ok(()), Err)
    }

    /// The factor of safety by `criterion` at the nodes of one part (`part.nodes`, in order)
    /// with that part's own strengths.
    pub fn part_factor_of_safety(
        &self,
        part: &crate::assembly_results::PartResult,
        criterion: FosCriterion,
    ) -> Result<Vec<f64>, MissingStrength> {
        criterion.check(&part.strengths)?;
        let mut out: Vec<f64> = (part.nodes.clone())
            .map(|i| {
                let vm = self.von_mises.get(i).copied().unwrap_or(f64::NAN);
                let principal = match criterion {
                    FosCriterion::VonMises => [0.0; 3],
                    _ => self.stress.get(i).map_or([f64::NAN; 3], principal_stresses),
                };
                criterion.factor_of_safety_from(principal, vm, &part.strengths)
            })
            .collect::<Result<_, _>>()?;
        if let Some(t) = &self.thin {
            let mut all = vec![f64::INFINITY; self.von_mises.len()];
            let own = |n: usize| part.nodes.contains(&n).then_some(&part.strengths);
            Self::count_all_states(t, criterion, own, &mut all)?;
            let own = all.get(part.nodes.clone()).unwrap_or_default();
            out.iter_mut().zip(own).for_each(|(a, b)| *a = a.min(*b));
        }
        Ok(out)
    }

    /// Factor of safety at each node: yield strength / von Mises stress (the maximum
    /// von Mises criterion). `None` without a yield strength. Where the stress is zero
    /// the value is `f64::INFINITY`. With several parts: each part's own yield strength,
    /// `None` when one of them has none.
    pub fn factor_of_safety(&self) -> Option<Vec<f64>> {
        if self.thin.is_some() || self.assembly.as_deref().is_some_and(|a| a.parts.len() > 1) {
            return self.factor_of_safety_by(FosCriterion::VonMises).ok();
        }
        let sy = self.yield_strength?;
        Some(
            self.von_mises
                .iter()
                .map(|&s| if s > 0.0 { sy / s } else { f64::INFINITY })
                .collect(),
        )
    }
}

/// Von Mises equivalent stress from stress components (xx, yy, zz, xy, yz, zx), MPa.
///
/// σ_vm = √(½[(σxx−σyy)² + (σyy−σzz)² + (σzz−σxx)²] + 3(τxy² + τyz² + τzx²))
/// (e.g. Budynas & Nisbett, *Shigley's Mechanical Engineering Design*, 10th ed., eq. 5-15).
pub fn von_mises(s: &[f64; 6]) -> f64 {
    let [xx, yy, zz, xy, yz, zx] = *s;
    (0.5 * ((xx - yy).powi(2) + (yy - zz).powi(2) + (zz - xx).powi(2))
        + 3.0 * (xy * xy + yz * yz + zx * zx))
        .sqrt()
}

/// What a target means for a run: face targets as a sorted face list (face groups
/// expanded, order and duplicates ignored), edge targets likewise as a sorted edge
/// list, and 3D part edge targets as a sorted part edge list; other targets as they
/// are.
#[derive(Serialize)]
enum TargetKey<'a> {
    Faces(Vec<FaceId>),
    Other(&'a Target),
    Edges(Vec<EdgeId>),
    PartEdges(Vec<PartEdgeId>),
    Beams(FrameId, Vec<BeamId>),
    BeamPoints(FrameId, Vec<BeamPointId>),
}

fn target_key<'a>(project: &Project, target: &'a Target) -> TargetKey<'a> {
    let faces = match target {
        Target::Faces { faces, .. } => Some(faces.clone()),
        Target::FaceGroup { group } => Some(
            project
                .face_group(*group)
                .map(|g| g.faces.clone())
                .unwrap_or_default(),
        ),
        _ => None,
    };
    let edges = match target {
        Target::Edges { edges, .. } => Some(edges.clone()),
        Target::EdgeGroup { group } => Some(
            project
                .edge_group(*group)
                .map(|g| g.edges.clone())
                .unwrap_or_default(),
        ),
        _ => None,
    };
    if let Some(mut e) = edges {
        e.sort();
        e.dedup();
        return TargetKey::Edges(e);
    }
    if let Target::PartEdges { edges, .. } = target {
        let mut e = edges.clone();
        e.sort();
        e.dedup();
        return TargetKey::PartEdges(e);
    }
    if let Target::Beams { frame, beams } = target {
        let mut b = beams.clone();
        b.sort();
        b.dedup();
        return TargetKey::Beams(*frame, b);
    }
    if let Target::BeamPoints { frame, points } = target {
        let mut x = points.clone();
        x.sort();
        x.dedup();
        return TargetKey::BeamPoints(*frame, x);
    }
    match faces {
        Some(mut f) => {
            f.sort();
            f.dedup();
            TargetKey::Faces(f)
        }
        None => TargetKey::Other(target),
    }
}

/// Everything a run of `study` depends on, hashed (SHA-256, hex): dimension (with the
/// plane-stress thickness), section (with its edges), solver settings, the part's file, the material values
/// (with the orthotropic values), the material directions (orthotropic materials only), mesh settings and the
/// unsuppressed fixtures and loads (face and edge groups resolved to their members), and the
/// part's split lines and their pieces (3D studies); with several parts or connectors also
/// every part's file, body, place and material, the joints and the connectors; for shells the
/// faces with their thickness and position, and for frames their points, beams, cross-section
/// sizes and material. Names do not change it, and neither do its fine models
/// (`fine_model::fine_model_inputs_hash` has theirs). `None` if the study does not exist.
pub fn study_inputs_hash(project: &Project, study: StudyId) -> Option<String> {
    #[derive(Serialize)]
    struct Inputs<'a> {
        dimension: &'a crate::model::Dimension,
        section: Option<&'a crate::model::Section>,
        solver: &'a crate::model::SolverSettings,
        part_sha256: Option<&'a str>,
        material: Option<(f64, f64, f64, [Option<f64>; 3])>,
        // Left out when absent or default, so the hash of a study that does not use
        // them is the same as before format version 4.
        #[serde(skip_serializing_if = "Option::is_none")]
        orthotropic: Option<&'a crate::model::Orthotropic>,
        #[serde(skip_serializing_if = "Option::is_none")]
        orientation: Option<&'a crate::model::MaterialOrientation>,
        mesh: &'a crate::model::MeshSettings,
        fixtures: Vec<(TargetKey<'a>, &'a crate::model::FixtureKind)>,
        loads: Vec<(TargetKey<'a>, &'a crate::model::LoadKind)>,
        // The frames of the coordinate systems the fixtures and loads name (format
        // version 7), so changing a system changes the hash. Left out when none.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        systems: Vec<(u64, crate::coords::Frame)>,
        // The split lines of the part and the pieces they make (format version 9; 3D
        // studies only: a 2D study is cut from the undivided part, and its own split
        // points are in `section`). Left out when the part has none.
        #[serde(skip_serializing_if = "Option::is_none")]
        splits: Option<Splits<'a>>,
        // Several parts, a body of a file, a moved part, joints and connectors (format
        // version 10). Left out for a study as in version 9.
        #[serde(skip_serializing_if = "Option::is_none")]
        assembly: Option<crate::assembly::AssemblyInputs<'a>>,
    }
    #[derive(Serialize)]
    struct Splits<'a> {
        lines: Vec<&'a crate::split::SplitLineKind>,
        faces: Vec<(crate::ids::FaceId, &'a str)>,
        edges: Vec<(crate::ids::PartEdgeId, &'a str)>,
    }
    let s = project.study(study)?;
    let several = s.is_assembly();
    let material_cell = project.material_cell(s.material_cell);
    // The one part may have its own material; an assembly's are in `assembly`.
    let own = s
        .part
        .filter(|_| !several)
        .and_then(|part| project.part_material(s, part));
    let chosen = match own {
        Some((m, _)) => Some(m),
        None if several => None,
        None => material_cell
            .and_then(|c| c.material)
            .and_then(|m| project.material(m)),
    };
    let orthotropic = chosen.and_then(|m| m.orthotropic.as_ref());
    // The directions only matter for an orthotropic material: an isotropic one gives
    // the same results whichever way they point.
    let orientation = own
        .map(|(_, o)| o)
        .or_else(|| material_cell.map(|c| &c.orientation))
        .filter(|o| orthotropic.is_some() && !o.is_default());
    let material = chosen.map(|m| {
        (
            m.youngs_modulus,
            m.poisson_ratio,
            m.density,
            [
                m.yield_strength,
                m.ultimate_strength,
                m.compressive_strength,
            ],
        )
    });
    // Sections carry a name; hash a copy without it.
    let section = s.section.and_then(|id| project.section(id)).map(|sec| {
        let mut sec = sec.clone();
        sec.name.clear();
        for s in &mut sec.split_points {
            s.id = crate::ids::SplitId(0);
            s.name.clear();
        }
        sec
    });
    let mut used: Vec<crate::ids::CsId> = Vec::new();
    if let Some(c) = project.fixture_cell(s.fixture_cell) {
        used.extend(
            c.fixtures
                .iter()
                .filter(|f| !f.suppressed)
                .filter_map(|f| crate::command::fixture_system(&f.kind)),
        );
    }
    if let Some(c) = project.load_cell(s.load_cell) {
        for l in c.loads.iter().filter(|l| !l.suppressed) {
            used.extend(crate::command::load_systems(&l.kind));
        }
    }
    used.sort();
    used.dedup();
    let systems = used
        .into_iter()
        .filter_map(|id| project.coordinate_system(id).map(|c| (id.0, c.frame)))
        .collect();
    let part = s.part.and_then(|p| project.part(p));
    let splits = part
        .filter(|p| !s.dimension.is_2d() && !p.split_lines.is_empty())
        .map(|p| Splits {
            lines: p.split_lines.iter().map(|x| &x.kind).collect(),
            faces: p
                .faces
                .iter()
                .map(|f| (f.id, f.fingerprint.as_str()))
                .collect(),
            edges: p
                .edges
                .iter()
                .map(|e| (e.id, e.fingerprint.as_str()))
                .collect(),
        });
    // Draft elements for shells change nothing in a study without a shell.
    let mut mesh = std::borrow::Cow::Borrowed(&project.mesh_cell(s.mesh_cell)?.settings);
    if mesh.draft_shells && !s.parts().iter().any(|id| project.is_shell(*id)) {
        mesh.to_mut().draft_shells = false;
    }
    let inputs = Inputs {
        systems,
        splits,
        assembly: crate::assembly::inputs(project, s),
        dimension: &s.dimension,
        section: section.as_ref(),
        solver: &s.solver_settings,
        part_sha256: part.map(|p| p.step.sha256.as_str()),
        material,
        orthotropic,
        orientation,
        mesh: &mesh,
        fixtures: project
            .fixture_cell(s.fixture_cell)?
            .fixtures
            .iter()
            .filter(|f| !f.suppressed)
            .map(|f| (target_key(project, &f.target), &f.kind))
            .collect(),
        loads: project
            .load_cell(s.load_cell)?
            .loads
            .iter()
            .filter(|l| !l.suppressed)
            .map(|l| (target_key(project, &l.target), &l.kind))
            .collect(),
    };
    let json = serde_json::to_vec(&inputs).ok()?;
    Some(format!("{:x}", Sha256::digest(&json)))
}

/// The first unsuppressed fixture or load that uses a part of file format 7 the solver
/// cannot solve yet, as a plain-English message (every kind is solved since issues #300
/// and #301; the exhaustive matches make a new kind decide here). The
/// solver refuses such a run with this message, so a study never runs with a load or
/// fixture silently left out or changed. `None` when everything can be solved.
pub fn not_solved_yet(fixtures: &[Fixture], loads: &[Load]) -> Option<String> {
    for f in fixtures.iter().filter(|f| !f.suppressed) {
        // Every fixture kind is solved (cylindrical fixtures and set movements along a
        // local coordinate system since issue #301).
        let why: Option<&str> = match &f.kind {
            FixtureKind::Fixed
            | FixtureKind::Roller
            | FixtureKind::Hinge
            | FixtureKind::Displacement { .. }
            | FixtureKind::Elastic { .. }
            | FixtureKind::Cylindrical { .. } => None,
        };
        if let Some(why) = why {
            return Some(format!(
                "Fixture '{}': {why}. Suppress it to run the study.",
                f.name
            ));
        }
    }
    for l in loads.iter().filter(|l| !l.suppressed) {
        // Every load kind is solved (equations, force per area and centrifugal loads since
        // issue #300; forces along a local coordinate system since issue #301).
        let why: Option<&str> = match &l.kind {
            LoadKind::Force { .. }
            | LoadKind::Pressure { .. }
            | LoadKind::Gravity { .. }
            | LoadKind::Torque { .. }
            | LoadKind::Bearing { .. }
            | LoadKind::Remote { .. }
            | LoadKind::ForcePerArea { .. }
            | LoadKind::Centrifugal { .. } => None,
        };
        if let Some(why) = why {
            return Some(format!(
                "Load '{}': {why}. Suppress it to run the study.",
                l.name
            ));
        }
    }
    None
}

/// Stage of a run, for the progress strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Stage {
    /// Not started.
    #[default]
    Waiting,
    /// Making the mesh.
    Meshing,
    /// Building the equations.
    Assembling,
    /// Solving the equations.
    Solving,
    /// Working out stresses.
    Stresses,
    /// Finished.
    Done,
}

impl Stage {
    /// Plain-English label ("Meshing", "Solving", ...).
    pub fn label(self) -> &'static str {
        match self {
            Stage::Waiting => "Waiting",
            Stage::Meshing => "Meshing",
            Stage::Assembling => "Building equations",
            Stage::Solving => "Solving",
            Stage::Stresses => "Working out stresses",
            Stage::Done => "Done",
        }
    }
}

/// A snapshot of run progress.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Progress {
    /// Current stage.
    pub stage: Stage,
    /// Fraction of the whole run done, 0..=1.
    pub fraction: f64,
    /// Number of mesh nodes, once known.
    pub nodes: Option<usize>,
    /// Number of elements, once known.
    pub elements: Option<usize>,
    /// Number of equations, once known.
    pub equations: Option<usize>,
    /// Adaptive meshing: the pass that is going (1 = the first) and the most there can
    /// be. `None` for a run without it. `fraction` is that of the pass.
    pub pass: Option<(u32, u32)>,
    /// A fine model: which run is going, that of the full study or its own. `None` for other
    /// runs. `fraction` covers both.
    pub step: Option<RunStep>,
}

/// One of the runs that a fine model needs ([`Progress::step`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStep {
    /// The full study, which runs first. The fine model follows.
    FullStudyFirst,
    /// The fine model, after the full study.
    FineModelSecond,
    /// The fine model alone: the full study had results.
    FineModelOnly,
}

impl RunStep {
    /// "Full study (run 1 of 2)", "Fine model (run 2 of 2)" or "Fine model".
    pub fn text(self) -> &'static str {
        match self {
            RunStep::FullStudyFirst => "Full study (run 1 of 2)",
            RunStep::FineModelSecond => "Fine model (run 2 of 2)",
            RunStep::FineModelOnly => "Fine model",
        }
    }

    /// Where the run lies in the whole: from, to.
    fn span(self) -> (f64, f64) {
        match self {
            RunStep::FullStudyFirst => (0.0, 0.5),
            RunStep::FineModelSecond => (0.5, 1.0),
            RunStep::FineModelOnly => (0.0, 1.0),
        }
    }
}

impl Progress {
    /// "Pass 2 of up to 5" while adaptive meshing is going.
    pub fn pass_text(&self) -> Option<String> {
        self.pass
            .map(|(pass, most)| format!("Pass {pass} of up to {most}"))
    }
}

/// Shared between a background run and the window: progress out, Cancel in.
/// Cheap to clone (all clones share the same state).
#[derive(Debug, Clone, Default)]
pub struct RunControl {
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<Progress>>,
    /// For the control of one step: that of the whole ([`RunControl::for_step`]).
    whole: Option<Arc<(RunControl, RunStep)>>,
}

impl RunControl {
    /// A fresh control: not cancelled, no progress.
    pub fn new() -> Self {
        Self::default()
    }

    /// A control for one run of several: Cancel is shared both ways, and its progress shows in
    /// this one as its part of the whole.
    pub fn for_step(&self, step: RunStep) -> Self {
        Self {
            cancel: Arc::clone(&self.cancel),
            progress: Arc::default(),
            whole: Some(Arc::new((self.clone(), step))),
        }
    }

    /// Asks the run to stop as soon as it can.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// True once [`RunControl::cancel`] has been called.
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// The latest progress.
    pub fn progress(&self) -> Progress {
        match self.progress.lock() {
            Ok(p) => p.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Changes the progress (called by the mesher and solver).
    pub fn update(&self, f: impl FnOnce(&mut Progress)) {
        match self.progress.lock() {
            Ok(mut p) => f(&mut p),
            Err(poisoned) => f(&mut poisoned.into_inner()),
        }
        self.tell_the_whole();
    }

    /// Shows the progress of a step in the control of the whole.
    fn tell_the_whole(&self) {
        let Some((control, step)) = self.whole.as_deref() else {
            return;
        };
        let mut now = self.progress();
        let (from, to) = step.span();
        now.fraction = from + (to - from) * now.fraction.clamp(0.0, 1.0);
        now.step = Some(*step);
        if now.stage == Stage::Done && *step == RunStep::FullStudyFirst {
            // Not the end of the whole.
            now.stage = Stage::Stresses;
        }
        match control.progress.lock() {
            Ok(mut p) => *p = now,
            Err(poisoned) => *poisoned.into_inner() = now,
        }
        control.tell_the_whole();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_progress_of_a_step_is_part_of_the_whole() {
        let whole = RunControl::new();
        let first = whole.for_step(RunStep::FullStudyFirst);
        first.update(|p| {
            p.stage = Stage::Done;
            p.fraction = 1.0;
            p.nodes = Some(7);
        });
        let p = whole.progress();
        assert_eq!((p.stage, p.fraction), (Stage::Stresses, 0.5));
        assert_eq!((p.nodes, p.step), (Some(7), Some(RunStep::FullStudyFirst)));
        assert_eq!(first.progress().stage, Stage::Done);
        let second = whole.for_step(RunStep::FineModelSecond);
        second.update(|p| p.fraction = 0.5);
        let p = whole.progress();
        assert_eq!((p.fraction, p.nodes), (0.75, None));
        whole.cancel();
        assert!(first.is_cancelled() && second.is_cancelled());
    }

    #[test]
    fn von_mises_of_uniaxial_and_pure_shear() {
        // Uniaxial: σ_vm = σ. Pure shear: σ_vm = √3 τ.
        assert!((von_mises(&[100.0, 0.0, 0.0, 0.0, 0.0, 0.0]) - 100.0).abs() < 1e-12);
        let t = 10.0;
        assert!((von_mises(&[0.0, 0.0, 0.0, t, 0.0, 0.0]) - 3f64.sqrt() * t).abs() < 1e-12);
        // Hydrostatic: zero.
        assert!(von_mises(&[5.0, 5.0, 5.0, 0.0, 0.0, 0.0]).abs() < 1e-12);
    }

    #[test]
    fn run_control_is_shared_between_clones() {
        let a = RunControl::new();
        let b = a.clone();
        b.update(|p| p.fraction = 0.5);
        b.cancel();
        assert!(a.is_cancelled());
        assert_eq!(a.progress().fraction, 0.5);
    }

    fn unit_tet() -> FeMesh {
        FeMesh {
            nodes: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
            ],
            tets: vec![[0, 1, 2, 3]],
            ..Default::default()
        }
    }

    #[test]
    fn validate_mesh() {
        let m = unit_tet();
        assert!((tet_volume(&m.nodes, &m.tets[0]) - 1.0 / 6.0).abs() < 1e-15);
        assert_eq!(m.validate(), Ok(()));
        let mut flipped = m.clone();
        flipped.tets[0] = [0, 2, 1, 3];
        assert!(flipped.validate().is_err());
        let mut out_of_range = m.clone();
        out_of_range.tets[0][3] = 9;
        assert!(out_of_range.validate().is_err());
        let mut bad_mid = m.clone();
        bad_mid.mid = vec![[0; 6], [0; 6]];
        assert!(bad_mid.validate().is_err());
        assert!(FeMesh::default().validate().is_err());
    }

    #[test]
    fn factor_of_safety() {
        let mut r = RunResults {
            error_estimate: None,
            adaptive: None,
            assembly: None,
            thin: None,
            strain: Vec::new(),
            reactions: Vec::new(),
            dimension: Dimension::Solid3d,
            study: StudyId(1),
            inputs_hash: String::new(),
            mesh: Arc::new(unit_tet()),
            displacement: vec![[3.0, 4.0, 0.0], [0.0; 3]],
            stress: vec![[0.0; 6]; 2],
            von_mises: vec![100.0, 0.0],
            yield_strength: Some(250.0),
            ultimate_strength: None,
            compressive_strength: None,
            reaction_total: [0.0; 3],
            applied_total: [0.0; 3],
            checks: SolveChecks::default(),
            mesh_seconds: 0.0,
            solve_seconds: 0.0,
        };
        assert_eq!(r.factor_of_safety(), Some(vec![2.5, f64::INFINITY]));
        assert_eq!(r.displacement_magnitude(), vec![5.0, 0.0]);
        r.yield_strength = None;
        assert_eq!(r.factor_of_safety(), None);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn principal_tresca_and_fos_per_node() {
        let mut r = RunResults {
            error_estimate: None,
            adaptive: None,
            assembly: None,
            thin: None,
            strain: Vec::new(),
            reactions: Vec::new(),
            dimension: Dimension::Solid3d,
            study: StudyId(1),
            inputs_hash: String::new(),
            mesh: Arc::new(unit_tet()),
            displacement: vec![[0.0; 3]; 2],
            // Node 0: σx = 80, σy = −40, τxy = 25 → P = 85, 0, −45. Node 1: zero.
            stress: vec![[80.0, -40.0, 0.0, 25.0, 0.0, 0.0], [0.0; 6]],
            von_mises: vec![von_mises(&[80.0, -40.0, 0.0, 25.0, 0.0, 0.0]), 0.0],
            yield_strength: Some(260.0),
            ultimate_strength: Some(200.0),
            compressive_strength: None,
            reaction_total: [0.0; 3],
            applied_total: [0.0; 3],
            checks: SolveChecks::default(),
            mesh_seconds: 0.0,
            solve_seconds: 0.0,
        };
        let p = r.principal_stresses();
        assert!((p[0][0] - 85.0).abs() < 1e-12 && p[0][1].abs() < 1e-12);
        assert!((p[0][2] + 45.0).abs() < 1e-12);
        let t = r.tresca();
        assert!((t[0] - 130.0).abs() < 1e-12 && t[1] == 0.0);
        let tresca = r.factor_of_safety_by(FosCriterion::Tresca).unwrap();
        assert!((tresca[0] - 2.0).abs() < 1e-12 && tresca[1] == f64::INFINITY);
        // Von Mises by criterion equals the old helper.
        assert_eq!(
            r.factor_of_safety_by(FosCriterion::VonMises).ok(),
            r.factor_of_safety()
        );
        // Mohr-Coulomb needs the compressive strength, and says so.
        let err = r
            .factor_of_safety_by(FosCriterion::MohrCoulomb)
            .unwrap_err();
        assert!(err.to_string().contains("compressive strength"));
        r.compressive_strength = Some(900.0);
        let mc = r.factor_of_safety_by(FosCriterion::MohrCoulomb).unwrap();
        // 1/n = 85/200 + 45/900 = 0.475.
        assert!((mc[0] - 1.0 / 0.475).abs() < 1e-12);
    }

    #[test]
    fn free_parts_lines_always_say_which_method_was_used() {
        let soft = SolveChecks {
            free_parts: Some(FreePartsUsed::SoftSprings {
                spring_share: 2e-5,
                rigid_motion: 1e-6,
                elastic_motion: 0.05,
            }),
            ..Default::default()
        };
        assert!(soft.all_ok());
        let lines = soft.lines();
        assert_eq!(lines.len(), 3);
        assert!(lines[2].ok);
        assert!(lines[2].text.starts_with(
            "\u{2713} Soft springs on \u{2014} results assume the part is held only by weak springs."
        ));
        assert!(
            lines[2].text.contains("0.0020 % of the load"),
            "{}",
            lines[2].text
        );
        let heavy = SolveChecks {
            free_parts: Some(FreePartsUsed::SoftSprings {
                spring_share: 0.02,
                rigid_motion: 1e-6,
                elastic_motion: 0.05,
            }),
            ..Default::default()
        };
        assert!(!heavy.all_ok());
        assert!(heavy.lines()[2].text.contains("2.000 % of the load"));
        // A drift larger than the part's own movement is a warning, with the number.
        let drift = SolveChecks {
            free_parts: Some(FreePartsUsed::SoftSprings {
                spring_share: 1e-6,
                rigid_motion: 12.0,
                elastic_motion: 0.05,
            }),
            ..Default::default()
        };
        assert!(!drift.all_ok());
        let text = &drift.lines()[2].text;
        assert!(
            text.contains("The part moved about 12.000 mm as a whole on the soft springs"),
            "{text}"
        );
        assert!(text.contains("0.050 mm"));
        assert!(
            soft.lines()[2].text.contains("about 1.00e-6 mm"),
            "{}",
            soft.lines()[2].text
        );
        let relief = SolveChecks {
            free_parts: Some(FreePartsUsed::InertiaRelief {
                support_share: 1e-14,
                acceleration: [0.0; 3],
                angular_acceleration: [0.0; 3],
            }),
            ..Default::default()
        };
        assert!(relief.all_ok());
        assert!(relief.lines()[2].text.contains("Inertia relief on"));
        let bad = SolveChecks {
            free_parts: Some(FreePartsUsed::InertiaRelief {
                support_share: 1e-3,
                acceleration: [0.0; 3],
                angular_acceleration: [0.0; 3],
            }),
            ..Default::default()
        };
        assert!(!bad.all_ok() && !bad.lines()[2].ok);
    }

    #[test]
    fn solve_check_wording() {
        let ok = SolveChecks {
            residual: 3e-12,
            force_balance: 0.0,
            ..Default::default()
        };
        assert!(ok.all_ok());
        let lines = ok.lines();
        assert_eq!(lines[0].text, "\u{2713} Forces balance (0.000 %)");
        assert!(
            lines[1]
                .text
                .starts_with("\u{2713} Solver answer is accurate")
        );
        assert!(lines.iter().all(|l| l.ok));
        let bad = SolveChecks {
            residual: 3e-4,
            force_balance: 0.01,
            ..Default::default()
        };
        assert!(!bad.all_ok());
        let lines = bad.lines();
        assert!(
            !lines[0].ok
                && lines[0]
                    .text
                    .starts_with("\u{26a0} Forces do not balance (1.000 % off)")
        );
        assert_eq!(
            lines[1].text,
            "\u{26a0} The solver answer is not accurate (residual 3e-4). Check the mesh for very thin or bad elements."
        );
        let nan = SolveChecks {
            residual: f64::NAN,
            force_balance: f64::NAN,
            ..Default::default()
        };
        assert!(!nan.all_ok());
    }

    /// The moment line: after the force line, a tick with the imbalance in per cent while
    /// it is at most 0.1 %, a warning naming what to check above it, none when the
    /// moments were not checked (axisymmetric), and a value that is not a number is a
    /// warning.
    #[test]
    fn moment_balance_wording() {
        let with = |applied: Point, reaction: Point, scale: f64| SolveChecks {
            residual: 1e-12,
            force_balance: 0.0,
            moment_balance: Some(MomentBalance {
                reference: [1.0, 2.0, 3.0],
                applied,
                reaction,
                scale,
            }),
            ..Default::default()
        };
        // 2e-5 off: 0.002 %.
        let ok = with([0.0, 1000.0, 0.0], [0.0, -999.98, 0.0], 1000.0);
        let imbalance = ok.moment_balance.map_or(f64::NAN, |m| m.imbalance());
        assert!((imbalance - 2e-5).abs() < 1e-12, "{imbalance}");
        assert!(ok.moment_ok() && ok.all_ok());
        let lines = ok.lines();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].text, "\u{2713} Forces balance (0.000 %)");
        assert_eq!(lines[1].text, "\u{2713} Moments balance (0.002 %)");
        assert!(
            lines[2]
                .text
                .starts_with("\u{2713} Solver answer is accurate")
        );
        // 1 % off: a warning that names what to check; the other lines are unchanged.
        let bad = with([0.0, 0.0, 500.0], [0.0, 0.0, -490.0], 1000.0);
        assert!(!bad.moment_ok() && !bad.all_ok() && bad.balance_ok());
        let lines = bad.lines();
        assert!(!lines[1].ok);
        assert_eq!(
            lines[1].text,
            "\u{26a0} Moments do not balance (1.000 % off). Check the loads that turn the \
             part (torques, remote loads, bearing loads) and the supports."
        );
        assert!(lines[0].ok && lines[2].ok);
        // Just at the limit is OK; just above is not.
        let at = with([0.0; 3], [MOMENT_BALANCE_LIMIT, 0.0, 0.0], 1.0);
        assert!(at.moment_ok());
        let above = with([0.0; 3], [MOMENT_BALANCE_LIMIT * 1.01, 0.0, 0.0], 1.0);
        assert!(!above.moment_ok());
        // Not a number: not OK.
        let nan = with([f64::NAN, 0.0, 0.0], [0.0; 3], 1.0);
        assert!(!nan.moment_ok() && !nan.all_ok());
        // Not checked (axisymmetric): no line, and it does not count against all OK.
        let none = SolveChecks {
            residual: 1e-12,
            ..Default::default()
        };
        assert!(none.moment_ok() && none.all_ok());
        assert!(none.lines().iter().all(|l| !l.text.contains("Moments")));
        // No load and no reaction: nothing to balance.
        assert_eq!(
            with([0.0; 3], [0.0; 3], 0.0)
                .moment_balance
                .map(|m| m.imbalance()),
            Some(0.0)
        );
    }

    #[test]
    fn bounds_of_points() {
        assert_eq!(bounds_of(&[]), None);
        let b = bounds_of(&[[1.0, -2.0, 3.0], [-1.0, 4.0, 0.0]]);
        assert_eq!(b, Some(([-1.0, -2.0, 0.0], [1.0, 4.0, 3.0])));
    }

    /// A 2D strain in a tilted plane: back in section axes (tensor rule, tensor shears
    /// γ / 2) it is what went in, and a pure in-plane shear γuv in the frame u = (1, 1,
    /// 0)/√2, v = Z gives the world engineering shears γxz = γyz = γuv / √2.
    #[test]
    fn strain_to_world_keeps_engineering_shears() {
        let s = std::f64::consts::FRAC_1_SQRT_2;
        let frame = PlaneFrame {
            origin: [0.0; 3],
            u: [s, s, 0.0],
            v: [0.0, 0.0, 1.0],
        };
        let e = [1e-3, -2e-4, 3e-5, 4e-4];
        let w = frame.strain_to_world(e);
        let back = frame.stress_to_section(&[w[0], w[1], w[2], w[3] / 2.0, w[4] / 2.0, w[5] / 2.0]);
        for k in 0..3 {
            assert!((back[k] - e[k]).abs() < 1e-18);
        }
        assert!((2.0 * back[3] - e[3]).abs() < 1e-18);
        let g = frame.strain_to_world([0.0, 0.0, 0.0, 1e-3]);
        assert!(
            (g[4] - 1e-3 * s).abs() < 1e-18 && (g[5] - 1e-3 * s).abs() < 1e-18,
            "{g:?}"
        );
        assert!(g[3].abs() < 1e-18);
    }
}
