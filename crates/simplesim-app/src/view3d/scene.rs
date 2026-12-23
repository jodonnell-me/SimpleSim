//! CPU-side scene: GPU vertex generation for a part's display mesh and for a results
//! surface, and ray picking (nearest hit).
//!
//! Ported from FEASolver (`fea-gui/src/scene.rs`, same owner, GPL) and adapted to
//! SimpleSim's `DisplayMesh` and `FeMesh`. Units are mm; the world is Z up.

use std::collections::BTreeSet;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use simplesim_core::FaceId;
use simplesim_core::run::{DisplayMesh, FeMesh, Point};

use super::colormap::ColorMap;
use super::slice::{
    CapTri, CutLine, SectionPlane, SliceIndex, slice_mesh_flat, slice_mesh_indexed,
    slice_mesh_lines,
};

/// How far past the section plane (mm) a picked point may be and still count as on the
/// kept side, so the cut face itself can be picked.
pub const CLIP_TOLERANCE: f32 = 1e-3;

/// One vertex of a shaded triangle.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Vertex {
    /// Position (mm).
    pub pos: [f32; 3],
    /// Unit normal.
    pub normal: [f32; 3],
    /// The plotted value (used when a contour is drawn).
    pub value: f32,
    /// Overlay colour (RGB, 0 to 1); alpha is how much of it replaces the base colour.
    pub tint: [f32; 4],
}

/// Wireframe fill: only triangles with an overlay colour (selected, hovered) stay drawn as
/// they are; every other triangle gets [`WIRE_HIDDEN_TINT`], so the shader leaves it out
/// from the front and uses it as the cut face under a section view. `tris` holds whole
/// triangles (three vertices each).
pub fn wireframe_fill(tris: &[Vertex]) -> Vec<Vertex> {
    tris.as_chunks::<3>()
        .0
        .iter()
        .flat_map(|t| {
            let marked = t[0].tint[3] > 0.0;
            t.map(|v| {
                if marked {
                    v
                } else {
                    Vertex {
                        tint: WIRE_HIDDEN_TINT,
                        ..v
                    }
                }
            })
        })
        .collect()
}

/// One end of a line segment (CAD edges).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct LineVertex {
    /// Position (mm).
    pub pos: [f32; 3],
}

/// Hover colour of a face (light blue).
pub const HOVER_TINT: [f32; 4] = [0.45, 0.72, 1.0, 0.65];
/// Colour of a selected face (stronger blue).
pub const SELECTED_TINT: [f32; 4] = [0.10, 0.38, 0.95, 0.80];
/// Marks a cut face made from the mesh: no overlay, and never drawn as a back face.
pub const CAP_TINT: [f32; 4] = [0.0, 0.0, 0.0, -1.0];
/// Marks a triangle of a wireframe part that is not selected or hovered: seen from the
/// front it is not drawn (the part stays see-through), but under a section view its
/// inside is still the cut face, drawn in the neutral cut colour.
pub const WIRE_HIDDEN_TINT: [f32; 4] = [0.0, 0.0, 0.0, 5.0];
/// No overlay.
pub const NO_TINT: [f32; 4] = [0.0; 4];

fn to_vec3(p: &Point) -> Vec3 {
    Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32)
}

/// The closest triangle hit by a ray.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    /// Index of the triangle.
    pub tri: usize,
    /// Distance along the ray (mm).
    pub dist: f32,
    /// Barycentric weights of the triangle's three corners.
    pub bary: [f32; 3],
}

/// Ray against one triangle (Moller-Trumbore, both sides); returns (distance, u, v).
fn ray_triangle(origin: Vec3, dir: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<(f32, f32, f32)> {
    let e1 = b - a;
    let e2 = c - a;
    let p = dir.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = 1.0 / det;
    let s = origin - a;
    let u = s.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = dir.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let dist = e2.dot(q) * inv;
    (dist > 0.0).then_some((dist, u, v))
}

/// Nearest triangle hit by a ray, over triangles given as corner positions.
pub fn pick_triangles(
    origin: Vec3,
    dir: Vec3,
    tris: impl Iterator<Item = [Vec3; 3]>,
) -> Option<Hit> {
    pick_triangles_where(origin, dir, tris, |_| true)
}

/// Like [`pick_triangles`], but a hit only counts where `keep(point)` is true (used to
/// look through the part of a surface that a section view has cut away).
pub fn pick_triangles_where(
    origin: Vec3,
    dir: Vec3,
    tris: impl Iterator<Item = [Vec3; 3]>,
    keep: impl Fn(Vec3) -> bool,
) -> Option<Hit> {
    let mut best: Option<Hit> = None;
    for (i, [a, b, c]) in tris.enumerate() {
        if let Some((dist, u, v)) = ray_triangle(origin, dir, a, b, c)
            && best.as_ref().is_none_or(|h| dist < h.dist)
            && keep(origin + dir * dist)
        {
            best = Some(Hit {
                tri: i,
                dist,
                bary: [1.0 - u - v, u, v],
            });
        }
    }
    best
}

/// A part's display mesh with positions converted for drawing.
#[derive(Debug, Clone)]
pub struct PartDisplay {
    /// The mesh from `simplesim_mesh::import_cad`.
    pub mesh: Arc<DisplayMesh>,
    /// Vertex positions as f32 (mm).
    pub pos: Vec<Vec3>,
    /// Centre of the bounding box (mm).
    pub center: Vec3,
    /// Radius of the bounding sphere (mm).
    pub radius: f32,
}

impl PartDisplay {
    /// Wraps a display mesh.
    pub fn new(mesh: Arc<DisplayMesh>) -> Self {
        let pos: Vec<Vec3> = mesh.positions.iter().map(to_vec3).collect();
        let (center, radius) = match mesh.bounds() {
            Some((lo, hi)) => {
                let (lo, hi) = (to_vec3(&lo), to_vec3(&hi));
                ((lo + hi) * 0.5, ((hi - lo).length() * 0.5).max(1e-6))
            }
            None => (Vec3::ZERO, 1.0),
        };
        Self {
            mesh,
            pos,
            center,
            radius,
        }
    }

    /// Lowest and highest corner of the part (mm).
    pub fn bounding_box(&self) -> Option<(Vec3, Vec3)> {
        self.mesh
            .bounds()
            .map(|(lo, hi)| (to_vec3(&lo), to_vec3(&hi)))
    }

    fn tri_corners(&self, t: &[u32; 3]) -> Option<[Vec3; 3]> {
        Some([
            *self.pos.get(t[0] as usize)?,
            *self.pos.get(t[1] as usize)?,
            *self.pos.get(t[2] as usize)?,
        ])
    }

    /// The nearest triangle hit by a ray, and the CAD face it belongs to.
    pub fn pick(&self, origin: Vec3, dir: Vec3) -> Option<(Hit, FaceId)> {
        self.pick_clipped(origin, dir, None)
    }

    /// Like [`PartDisplay::pick`], but ignores the part of the surface that a section view
    /// has cut away, and the faces seen from behind (through the cut).
    pub fn pick_clipped(
        &self,
        origin: Vec3,
        dir: Vec3,
        clip: Option<&SectionPlane>,
    ) -> Option<(Hit, FaceId)> {
        self.pick_filtered(origin, dir, clip, &BTreeSet::new())
    }

    /// [`PartDisplay::pick_clipped`] that also ignores the faces in `hidden` (hidden faces
    /// cannot be hit).
    pub fn pick_filtered(
        &self,
        origin: Vec3,
        dir: Vec3,
        clip: Option<&SectionPlane>,
        hidden: &BTreeSet<FaceId>,
    ) -> Option<(Hit, FaceId)> {
        let faces = &self.mesh.triangle_faces;
        let hit = pick_triangles_where(
            origin,
            dir,
            self.mesh.triangles.iter().enumerate().map(|(i, t)| {
                let is_hidden = faces.get(i).is_some_and(|f| hidden.contains(f));
                match self.tri_corners(t) {
                    // With a section view on, the inside of the part is seen through the
                    // cut (and drawn as the cut face), so a face seen from behind is not
                    // there to pick.
                    Some([a, b, c]) if clip.is_some() && (b - a).cross(c - a).dot(dir) > 0.0 => {
                        [Vec3::splat(f32::NAN); 3]
                    }
                    // A NaN corner never hits, so a hidden triangle is skipped.
                    Some(corners) if !is_hidden => corners,
                    _ => [Vec3::splat(f32::NAN); 3],
                }
            }),
            |p| clip.is_none_or(|c| c.keeps(p, CLIP_TOLERANCE)),
        )?;
        let face = *self.mesh.triangle_faces.get(hit.tri)?;
        Some((hit, face))
    }

    /// Shaded triangles. `tint` gives the overlay colour of each CAD face.
    pub fn vertices(&self, tint: impl Fn(FaceId) -> [f32; 4]) -> Vec<Vertex> {
        self.vertices_except(tint, &BTreeSet::new())
    }

    /// [`Self::vertices`] without the triangles of the faces in `hidden`.
    pub fn vertices_except(
        &self,
        tint: impl Fn(FaceId) -> [f32; 4],
        hidden: &BTreeSet<FaceId>,
    ) -> Vec<Vertex> {
        self.vertices_at(|face, _| tint(face), hidden)
    }

    /// Like [`Self::vertices_except`], but the overlay colour is asked for each corner
    /// of a triangle: `tint(face, position)`. A load by equation is previewed this way,
    /// the colour following the formula across the face.
    pub fn vertices_at(
        &self,
        tint: impl Fn(FaceId, [f32; 3]) -> [f32; 4],
        hidden: &BTreeSet<FaceId>,
    ) -> Vec<Vertex> {
        let mut out = Vec::with_capacity(self.mesh.triangles.len() * 3);
        for (i, t) in self.mesh.triangles.iter().enumerate() {
            let face = self.mesh.triangle_faces.get(i).copied();
            if face.is_some_and(|f| hidden.contains(&f)) {
                continue;
            }
            for &v in t {
                let n = self.mesh.normals.get(v as usize).map_or(Vec3::Z, to_vec3);
                let pos = self
                    .pos
                    .get(v as usize)
                    .copied()
                    .unwrap_or(Vec3::ZERO)
                    .to_array();
                out.push(Vertex {
                    pos,
                    normal: n.to_array(),
                    value: 0.0,
                    tint: face.map_or(NO_TINT, |f| tint(f, pos)),
                });
            }
        }
        out
    }

    /// The CAD edges as line segments.
    pub fn edge_vertices(&self) -> Vec<LineVertex> {
        let mut out = Vec::new();
        for line in &self.mesh.edges {
            for w in line.windows(2) {
                out.push(LineVertex {
                    pos: to_vec3(&w[0]).to_array(),
                });
                out.push(LineVertex {
                    pos: to_vec3(&w[1]).to_array(),
                });
            }
        }
        out
    }
}

/// What to plot on the part: a scalar per node over the boundary of the mesh.
#[derive(Debug, Clone)]
pub struct ResultsView {
    /// The finite element mesh (its boundary surface is drawn).
    pub mesh: Arc<FeMesh>,
    /// Displacement of each node (mm), for the deformed shape.
    pub displacement: Vec<Point>,
    /// The value at each node.
    pub values: Vec<f64>,
    /// The values mapped to the two ends of the colour map: (low, high).
    pub range: [f64; 2],
    /// Which colour map.
    pub color_map: ColorMap,
    /// Number of colour bands; 0 for a smooth plot.
    pub bands: u32,
    /// Flip the colour map (used for the factor of safety, where low is bad).
    pub reverse: bool,
    /// One value per element (tetrahedron), drawn flat on the faces of each element
    /// instead of the node values, for plots that belong to an element (mesh quality).
    /// `None` for plots with a value per node. The section's cut face uses the value of
    /// the element it cuts.
    pub element_values: Option<Vec<f64>>,
}

impl ResultsView {
    /// A displacement scale that makes the largest movement about a tenth of the part's
    /// size, so the deformed shape is easy to see. The caller must tell the user the scale
    /// (never hide it). Returns 1 when nothing moves.
    pub fn suggested_scale(&self) -> f64 {
        let max_u = self
            .displacement
            .iter()
            .map(|u| (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt())
            .fold(0.0, f64::max);
        let size = simplesim_core::run::bounds_of(&self.mesh.nodes)
            .map(|(lo, hi)| {
                ((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2) + (hi[2] - lo[2]).powi(2)).sqrt()
            })
            .unwrap_or(0.0);
        if max_u > 0.0 && size > 0.0 {
            0.1 * size / max_u
        } else {
            1.0
        }
    }
}

/// The boundary surface of a mesh, ready to draw and pick.
#[derive(Debug, Clone)]
pub struct ResultsSurface {
    /// Boundary triangles (corner node indices; for Tet10 the corner triangles).
    pub tris: Vec<[usize; 3]>,
    /// Node positions as drawn: the original, or moved by `scale` x displacement.
    pub pos: Vec<Vec3>,
    /// The section plane in force, if any: the surface on its cut-away side is not drawn
    /// and cannot be picked.
    pub clip: Option<SectionPlane>,
    /// The cut face, sliced from the mesh (empty without a section plane).
    pub cap: Vec<CapTri>,
    /// For a plot with a value per element: the value of each boundary triangle (that of
    /// the element it belongs to), same order as `tris`.
    pub flat: Option<Vec<f32>>,
    /// The mesh edges to draw in the Mesh style when they are not simply the edges of
    /// `tris` (a 2D Tri6 mesh, whose drawn triangles split each element in four).
    pub edges: Option<Vec<[usize; 2]>>,
    /// Which elements lie where along each axis, built the first time a plane across
    /// that axis is used, so that moving the plane only looks at the elements it crosses.
    index: [Option<SliceIndex>; 3],
}

/// Where the probe landed: the nearest node, the point, and (on the cut face) the value
/// interpolated at the point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProbeHit {
    /// The node nearest to the point.
    pub node: usize,
    /// The point hit (mm).
    pub point: Vec3,
    /// The plotted value at the point when it is on the cut face (linear between the
    /// values at the cut edges' ends, exactly what the colour shows); `None` on the
    /// outer surface, where the value of the nearest node is used.
    pub value: Option<f64>,
}

impl ResultsSurface {
    /// Builds the surface. `deform` is the displacement scale, or `None` to draw the
    /// original shape.
    pub fn new(view: &ResultsView, deform: Option<f64>) -> Self {
        // A 2D mesh is drawn flat: its own triangles (see `surface2d`).
        let plane = view
            .mesh
            .is_2d()
            .then(|| super::surface2d::plane_surface(&view.mesh));
        let tris: Vec<[usize; 3]> = match &plane {
            Some(p) => p.tris.clone(),
            None => view
                .mesh
                .face_tris
                .values()
                .flatten()
                .copied()
                .filter(|t| t.iter().all(|&n| n < view.mesh.nodes.len()))
                .collect(),
        };
        let pos = view
            .mesh
            .nodes
            .iter()
            .enumerate()
            .map(|(i, p)| match (deform, view.displacement.get(i)) {
                (Some(s), Some(u)) => Vec3::new(
                    (p[0] + s * u[0]) as f32,
                    (p[1] + s * u[1]) as f32,
                    (p[2] + s * u[2]) as f32,
                ),
                _ => to_vec3(p),
            })
            .collect();
        let flat = view.element_values.as_ref().map(|values| match &plane {
            Some(p) => p
                .element
                .iter()
                .map(|&e| values.get(e).copied().unwrap_or(0.0) as f32)
                .collect(),
            None => boundary_element_values(&view.mesh, &tris, values),
        });
        Self {
            tris,
            pos,
            clip: None,
            cap: Vec::new(),
            flat,
            edges: plane.map(|p| p.edges),
            index: [None, None, None],
        }
    }

    /// Cuts the surface with a section plane: slices the finite element mesh (as drawn,
    /// so the deformed shape is cut where it is) to make the cut face.
    pub fn with_section(mut self, view: &ResultsView, plane: SectionPlane) -> Self {
        self.set_section(view, Some(plane));
        self
    }

    /// Moves, or with `None` removes, the section plane. Only the cut face is made again:
    /// the surface stays as it is, and the elements near the plane are found through an
    /// index kept for each axis.
    pub fn set_section(&mut self, view: &ResultsView, plane: Option<SectionPlane>) {
        self.clip = plane;
        let Some(plane) = plane else {
            self.cap = Vec::new();
            return;
        };
        let slot = plane.axis.index();
        let mesh = &view.mesh;
        let index = self.index[slot]
            .get_or_insert_with(|| SliceIndex::build(&mesh.tets, &mesh.mid, &self.pos, plane.axis));
        self.cap = match &view.element_values {
            Some(values) => {
                slice_mesh_flat(&mesh.tets, &mesh.mid, &self.pos, values, &plane, index)
            }
            None => slice_mesh_indexed(
                &mesh.tets,
                &mesh.mid,
                &self.pos,
                &view.values,
                &plane,
                index,
            ),
        };
    }

    /// The mesh lines on the cut face: the segments where `plane` cuts the element faces,
    /// as line vertices (two per segment) for the Mesh display style. Empty for a 2D mesh
    /// (it has no cut face).
    pub fn cut_line_vertices(
        &mut self,
        view: &ResultsView,
        plane: &SectionPlane,
    ) -> Vec<LineVertex> {
        let mesh = &view.mesh;
        let slot = plane.axis.index();
        let index = self.index[slot]
            .get_or_insert_with(|| SliceIndex::build(&mesh.tets, &mesh.mid, &self.pos, plane.axis));
        let lines: Vec<CutLine> = slice_mesh_lines(&mesh.tets, &self.pos, plane, index);
        lines
            .into_iter()
            .flatten()
            .map(|p| LineVertex { pos: p.to_array() })
            .collect()
    }

    /// Lowest and highest corner of the drawn surface (mm).
    pub fn bounding_box(&self) -> Option<(Vec3, Vec3)> {
        let first = *self.pos.first()?;
        let (mut lo, mut hi) = (first, first);
        for p in &self.pos {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        Some((lo, hi))
    }

    /// Centre and bounding-sphere radius of the drawn surface.
    pub fn bounds(&self) -> Option<(Vec3, f32)> {
        let first = *self.pos.first()?;
        let (mut lo, mut hi) = (first, first);
        for p in &self.pos {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        Some(((lo + hi) * 0.5, ((hi - lo).length() * 0.5).max(1e-6)))
    }

    /// The edges of the finite element mesh on the drawn surface, as line segments (each
    /// shared edge once). The section plane clips them in the shader.
    pub fn mesh_edge_vertices(&self) -> Vec<LineVertex> {
        if let Some(edges) = &self.edges {
            return edges
                .iter()
                .flat_map(|e| {
                    e.map(|n| LineVertex {
                        pos: self.pos[n].to_array(),
                    })
                })
                .collect();
        }
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for t in &self.tris {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                if seen.insert((a.min(b), a.max(b))) {
                    out.push(LineVertex {
                        pos: self.pos[a].to_array(),
                    });
                    out.push(LineVertex {
                        pos: self.pos[b].to_array(),
                    });
                }
            }
        }
        out
    }

    /// Flat-shaded triangles carrying the node values, or, for a plot with a value per
    /// element, the value of the element each triangle belongs to.
    pub fn vertices(&self, values: &[f64]) -> Vec<Vertex> {
        let mut out = Vec::with_capacity(self.tris.len() * 3);
        for (i, t) in self.tris.iter().enumerate() {
            let element = self.flat.as_ref().and_then(|f| f.get(i)).copied();
            let [a, b, c] = t.map(|n| self.pos[n]);
            let normal = (b - a).cross(c - a).normalize_or_zero().to_array();
            for &n in t {
                out.push(Vertex {
                    pos: self.pos[n].to_array(),
                    normal,
                    value: element.unwrap_or_else(|| values.get(n).copied().unwrap_or(0.0) as f32),
                    tint: NO_TINT,
                });
            }
        }
        out
    }

    /// The cut face as triangles carrying the interpolated values (empty without a
    /// section plane).
    pub fn cap_vertices(&self) -> Vec<Vertex> {
        let Some(plane) = &self.clip else {
            return Vec::new();
        };
        let (normal, _) = plane.normal_and_offset();
        let mut out = Vec::with_capacity(self.cap.len() * 3);
        for t in &self.cap {
            for k in 0..3 {
                out.push(Vertex {
                    pos: t.pos[k].to_array(),
                    normal: normal.to_array(),
                    value: t.value[k],
                    tint: CAP_TINT,
                });
            }
        }
        out
    }

    /// The node nearest to where a ray first hits the surface, and the hit point (mm).
    /// Used by the probe. Only corner nodes can be picked.
    pub fn pick_node(&self, origin: Vec3, dir: Vec3) -> Option<(usize, Vec3)> {
        self.pick_probe(origin, dir).map(|h| (h.node, h.point))
    }

    /// Where a ray first hits the surface or the cut face: the nearest node, the point
    /// and, on the cut face, the value interpolated at the point (so the number matches
    /// the colour under the cursor).
    pub fn pick_probe(&self, origin: Vec3, dir: Vec3) -> Option<ProbeHit> {
        let clip = self.clip.as_ref();
        let surface = pick_triangles_where(
            origin,
            dir,
            self.tris.iter().map(|t| t.map(|n| self.pos[n])),
            |p| clip.is_none_or(|c| c.keeps(p, CLIP_TOLERANCE)),
        )
        .map(|h| {
            let value = self
                .flat
                .as_ref()
                .and_then(|f| f.get(h.tri))
                .map(|v| f64::from(*v));
            (h.dist, self.tris[h.tri].to_vec(), value)
        });
        // The cut face: its corners lie on mesh edges; any of the edge's nodes can be
        // the nearest one. The value is linear across the triangle.
        let cut = pick_triangles(origin, dir, self.cap.iter().map(|t| t.pos)).map(|h| {
            let t = &self.cap[h.tri];
            let value: f32 = (0..3).map(|k| h.bary[k] * t.value[k]).sum();
            (
                h.dist,
                t.nodes.iter().flatten().copied().collect::<Vec<usize>>(),
                Some(f64::from(value)),
            )
        });
        let (dist, candidates, value) = match (surface, cut) {
            (Some(a), Some(b)) => {
                if b.0 <= a.0 + CLIP_TOLERANCE {
                    b
                } else {
                    a
                }
            }
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => return None,
        };
        let point = origin + dir * dist;
        let node = candidates.into_iter().min_by(|&a, &b| {
            let (da, db) = (
                self.pos[a].distance_squared(point),
                self.pos[b].distance_squared(point),
            );
            da.total_cmp(&db)
        })?;
        Some(ProbeHit { node, point, value })
    }
}

/// The value of the element each boundary triangle belongs to (`values` has one value per
/// tetrahedron, then one per shell element). A triangle that belongs to no element gets 0.
fn boundary_element_values(mesh: &FeMesh, tris: &[[usize; 3]], values: &[f64]) -> Vec<f32> {
    let key = |mut t: [usize; 3]| {
        t.sort_unstable();
        t
    };
    let mut owner = std::collections::HashMap::new();
    for (e, tet) in mesh.tets.iter().enumerate() {
        for skip in 0..4 {
            let face: Vec<usize> = (0..4).filter(|&k| k != skip).map(|k| tet[k]).collect();
            owner.insert(key([face[0], face[1], face[2]]), e);
        }
    }
    for (e, t) in mesh.shells.tris.iter().enumerate() {
        owner.insert(key(*t), mesh.shell_number(e));
    }
    tris.iter()
        .map(|t| {
            owner
                .get(&key(*t))
                .and_then(|&e| values.get(e))
                .copied()
                .unwrap_or(0.0) as f32
        })
        .collect()
}

/// Small meshes for tests in this module and in `symbols` and `render`.
#[cfg(test)]
pub(crate) mod test_data {
    use super::*;
    use std::collections::BTreeMap;

    /// A 10 x 20 x 30 mm box as a display mesh: 6 faces (ids 1 to 6), 2 triangles each,
    /// 4 own vertices per face. Face order: -X, +X, -Y, +Y, -Z, +Z.
    pub(crate) fn box_display() -> DisplayMesh {
        let (lx, ly, lz) = (10.0, 20.0, 30.0);
        let mut m = DisplayMesh::default();
        let mut add = |id: u32, n: [f64; 3], corners: [[f64; 3]; 4]| {
            let base = m.positions.len() as u32;
            for c in corners {
                m.positions.push(c);
                m.normals.push(n);
            }
            m.triangles.push([base, base + 1, base + 2]);
            m.triangles.push([base, base + 2, base + 3]);
            m.triangle_faces.push(FaceId(id));
            m.triangle_faces.push(FaceId(id));
        };
        add(
            1,
            [-1.0, 0.0, 0.0],
            [
                [0.0, 0.0, 0.0],
                [0.0, 0.0, lz],
                [0.0, ly, lz],
                [0.0, ly, 0.0],
            ],
        );
        add(
            2,
            [1.0, 0.0, 0.0],
            [[lx, 0.0, 0.0], [lx, ly, 0.0], [lx, ly, lz], [lx, 0.0, lz]],
        );
        add(
            3,
            [0.0, -1.0, 0.0],
            [
                [0.0, 0.0, 0.0],
                [lx, 0.0, 0.0],
                [lx, 0.0, lz],
                [0.0, 0.0, lz],
            ],
        );
        add(
            4,
            [0.0, 1.0, 0.0],
            [[0.0, ly, 0.0], [0.0, ly, lz], [lx, ly, lz], [lx, ly, 0.0]],
        );
        add(
            5,
            [0.0, 0.0, -1.0],
            [
                [0.0, 0.0, 0.0],
                [0.0, ly, 0.0],
                [lx, ly, 0.0],
                [lx, 0.0, 0.0],
            ],
        );
        add(
            6,
            [0.0, 0.0, 1.0],
            [[0.0, 0.0, lz], [lx, 0.0, lz], [lx, ly, lz], [0.0, ly, lz]],
        );
        m.edges.push(vec![[0.0, 0.0, 0.0], [lx, 0.0, 0.0]]);
        m
    }

    /// Two tetrahedra sharing a face, as an `FeMesh` with the boundary grouped by face.
    pub(crate) fn two_tets() -> FeMesh {
        FeMesh {
            nodes: vec![
                [0.0, 0.0, 0.0],
                [10.0, 0.0, 0.0],
                [0.0, 10.0, 0.0],
                [0.0, 0.0, 10.0],
                [10.0, 10.0, 10.0],
            ],
            tets: vec![[0, 1, 2, 3], [1, 2, 3, 4]],
            mid: vec![],
            face_tris: BTreeMap::from([(
                FaceId(1),
                vec![
                    [0, 2, 1],
                    [0, 1, 3],
                    [0, 3, 2],
                    [1, 2, 4],
                    [1, 4, 3],
                    [2, 3, 4],
                ],
            )]),
            notes: Vec::new(),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::test_data::*;
    use super::*;

    #[test]
    fn a_plot_with_a_value_per_element_is_flat_on_each_elements_faces() {
        let mesh = Arc::new(two_tets());
        let view = ResultsView {
            displacement: vec![[0.0; 3]; mesh.nodes.len()],
            values: vec![0.0; mesh.nodes.len()],
            mesh: Arc::clone(&mesh),
            range: [1.0, 5.0],
            color_map: ColorMap::Viridis,
            bands: 0,
            reverse: false,
            element_values: Some(vec![1.0, 5.0]),
        };
        let surface = ResultsSurface::new(&view, None);
        let v = surface.vertices(&view.values);
        assert_eq!(v.len(), 18);
        // The first three boundary triangles belong to element 0, the last three to element 1.
        assert!(v[..9].iter().all(|v| v.value == 1.0));
        assert!(v[9..].iter().all(|v| v.value == 5.0));
        // Without element values the node values are drawn.
        let plain = ResultsView {
            element_values: None,
            values: vec![7.0; mesh.nodes.len()],
            ..view.clone()
        };
        let surface = ResultsSurface::new(&plain, None);
        assert!(
            surface
                .vertices(&plain.values)
                .iter()
                .all(|v| v.value == 7.0)
        );
    }

    #[test]
    fn the_cut_face_of_an_element_plot_takes_the_value_of_the_element_it_cuts() {
        let mesh = Arc::new(two_tets());
        let view = ResultsView {
            displacement: vec![[0.0; 3]; mesh.nodes.len()],
            values: vec![0.0; mesh.nodes.len()],
            mesh: Arc::clone(&mesh),
            range: [1.0, 5.0],
            color_map: ColorMap::Viridis,
            bands: 0,
            reverse: false,
            element_values: Some(vec![1.0, 5.0]),
        };
        let plane = SectionPlane {
            axis: super::super::slice::Axis::Z,
            offset: 2.0,
            flip: false,
        };
        let surface = ResultsSurface::new(&view, None).with_section(&view, plane);
        assert!(!surface.cap.is_empty());
        for t in &surface.cap {
            assert!(
                t.value.iter().all(|&v| v == t.value[0]),
                "flat, not blended"
            );
            assert!(t.value[0] == 1.0 || t.value[0] == 5.0);
        }
        // Both elements are cut at z = 2 (element 0 spans z 0..10, element 1 spans 0..10).
        assert!(surface.cap.iter().any(|t| t.value[0] == 1.0));
        assert!(surface.cap.iter().any(|t| t.value[0] == 5.0));
    }

    #[test]
    fn picking_a_ray_hits_the_expected_face() {
        let part = PartDisplay::new(Arc::new(box_display()));
        // From above, straight down: the top (+Z) face, id 6.
        let (hit, face) = part.pick(Vec3::new(3.0, 5.0, 100.0), -Vec3::Z).unwrap();
        assert_eq!(face, FaceId(6));
        assert!((hit.dist - 70.0).abs() < 1e-4);
        // From +X towards -X at mid height: the +X face, id 2.
        let (_, face) = part.pick(Vec3::new(50.0, 10.0, 15.0), -Vec3::X).unwrap();
        assert_eq!(face, FaceId(2));
        // A ray that misses.
        assert!(part.pick(Vec3::new(50.0, 50.0, 15.0), -Vec3::X).is_none());
    }

    #[test]
    fn picking_returns_the_nearest_of_two_faces_behind_each_other() {
        let part = PartDisplay::new(Arc::new(box_display()));
        // Straight down through the box: it crosses +Z (z=30) before -Z (z=0), from
        // above, and -Z before +Z from below.
        let (_, down) = part.pick(Vec3::new(5.0, 10.0, 100.0), -Vec3::Z).unwrap();
        let (_, up) = part.pick(Vec3::new(5.0, 10.0, -100.0), Vec3::Z).unwrap();
        assert_eq!(down, FaceId(6));
        assert_eq!(up, FaceId(5));
    }

    #[test]
    fn a_hidden_face_is_neither_picked_nor_drawn() {
        let part = PartDisplay::new(Arc::new(box_display()));
        let hidden = BTreeSet::from([FaceId(6)]);
        // The top face is hidden, so the ray from above reaches the face behind it, the
        // bottom (-Z, id 5), instead.
        let (_, face) = part
            .pick_filtered(Vec3::new(3.0, 5.0, 100.0), -Vec3::Z, None, &hidden)
            .unwrap();
        assert_eq!(face, FaceId(5));
        // Showing it again brings the top back.
        let (_, face) = part
            .pick_filtered(Vec3::new(3.0, 5.0, 100.0), -Vec3::Z, None, &BTreeSet::new())
            .unwrap();
        assert_eq!(face, FaceId(6));
        // Drawing leaves out the six triangles of the hidden face.
        let v = part.vertices_except(|_| NO_TINT, &hidden);
        assert_eq!(v.len(), 30);
    }

    #[test]
    fn display_vertices_carry_the_face_tint() {
        let part = PartDisplay::new(Arc::new(box_display()));
        let v = part.vertices(|f| {
            if f == FaceId(6) {
                SELECTED_TINT
            } else {
                NO_TINT
            }
        });
        assert_eq!(v.len(), 36);
        assert_eq!(v.iter().filter(|v| v.tint == SELECTED_TINT).count(), 6);
        assert!(
            (part.radius - (10.0_f32.powi(2) + 20.0_f32.powi(2) + 30.0_f32.powi(2)).sqrt() / 2.0)
                .abs()
                < 1e-4
        );
        assert_eq!(part.edge_vertices().len(), 2);
    }

    fn results() -> ResultsView {
        let mesh = Arc::new(two_tets());
        ResultsView {
            displacement: vec![[0.0, 0.0, 1.0]; mesh.nodes.len()],
            values: (0..mesh.nodes.len()).map(|i| i as f64).collect(),
            mesh,
            range: [0.0, 4.0],
            color_map: ColorMap::Viridis,
            bands: 0,
            reverse: false,
            element_values: None,
        }
    }

    #[test]
    fn pick_node_returns_the_nearest_node_of_the_hit_triangle() {
        let view = results();
        let surface = ResultsSurface::new(&view, None);
        // Straight up onto the bottom triangle (0,2,1) at z = 0, close to node 1.
        let (node, point) = surface
            .pick_node(Vec3::new(8.0, 1.0, -50.0), Vec3::Z)
            .unwrap();
        assert_eq!(node, 1);
        assert!(point.z.abs() < 1e-4 && (point.x - 8.0).abs() < 1e-4);
        // Closer to node 2.
        let (node, _) = surface
            .pick_node(Vec3::new(1.0, 8.0, -50.0), Vec3::Z)
            .unwrap();
        assert_eq!(node, 2);
        // Closer to the origin node.
        let (node, _) = surface
            .pick_node(Vec3::new(1.0, 1.0, -50.0), Vec3::Z)
            .unwrap();
        assert_eq!(node, 0);
        assert!(
            surface
                .pick_node(Vec3::new(80.0, 80.0, -50.0), Vec3::Z)
                .is_none()
        );
    }

    #[test]
    fn a_section_cuts_the_surface_and_the_probe_finds_the_cut_face() {
        let view = results();
        let plane = SectionPlane {
            axis: super::super::slice::Axis::X,
            offset: 3.0,
            flip: false,
        };
        let surface = ResultsSurface::new(&view, None).with_section(&view, plane);
        assert!(!surface.cap.is_empty());
        let total: f32 = surface.cap.iter().map(super::super::slice::tri_area).sum();
        assert!(total > 1.0, "{total}");
        // The cut face is drawn with the node values, marked so it is never a back face.
        let drawn = surface.vertices(&view.values);
        assert_eq!(drawn.len(), surface.tris.len() * 3);
        let cap_drawn = surface.cap_vertices();
        assert_eq!(cap_drawn.len(), surface.cap.len() * 3);
        assert!(cap_drawn.iter().all(|v| v.tint == CAP_TINT));
        // A ray from +X (the cut-away side) hits the cut face at x = 3, not the far side.
        let (node, point) = surface
            .pick_node(Vec3::new(100.0, 2.0, 2.0), -Vec3::X)
            .unwrap();
        assert!((point.x - 3.0).abs() < 1e-3, "{point:?}");
        assert!(node < view.mesh.nodes.len());
        // A ray from -X sees the kept side's surface first, at x = 0.
        let (_, point) = surface
            .pick_node(Vec3::new(-100.0, 2.0, 2.0), Vec3::X)
            .unwrap();
        assert!(point.x.abs() < 1e-3, "{point:?}");
    }

    #[test]
    fn picking_a_part_looks_through_the_cut_away_side_and_ignores_the_inside() {
        let part = PartDisplay::new(Arc::new(box_display()));
        let plane = SectionPlane {
            axis: super::super::slice::Axis::Z,
            offset: 15.0,
            flip: false,
        };
        // Down from above, the top (z = 30) is cut away. What is left in the ray's way is
        // the bottom seen from inside, which is the cut face on screen: nothing to pick.
        let above = Vec3::new(5.0, 10.0, 100.0);
        assert!(part.pick_clipped(above, -Vec3::Z, Some(&plane)).is_none());
        // Without the cut, the top face is found as before.
        let (_, face) = part.pick_clipped(above, -Vec3::Z, None).unwrap();
        assert_eq!(face, FaceId(6));
        // Flipped, the top is kept and the bottom is cut away: the top is found from above.
        let flipped = SectionPlane {
            flip: true,
            ..plane
        };
        let (_, face) = part.pick_clipped(above, -Vec3::Z, Some(&flipped)).unwrap();
        assert_eq!(face, FaceId(6));
        // From below the bottom is a front face and is kept, and flipped it is cut away
        // with nothing real behind it.
        let below = Vec3::new(5.0, 10.0, -100.0);
        let (_, face) = part.pick_clipped(below, Vec3::Z, Some(&plane)).unwrap();
        assert_eq!(face, FaceId(5));
        assert!(
            part.pick_clipped(below, Vec3::Z, Some(&flipped)).is_none(),
            "the inside of the top is the cut face"
        );
        // A side face seen from outside is still picked through a cut elsewhere.
        let (_, face) = part
            .pick_clipped(Vec3::new(50.0, 10.0, 5.0), -Vec3::X, Some(&plane))
            .unwrap();
        assert_eq!(face, FaceId(2));
    }

    #[test]
    fn the_probe_value_on_the_cut_face_is_interpolated_at_the_point() {
        // Values linear in position: v = 2x + 3y - z + 5, at the nodes of two tets.
        let mesh = Arc::new(two_tets());
        let field = |p: &[f64; 3]| 2.0 * p[0] + 3.0 * p[1] - p[2] + 5.0;
        let view = ResultsView {
            displacement: vec![[0.0; 3]; mesh.nodes.len()],
            values: mesh.nodes.iter().map(field).collect(),
            mesh,
            range: [0.0, 40.0],
            color_map: ColorMap::Viridis,
            bands: 0,
            reverse: false,
            element_values: None,
        };
        let plane = SectionPlane {
            axis: super::super::slice::Axis::X,
            offset: 3.0,
            flip: false,
        };
        let surface = ResultsSurface::new(&view, None).with_section(&view, plane);
        // Several rays from the cut-away side, none of them near a node: the value is the
        // field at the hit point (exact for a linear field), not the nearest node's value.
        let mut checked = 0;
        for (y, z) in [
            (1.0_f32, 1.0_f32),
            (2.0, 2.5),
            (1.5, 4.0),
            (4.0, 1.0),
            (5.0, 4.5),
        ] {
            let Some(hit) = surface.pick_probe(Vec3::new(100.0, y, z), -Vec3::X) else {
                continue;
            };
            let value = hit.value.expect("a cut-face hit carries its own value");
            let p = hit.point;
            let exact = field(&[f64::from(p.x), f64::from(p.y), f64::from(p.z)]);
            assert!((value - exact).abs() < 1e-3, "{value} vs {exact} at {p:?}");
            let nearest = view.values[hit.node];
            assert!((value - nearest).abs() > 0.05, "not just the nearest node");
            checked += 1;
        }
        assert!(checked >= 3, "only {checked} rays hit the cut face");
        // A hit on the outer surface carries no value of its own.
        let hit = surface
            .pick_probe(Vec3::new(-100.0, 2.0, 2.0), Vec3::X)
            .unwrap();
        assert_eq!(hit.value, None);
    }

    #[test]
    fn moving_the_plane_changes_only_the_cut_face() {
        let view = results();
        let mut surface = ResultsSurface::new(&view, None);
        let tris = surface.tris.clone();
        let pos = surface.pos.clone();
        let mut plane = SectionPlane {
            axis: super::super::slice::Axis::X,
            offset: 2.0,
            flip: false,
        };
        surface.set_section(&view, Some(plane));
        let first = surface.cap.clone();
        plane.offset = 6.0;
        surface.set_section(&view, Some(plane));
        assert_ne!(first, surface.cap, "the cut face moved");
        assert_eq!(surface.tris, tris, "the surface is the same");
        assert_eq!(surface.pos, pos);
        // The same cut as a surface built from scratch.
        let fresh = ResultsSurface::new(&view, None).with_section(&view, plane);
        assert_eq!(fresh.cap, surface.cap);
        surface.set_section(&view, None);
        assert!(surface.cap.is_empty() && surface.clip.is_none());
        assert!(surface.cap_vertices().is_empty());
    }

    #[test]
    fn deformed_surface_moves_nodes_by_scale_times_displacement() {
        let view = results();
        let plain = ResultsSurface::new(&view, None);
        let moved = ResultsSurface::new(&view, Some(5.0));
        for (a, b) in plain.pos.iter().zip(&moved.pos) {
            assert!((b.z - a.z - 5.0).abs() < 1e-5 && b.x == a.x && b.y == a.y);
        }
        assert_eq!(plain.vertices(&view.values).len(), 18);
        // Largest movement 1 mm, part size about 17 mm: a tenth of that is 1.7 mm.
        let s = view.suggested_scale();
        assert!((s - 0.1 * 300.0_f64.sqrt()).abs() < 1e-9, "{s}");
    }

    /// True when `p` is inside the triangle `a b c` (in its plane) within `eps` mm.
    fn on_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3, eps: f32) -> bool {
        let n = (b - a).cross(c - a);
        let area2 = n.length();
        if (p - a).dot(n / area2).abs() > eps {
            return false;
        }
        // Barycentric weights from the sub-triangle areas.
        let w = |x: Vec3, y: Vec3| (y - x).cross(p - x).dot(n) / (area2 * area2);
        let (wa, wb, wc) = (w(b, c), w(c, a), w(a, b));
        let slack = eps / area2.sqrt();
        wa >= -slack && wb >= -slack && wc >= -slack
    }

    #[test]
    fn the_cut_face_has_mesh_lines_on_the_plane_and_on_element_faces() {
        let mesh = Arc::new(two_tets());
        let view = ResultsView {
            displacement: vec![[0.0; 3]; mesh.nodes.len()],
            values: vec![0.0; mesh.nodes.len()],
            mesh: Arc::clone(&mesh),
            range: [0.0, 1.0],
            color_map: ColorMap::Viridis,
            bands: 0,
            reverse: false,
            element_values: None,
        };
        let plane = SectionPlane {
            axis: super::super::slice::Axis::Z,
            offset: 2.0,
            flip: false,
        };
        let mut surface = ResultsSurface::new(&view, None).with_section(&view, plane);
        let lines = surface.cut_line_vertices(&view, &plane);
        // The first element is cut in a triangle (3 segments), the second in a quadrilateral
        // (4); the face they share is cut once: 3 + 4 - 1.
        assert_eq!(lines.len(), 2 * 6, "{lines:?}");
        let size = 10.0 * 3.0_f64.sqrt();
        for pair in lines.chunks(2) {
            let ends = [Vec3::from(pair[0].pos), Vec3::from(pair[1].pos)];
            for e in ends {
                // On the plane, to far better than the model size times 1e-9.
                assert!(
                    (f64::from(e.z) - 2.0).abs() <= 1e-9 * size,
                    "{e:?} is off the plane"
                );
            }
            assert!(ends[0].distance(ends[1]) > 1e-3, "a real segment");
            // Both ends lie on one face of one element.
            let on_a_face = mesh.tets.iter().any(|tet| {
                (0..4).any(|skip| {
                    let f: Vec<Vec3> = (0..4)
                        .filter(|&k| k != skip)
                        .map(|k| to_vec3(&mesh.nodes[tet[k]]))
                        .collect();
                    ends.iter().all(|&e| on_triangle(e, f[0], f[1], f[2], 1e-4))
                })
            });
            assert!(on_a_face, "{ends:?} is not on an element face");
        }
        assert!(!surface.cap.is_empty());
        // A plane that misses the mesh gives no lines.
        let missed = SectionPlane {
            offset: 50.0,
            ..plane
        };
        assert!(surface.cut_line_vertices(&view, &missed).is_empty());
    }

    #[test]
    fn a_wireframe_part_keeps_marked_faces_and_hides_the_others_from_the_front() {
        let display = box_display();
        let hidden = std::collections::BTreeSet::new();
        let part = PartDisplay::new(Arc::new(display));
        let first_face = part.mesh.triangle_faces[0];
        let all = part.vertices_except(
            |f| if f == first_face { HOVER_TINT } else { NO_TINT },
            &hidden,
        );
        let wire = wireframe_fill(&all);
        // Nothing is dropped: the cut face of a section view needs the back faces.
        assert_eq!(wire.len(), all.len());
        let marked = wire.iter().filter(|v| v.tint == HOVER_TINT).count();
        let hidden_count = wire.iter().filter(|v| v.tint == WIRE_HIDDEN_TINT).count();
        assert!(marked > 0 && hidden_count > 0);
        assert_eq!(marked + hidden_count, wire.len());
    }
}
