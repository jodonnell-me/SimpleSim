//! Reading results at points and along paths (issue #156).
//!
//! These are views of a run: nothing here changes the project, so there are no commands.
//! Units are the internal ones: points in mm, stress in MPa, displacement in mm.
//!
//! # How a point is found
//! A spatial grid (uniform cells over the mesh's bounding box, each cell listing the
//! elements whose padded bounding box touches it) gives the few elements that can hold a
//! point. Each is tested with barycentric coordinates of its **corner shape** (the
//! straight-sided tetrahedron or triangle of its corner nodes). A Tet10 / Tri6 element
//! with curved sides (mid-edge nodes off the straight edge) is therefore searched as its
//! straight corner shape; its value is then read with the full quadratic shape functions
//! at those coordinates. For straight-sided elements (every mid-edge node at its edge's
//! middle) this is exact.
//!
//! A point up to [`BOUNDARY_TOLERANCE`] of an element's height outside every element (for
//! example on a curved face, which a straight corner shape cuts off) reads the nearest
//! element's value at the closest point of its corner shape and is marked
//! [`Location::inside`] `= false`. A point further out is outside the part: `None`,
//! never a zero.
//!
//! # 2D studies
//! A point is taken into the section plane first: plane strain projects it onto the
//! plane (the body is long); plane stress does the same but a point further than half the
//! thickness from the plane is outside; axisymmetric uses the point's distance from the
//! symmetry axis as the radius and its position along the axis (so any point around the
//! axis reads the value of its (r, a) position).

use crate::ids::EdgeId;
use crate::model::Dimension;
use crate::run::{FeMesh, PlaneFrame, Point, RunResults, TET_EDGES};
use crate::units::Quantity;

/// How far outside an element (as a fraction of its height, in barycentric terms) a point
/// may be and still read that element's value: 5 %. This covers points on curved faces of
/// Tet10 / Tri6 meshes (a curved side bulges past the straight corner shape by about 2–3 %
/// of the element size at the default 36 elements per circle). A point on a straight
/// outer face is at most this far outside the part when it is accepted.
pub const BOUNDARY_TOLERANCE: f64 = 0.05;

/// Barycentric coordinates down to this (−1e-9) count as inside (round-off on faces).
const INSIDE_EPS: f64 = 1e-9;

/// The largest number of points one path or one query may have.
pub const MAX_POINTS: usize = 100_000;

// ---------------------------------------------------------------------------------------
// Small vector helpers shared by the results modules.

pub(crate) fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn add(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub(crate) fn scale(a: Point, s: f64) -> Point {
    [a[0] * s, a[1] * s, a[2] * s]
}

pub(crate) fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// True for a number greater than 0 (false for 0, negatives and NaN).
pub(crate) fn is_positive(x: f64) -> bool {
    x > 0.0
}

pub(crate) fn norm(a: Point) -> f64 {
    dot(a, a).sqrt()
}

pub(crate) fn unit(a: Point) -> Option<Point> {
    let l = norm(a);
    (l.is_finite() && l > 0.0).then(|| scale(a, 1.0 / l))
}

pub(crate) fn lerp(a: Point, b: Point, t: f64) -> Point {
    [
        a[0] + t * (b[0] - a[0]),
        a[1] + t * (b[1] - a[1]),
        a[2] + t * (b[2] - a[2]),
    ]
}

fn det3(a: Point, b: Point, c: Point) -> f64 {
    dot(a, cross(b, c))
}

/// The diagonal of the mesh's bounding box (mm); 0 for an empty mesh.
pub fn mesh_size(mesh: &FeMesh) -> f64 {
    crate::run::bounds_of(&mesh.nodes).map_or(0.0, |(lo, hi)| norm(sub(hi, lo)))
}

// ---------------------------------------------------------------------------------------
// Element shapes

/// The nodes and shape-function values of one element at one point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Location {
    /// The element (index into `tets` for 3D, `tris` for 2D).
    pub element: usize,
    /// False when the point was outside every element by less than
    /// [`BOUNDARY_TOLERANCE`] and was moved to the nearest element's corner shape.
    pub inside: bool,
    nodes: [usize; 10],
    weights: [f64; 10],
    count: usize,
}

impl Location {
    /// Builds the location in element `element` with corners `corners`, mid-edge nodes
    /// `mid` (empty for linear elements) and barycentric coordinates `bary` (3 or 4).
    pub(crate) fn new(
        element: usize,
        inside: bool,
        corners: &[usize],
        mid: &[usize],
        bary: &[f64],
    ) -> Self {
        let mut nodes = [0; 10];
        let mut weights = [0.0; 10];
        let n = corners.len();
        let edges: &[[usize; 2]] = if n == 4 {
            &TET_EDGES
        } else {
            &[[0, 1], [1, 2], [2, 0]]
        };
        let quadratic = mid.len() == edges.len();
        for i in 0..n {
            nodes[i] = corners[i];
            // Linear: N_i = L_i. Quadratic corner: N_i = L_i (2 L_i − 1); mid-edge (i, j):
            // N = 4 L_i L_j (Zienkiewicz, Taylor & Zhu, *The Finite Element Method: Its
            // Basis and Fundamentals*, 7th ed., §6.6 — section to be checked).
            weights[i] = if quadratic {
                bary[i] * (2.0 * bary[i] - 1.0)
            } else {
                bary[i]
            };
        }
        let mut count = n;
        if quadratic {
            for (k, [i, j]) in edges.iter().enumerate() {
                nodes[count] = mid[k];
                weights[count] = 4.0 * bary[*i] * bary[*j];
                count += 1;
            }
        }
        Self {
            element,
            inside,
            nodes,
            weights,
            count,
        }
    }

    /// The (node, shape-function value) pairs; the values sum to 1.
    pub fn weights(&self) -> impl Iterator<Item = (usize, f64)> + '_ {
        self.nodes[..self.count]
            .iter()
            .copied()
            .zip(self.weights[..self.count].iter().copied())
    }

    /// A per-node scalar field read at this point. NaN if the field is shorter than the
    /// mesh's node list.
    pub fn value(&self, field: &[f64]) -> f64 {
        let mut sum = 0.0;
        for (n, w) in self.weights() {
            match field.get(n) {
                Some(v) => sum += w * v,
                None => return f64::NAN,
            }
        }
        sum
    }

    /// A per-node array field (displacement, stress) read at this point. NaN components
    /// if the field is shorter than the mesh's node list.
    pub fn value_of<const N: usize>(&self, field: &[[f64; N]]) -> [f64; N] {
        let mut sum = [0.0; N];
        for (n, w) in self.weights() {
            match field.get(n) {
                Some(v) => {
                    for k in 0..N {
                        sum[k] += w * v[k];
                    }
                }
                None => return [f64::NAN; N],
            }
        }
        sum
    }
}

/// Barycentric coordinates of `p` in the tetrahedron `x`, or `None` if it is flat.
pub(crate) fn tet_bary(x: &[Point; 4], p: Point) -> Option<[f64; 4]> {
    let (a, b, c) = (sub(x[1], x[0]), sub(x[2], x[0]), sub(x[3], x[0]));
    let v = det3(a, b, c);
    if !(v.is_finite() && v.abs() > 0.0) {
        return None;
    }
    let d = sub(p, x[0]);
    let l1 = det3(d, b, c) / v;
    let l2 = det3(a, d, c) / v;
    let l3 = det3(a, b, d) / v;
    Some([1.0 - l1 - l2 - l3, l1, l2, l3])
}

/// Barycentric coordinates of the 2D point `p` in the triangle `x`, or `None` if flat.
pub(crate) fn tri_bary(x: &[[f64; 2]; 3], p: [f64; 2]) -> Option<[f64; 3]> {
    let (a, b) = (
        [x[1][0] - x[0][0], x[1][1] - x[0][1]],
        [x[2][0] - x[0][0], x[2][1] - x[0][1]],
    );
    let area = a[0] * b[1] - a[1] * b[0];
    if !(area.is_finite() && area.abs() > 0.0) {
        return None;
    }
    let d = [p[0] - x[0][0], p[1] - x[0][1]];
    let l1 = (d[0] * b[1] - d[1] * b[0]) / area;
    let l2 = (a[0] * d[1] - a[1] * d[0]) / area;
    Some([1.0 - l1 - l2, l1, l2])
}

/// Negative barycentric coordinates set to 0, the rest scaled to sum to 1: a point of the
/// element close to the given outside point.
fn clamp_bary<const N: usize>(mut l: [f64; N]) -> [f64; N] {
    for v in &mut l {
        *v = v.max(0.0);
    }
    let s: f64 = l.iter().sum();
    if s > 0.0 {
        for v in &mut l {
            *v /= s;
        }
    }
    l
}

// ---------------------------------------------------------------------------------------
// Spatial grid

/// Uniform cells over a bounding box; each cell lists the elements whose padded bounding
/// box touches it (compressed rows).
#[derive(Debug, Clone)]
struct Grid {
    min: Point,
    cell: f64,
    dims: [usize; 3],
    starts: Vec<u32>,
    items: Vec<u32>,
}

impl Grid {
    fn empty() -> Self {
        Self {
            min: [0.0; 3],
            cell: 1.0,
            dims: [0; 3],
            starts: vec![0],
            items: Vec::new(),
        }
    }

    /// `boxes` are the elements' bounding boxes (already padded); `flat` for 2D (local
    /// coordinates with z = 0).
    fn build(boxes: &[(Point, Point)], flat: bool) -> Self {
        let Some((lo, hi)) = boxes.iter().copied().reduce(|(a, b), (c, d)| {
            (
                std::array::from_fn(|k| a[k].min(c[k])),
                std::array::from_fn(|k| b[k].max(d[k])),
            )
        }) else {
            return Self::empty();
        };
        let ext = sub(hi, lo);
        let big = ext[0].max(ext[1]).max(ext[2]);
        if !(big.is_finite() && is_positive(big)) {
            return Self::empty();
        }
        let floor = big * 1e-6;
        let n = boxes.len() as f64;
        // Cells about twice the mean element size: ~8 elements per cell.
        let cell = if flat {
            2.0 * (ext[0].max(floor) * ext[1].max(floor) / n).sqrt()
        } else {
            2.0 * (ext[0].max(floor) * ext[1].max(floor) * ext[2].max(floor) / n).cbrt()
        };
        let cell = cell.max(big / 256.0);
        let dim = |k: usize| {
            if flat && k == 2 {
                1
            } else {
                ((ext[k] / cell).floor() as usize + 1).min(256)
            }
        };
        let dims = [dim(0), dim(1), dim(2)];
        let total = dims[0] * dims[1] * dims[2];
        let mut grid = Self {
            min: lo,
            cell,
            dims,
            starts: vec![0; total + 1],
            items: Vec::new(),
        };
        let range = |g: &Self, b: &(Point, Point)| {
            let a = g.cell_of(b.0);
            let z = g.cell_of(b.1);
            (a, z)
        };
        for b in boxes {
            let (a, z) = range(&grid, b);
            for k in a[2]..=z[2] {
                for j in a[1]..=z[1] {
                    for i in a[0]..=z[0] {
                        let c = grid.index([i, j, k]);
                        grid.starts[c + 1] += 1;
                    }
                }
            }
        }
        for c in 0..total {
            grid.starts[c + 1] += grid.starts[c];
        }
        let mut fill = grid.starts.clone();
        grid.items = vec![0; grid.starts[total] as usize];
        for (e, b) in boxes.iter().enumerate() {
            let (a, z) = range(&grid, b);
            for k in a[2]..=z[2] {
                for j in a[1]..=z[1] {
                    for i in a[0]..=z[0] {
                        let c = grid.index([i, j, k]);
                        grid.items[fill[c] as usize] = e as u32;
                        fill[c] += 1;
                    }
                }
            }
        }
        grid
    }

    fn index(&self, c: [usize; 3]) -> usize {
        (c[2] * self.dims[1] + c[1]) * self.dims[0] + c[0]
    }

    /// The cell holding `p`, clamped into the grid.
    fn cell_of(&self, p: Point) -> [usize; 3] {
        std::array::from_fn(|k| {
            let f = ((p[k] - self.min[k]) / self.cell).floor();
            if f <= 0.0 {
                0
            } else {
                (f as usize).min(self.dims[k].saturating_sub(1))
            }
        })
    }

    /// The elements that may hold `p`; empty when `p` is outside the grid's box.
    fn candidates(&self, p: Point, flat: bool) -> &[u32] {
        if self.dims[0] == 0 {
            return &[];
        }
        for k in 0..if flat { 2 } else { 3 } {
            let f = (p[k] - self.min[k]) / self.cell;
            if !(f >= 0.0 && f <= self.dims[k] as f64) {
                return &[];
            }
        }
        let c = self.index(self.cell_of(p));
        &self.items[self.starts[c] as usize..self.starts[c + 1] as usize]
    }
}

fn padded(lo: Point, hi: Point) -> (Point, Point) {
    let ext = sub(hi, lo);
    let pad = BOUNDARY_TOLERANCE * ext[0].max(ext[1]).max(ext[2]) * 1.5 + 1e-12;
    (
        [lo[0] - pad, lo[1] - pad, lo[2] - pad],
        [hi[0] + pad, hi[1] + pad, hi[2] + pad],
    )
}

// ---------------------------------------------------------------------------------------
// Locator

/// Finds the element that holds a point, fast (a spatial grid built once).
#[derive(Debug, Clone)]
pub struct Locator<'a> {
    mesh: &'a FeMesh,
    dimension: Dimension,
    grid: Grid,
}

impl<'a> Locator<'a> {
    /// Builds the search grid of `mesh`. `dimension` is the study's (it says how a 2D
    /// study takes a point into its plane; see the module notes).
    pub fn new(mesh: &'a FeMesh, dimension: &Dimension) -> Self {
        let node = |i: usize| mesh.nodes.get(i).copied().unwrap_or([f64::NAN; 3]);
        let bbox = |pts: &mut dyn Iterator<Item = Point>| {
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            for p in pts {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            padded(lo, hi)
        };
        let boxes: Vec<(Point, Point)> = match mesh.plane {
            Some(frame) => mesh
                .tris
                .iter()
                .map(|t| {
                    bbox(&mut t.iter().map(|&i| {
                        let [s, u] = frame.to_local(node(i));
                        [s, u, 0.0]
                    }))
                })
                .collect(),
            None => mesh
                .tets
                .iter()
                .map(|t| bbox(&mut t.iter().map(|&i| node(i))))
                .collect(),
        };
        let boxes: Vec<_> = boxes
            .into_iter()
            .map(|(lo, hi)| {
                if lo.iter().chain(&hi).all(|v| v.is_finite()) {
                    (lo, hi)
                } else {
                    // An element with a bad node: an empty box far away.
                    ([f64::MAX; 3], [f64::MAX; 3])
                }
            })
            .collect();
        Self {
            mesh,
            dimension: *dimension,
            grid: Grid::build(&boxes, mesh.is_2d()),
        }
    }

    /// The mesh searched.
    pub fn mesh(&self) -> &'a FeMesh {
        self.mesh
    }

    /// A world point (mm) taken into a 2D study's plane as local (s, t) coordinates, or
    /// `None` if the study is 3D or the point is off a plane-stress plate.
    pub fn to_plane(&self, p: Point) -> Option<[f64; 2]> {
        let frame = self.mesh.plane?;
        plane_coordinates(&frame, &self.dimension, p)
    }

    /// The element holding `p` (mm) and its shape-function values there, or `None` when
    /// the point is outside the part (see the module notes).
    pub fn locate(&self, p: Point) -> Option<Location> {
        if !p.iter().all(|v| v.is_finite()) {
            return None;
        }
        match self.mesh.plane {
            Some(frame) => self.locate_2d(plane_coordinates(&frame, &self.dimension, p)?),
            None => self.locate_3d(p),
        }
    }

    fn locate_3d(&self, p: Point) -> Option<Location> {
        let mesh = self.mesh;
        let mut best: Option<(f64, usize, [f64; 4])> = None;
        for &e in self.grid.candidates(p, false) {
            let e = e as usize;
            let t = mesh.tets.get(e)?;
            let x = [
                *mesh.nodes.get(t[0])?,
                *mesh.nodes.get(t[1])?,
                *mesh.nodes.get(t[2])?,
                *mesh.nodes.get(t[3])?,
            ];
            let Some(l) = tet_bary(&x, p) else { continue };
            let worst = l.iter().copied().fold(f64::INFINITY, f64::min);
            if worst >= -INSIDE_EPS {
                let mid = mesh.mid.get(e).map_or(&[][..], |m| &m[..]);
                return Some(Location::new(e, true, t, mid, &l));
            }
            if best.is_none_or(|(w, ..)| worst > w) {
                best = Some((worst, e, l));
            }
        }
        let (worst, e, l) = best?;
        if worst < -BOUNDARY_TOLERANCE {
            return None;
        }
        let t = mesh.tets.get(e)?;
        let mid = mesh.mid.get(e).map_or(&[][..], |m| &m[..]);
        Some(Location::new(e, false, t, mid, &clamp_bary(l)))
    }

    fn locate_2d(&self, st: [f64; 2]) -> Option<Location> {
        let mesh = self.mesh;
        let frame = mesh.plane?;
        let mut best: Option<(f64, usize, [f64; 3])> = None;
        for &e in self.grid.candidates([st[0], st[1], 0.0], true) {
            let e = e as usize;
            let t = mesh.tris.get(e)?;
            let x = [
                frame.to_local(*mesh.nodes.get(t[0])?),
                frame.to_local(*mesh.nodes.get(t[1])?),
                frame.to_local(*mesh.nodes.get(t[2])?),
            ];
            let Some(l) = tri_bary(&x, st) else { continue };
            let worst = l.iter().copied().fold(f64::INFINITY, f64::min);
            if worst >= -INSIDE_EPS {
                let mid = mesh.tri_mid.get(e).map_or(&[][..], |m| &m[..]);
                return Some(Location::new(e, true, t, mid, &l));
            }
            if best.is_none_or(|(w, ..)| worst > w) {
                best = Some((worst, e, l));
            }
        }
        let (worst, e, l) = best?;
        if worst < -BOUNDARY_TOLERANCE {
            return None;
        }
        let t = mesh.tris.get(e)?;
        let mid = mesh.tri_mid.get(e).map_or(&[][..], |m| &m[..]);
        Some(Location::new(e, false, t, mid, &clamp_bary(l)))
    }
}

/// A world point taken into a 2D study's plane (see the module notes).
fn plane_coordinates(frame: &PlaneFrame, dimension: &Dimension, p: Point) -> Option<[f64; 2]> {
    let d = sub(p, frame.origin);
    match dimension {
        Dimension::Axisymmetric => {
            let a = dot(d, frame.v);
            let r = norm(sub(d, scale(frame.v, a)));
            Some([r, a])
        }
        Dimension::PlaneStress { thickness } => {
            let off = dot(d, frame.normal()).abs();
            // Round-off allowance: 1e-9 of the thickness.
            (off <= 0.5 * thickness * (1.0 + 1e-9)).then(|| frame.to_local(p))
        }
        Dimension::PlaneStrain | Dimension::Solid3d => Some(frame.to_local(p)),
    }
}

// ---------------------------------------------------------------------------------------
// Result fields

/// A per-node result that can be sampled, graphed or searched for hot spots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResultField {
    /// Displacement magnitude (mm).
    Displacement,
    /// Displacement in X (mm).
    DisplacementX,
    /// Displacement in Y (mm).
    DisplacementY,
    /// Displacement in Z (mm).
    DisplacementZ,
    /// Von Mises stress (MPa).
    VonMises,
    /// Normal stress in X, σxx (MPa).
    StressXX,
    /// Normal stress in Y, σyy (MPa).
    StressYY,
    /// Normal stress in Z, σzz (MPa).
    StressZZ,
    /// Shear stress τxy (MPa).
    StressXY,
    /// Shear stress τyz (MPa).
    StressYZ,
    /// Shear stress τzx (MPa).
    StressZX,
    /// Largest principal stress P1 (MPa).
    P1,
    /// Middle principal stress P2 (MPa).
    P2,
    /// Smallest principal stress P3 (MPa).
    P3,
    /// Tresca stress P1 − P3 (MPa).
    Tresca,
    /// Hoop stress σθθ (MPa); axisymmetric studies only.
    Hoop,
    /// Factor of safety, yield strength / von Mises stress (no unit). At a point between
    /// nodes it is the yield strength over the von Mises stress read at that point.
    FactorOfSafety,
    /// Zienkiewicz–Zhu error estimate (%), a guide to where the mesh is too coarse (see
    /// [`crate::error_estimate`]). Per node: the mean of the element values around it.
    ErrorEstimate,
}

impl ResultField {
    /// Every field, in menu order.
    pub const ALL: [Self; 18] = [
        Self::VonMises,
        Self::Displacement,
        Self::DisplacementX,
        Self::DisplacementY,
        Self::DisplacementZ,
        Self::StressXX,
        Self::StressYY,
        Self::StressZZ,
        Self::StressXY,
        Self::StressYZ,
        Self::StressZX,
        Self::P1,
        Self::P2,
        Self::P3,
        Self::Tresca,
        Self::Hoop,
        Self::FactorOfSafety,
        Self::ErrorEstimate,
    ];

    /// The short name used by MCP and the command line ("von_mises", "ux", ...).
    pub fn key(self) -> &'static str {
        match self {
            Self::Displacement => "displacement",
            Self::DisplacementX => "ux",
            Self::DisplacementY => "uy",
            Self::DisplacementZ => "uz",
            Self::VonMises => "von_mises",
            Self::StressXX => "sxx",
            Self::StressYY => "syy",
            Self::StressZZ => "szz",
            Self::StressXY => "sxy",
            Self::StressYZ => "syz",
            Self::StressZX => "szx",
            Self::P1 => "p1",
            Self::P2 => "p2",
            Self::P3 => "p3",
            Self::Tresca => "tresca",
            Self::Hoop => "hoop",
            Self::FactorOfSafety => "factor_of_safety",
            Self::ErrorEstimate => "error_estimate",
        }
    }

    /// The field with this [`ResultField::key`], if any.
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.key() == key)
    }

    /// Plain-English name, e.g. "Displacement in X (UX)".
    pub fn label(self) -> &'static str {
        match self {
            Self::Displacement => "Displacement",
            Self::DisplacementX => "Displacement in X (UX)",
            Self::DisplacementY => "Displacement in Y (UY)",
            Self::DisplacementZ => "Displacement in Z (UZ)",
            Self::VonMises => "Von Mises stress",
            Self::StressXX => "Normal stress in X (SXX)",
            Self::StressYY => "Normal stress in Y (SYY)",
            Self::StressZZ => "Normal stress in Z (SZZ)",
            Self::StressXY => "Shear stress XY (SXY)",
            Self::StressYZ => "Shear stress YZ (SYZ)",
            Self::StressZX => "Shear stress ZX (SZX)",
            Self::P1 => "Largest principal stress (P1)",
            Self::P2 => "Middle principal stress (P2)",
            Self::P3 => "Smallest principal stress (P3)",
            Self::Tresca => "Tresca stress (P1 \u{2212} P3)",
            Self::Hoop => "Hoop stress",
            Self::FactorOfSafety => "Factor of safety",
            Self::ErrorEstimate => "Error estimate (%)",
        }
    }

    /// The kind of number, for unit conversion; `None` for the factor of safety (no unit)
    /// and the error estimate (a percentage).
    pub fn quantity(self) -> Option<Quantity> {
        match self {
            Self::Displacement
            | Self::DisplacementX
            | Self::DisplacementY
            | Self::DisplacementZ => Some(Quantity::Length),
            Self::FactorOfSafety | Self::ErrorEstimate => None,
            _ => Some(Quantity::Stress),
        }
    }

    /// The field's value at every node, or the plain-English reason it is not available.
    /// The factor of safety is `f64::INFINITY` where there is no stress.
    pub fn values(self, r: &RunResults) -> Result<Vec<f64>, String> {
        let comp = |k: usize| r.stress.iter().map(|s| s[k]).collect();
        let disp = |k: usize| r.displacement.iter().map(|u| u[k]).collect();
        let principal = |k: usize| r.principal_stresses().iter().map(|p| p[k]).collect();
        Ok(match self {
            Self::Displacement => r.displacement_magnitude(),
            Self::DisplacementX => disp(0),
            Self::DisplacementY => disp(1),
            Self::DisplacementZ => disp(2),
            Self::VonMises => r.von_mises.clone(),
            Self::StressXX => comp(0),
            Self::StressYY => comp(1),
            Self::StressZZ => comp(2),
            Self::StressXY => comp(3),
            Self::StressYZ => comp(4),
            Self::StressZX => comp(5),
            Self::P1 => principal(0),
            Self::P2 => principal(1),
            Self::P3 => principal(2),
            Self::Tresca => r.tresca(),
            Self::Hoop => r.hoop_stress().ok_or_else(|| {
                "Hoop stress is only available for axisymmetric studies.".to_string()
            })?,
            Self::FactorOfSafety => r.factor_of_safety().ok_or_else(|| {
                "The factor of safety needs a yield strength, and the material has none."
                    .to_string()
            })?,
            Self::ErrorEstimate => r
                .error_estimate
                .as_ref()
                .map(|e| e.nodal_percent(&r.mesh))
                .ok_or_else(|| {
                    "The error estimate is not available for these results. Run the study \
                     again."
                        .to_string()
                })?,
        })
    }
}

/// A result read at one point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointValue {
    /// The value (the field's units).
    pub value: f64,
    /// True when the point is inside an element. False when it is just outside the part
    /// (within [`BOUNDARY_TOLERANCE`], e.g. on a curved face) and the value is taken from
    /// the nearest element: callers show this, never hide it.
    pub inside: bool,
}

/// Reads one result field at points inside a mesh (build once, sample many points).
#[derive(Debug, Clone)]
pub struct FieldSampler<'a> {
    locator: Locator<'a>,
    values: Vec<f64>,
    /// The yield strength, for the factor of safety (values are then von Mises); 1 when the
    /// parts have different ones (values are then von Mises / the part's own yield strength).
    yield_strength: Option<f64>,
}

impl<'a> FieldSampler<'a> {
    /// A sampler of `field` in `results`, or the reason the field is not available.
    pub fn new(results: &'a RunResults, field: ResultField) -> Result<Self, String> {
        let mesh = &results.mesh;
        if mesh.tets.is_empty() && !mesh.is_2d() && mesh.has_shells_or_beams() {
            return Err(
                "Values at points and along lines do not work for shells and beams yet. Look at \
                 the values at the nodes of the mesh."
                    .into(),
            );
        }
        let (values, yield_strength) = match field {
            ResultField::FactorOfSafety => {
                // Checks the strength is there (and gives the plain-English reason).
                let nodes = field.values(results)?;
                match results.yield_strength {
                    Some(sy) => (results.von_mises.clone(), Some(sy)),
                    // Parts with different strengths: the share of its own that each node has
                    // used, 1/n, which goes with the stress in the same way.
                    None => (nodes.iter().map(|n| 1.0 / n).collect(), Some(1.0)),
                }
            }
            _ => (field.values(results)?, None),
        };
        Ok(Self {
            locator: Locator::new(&results.mesh, &results.dimension),
            values,
            yield_strength,
        })
    }

    /// The field's value at `p` (mm), or `None` if the point is outside the part (more
    /// than [`BOUNDARY_TOLERANCE`] outside every element). A point just outside (within
    /// that allowance) gets the nearest element's value with `inside = false`.
    pub fn at(&self, p: Point) -> Option<PointValue> {
        let loc = self.locator.locate(p)?;
        let v = loc.value(&self.values);
        Some(PointValue {
            value: match self.yield_strength {
                Some(sy) if v > 0.0 => sy / v,
                Some(_) => f64::INFINITY,
                None => v,
            },
            inside: loc.inside,
        })
    }

    /// The locator used.
    pub fn locator(&self) -> &Locator<'a> {
        &self.locator
    }
}

/// `field` read at each of `points` (mm); `None` for points outside the part, and
/// `inside = false` for points just outside that read the nearest element.
pub fn sample_points(
    results: &RunResults,
    field: ResultField,
    points: &[Point],
) -> Result<Vec<Option<PointValue>>, String> {
    if points.len() > MAX_POINTS {
        return Err(format!("Ask for at most {MAX_POINTS} points at a time."));
    }
    let sampler = FieldSampler::new(results, field)?;
    Ok(points.iter().map(|&p| sampler.at(p)).collect())
}

// ---------------------------------------------------------------------------------------
// Paths

/// Where a path runs.
#[derive(Debug, Clone, PartialEq)]
pub enum PathSpec {
    /// A straight line from `a` to `b` (mm) with `count` evenly spaced points, both ends
    /// included.
    Line {
        /// Start (mm).
        a: Point,
        /// End (mm).
        b: Point,
        /// Number of points (at least 2).
        count: usize,
    },
    /// A chain of straight pieces through `points` (mm), with `count` points evenly
    /// spaced along its length, both ends included (for example the points of a chain of
    /// edges from [`edge_chain`]).
    Polyline {
        /// Corners of the chain (at least 2).
        points: Vec<Point>,
        /// Number of points (at least 2).
        count: usize,
    },
}

/// One point of a path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathSample {
    /// Distance along the path from its start (mm).
    pub distance: f64,
    /// The point (mm).
    pub point: Point,
    /// The value there; `None` where the path is outside the part (a gap, not a zero);
    /// `inside = false` where it is just outside and reads the nearest element.
    pub value: Option<PointValue>,
}

impl PathSpec {
    /// The path's points and their distances from the start (mm).
    pub fn points(&self) -> Result<Vec<(f64, Point)>, String> {
        let (corners, count) = match self {
            Self::Line { a, b, count } => (vec![*a, *b], *count),
            Self::Polyline { points, count } => (points.clone(), *count),
        };
        if count < 2 {
            return Err("A path needs at least 2 points.".into());
        }
        if count > MAX_POINTS {
            return Err(format!("A path can have at most {MAX_POINTS} points."));
        }
        if corners.len() < 2 {
            return Err("A path needs a start and an end.".into());
        }
        if !corners.iter().flatten().all(|v| v.is_finite()) {
            return Err("A path point is not a finite number.".into());
        }
        let mut cumulative = vec![0.0];
        for w in corners.windows(2) {
            let last = cumulative.last().copied().unwrap_or(0.0);
            cumulative.push(last + norm(sub(w[1], w[0])));
        }
        let length = cumulative.last().copied().unwrap_or(0.0);
        if !is_positive(length) {
            return Err("The path has no length: its start and end are the same point.".into());
        }
        let mut out = Vec::with_capacity(count);
        let mut seg = 0;
        for k in 0..count {
            let s = length * k as f64 / (count - 1) as f64;
            while seg + 2 < cumulative.len() && cumulative[seg + 1] < s {
                seg += 1;
            }
            let piece = cumulative[seg + 1] - cumulative[seg];
            let t = if piece > 0.0 {
                ((s - cumulative[seg]) / piece).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let p = if k + 1 == count {
                corners[corners.len() - 1]
            } else {
                lerp(corners[seg], corners[seg + 1], t)
            };
            out.push((s, p));
        }
        Ok(out)
    }
}

/// `field` along `path`: distance and value at each point; points outside the part have
/// no value (gaps).
pub fn sample_path(
    results: &RunResults,
    field: ResultField,
    path: &PathSpec,
) -> Result<Vec<PathSample>, String> {
    let points = path.points()?;
    let sampler = FieldSampler::new(results, field)?;
    Ok(points
        .into_iter()
        .map(|(distance, point)| PathSample {
            distance,
            point,
            value: sampler.at(point),
        })
        .collect())
}

/// The corner points (mm) of a chain of edges of a 2D mesh, in order along the chain
/// (an open chain starts at the end with the smaller node number; a closed one at its
/// smallest node and comes back to it). Refused when an edge has no segments or the edges
/// do not make one unbranched chain.
pub fn edge_chain(mesh: &FeMesh, edges: &[EdgeId]) -> Result<Vec<Point>, String> {
    use std::collections::BTreeMap;
    if edges.is_empty() {
        return Err("Pick at least one edge for the path.".into());
    }
    let mut segs: Vec<[usize; 2]> = Vec::new();
    for e in edges {
        let s = mesh
            .edge_segs
            .get(e)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("Edge {} is not part of this mesh.", e.0))?;
        segs.extend(s.iter().copied());
    }
    segs.sort_unstable_by_key(|s| (s[0].min(s[1]), s[0].max(s[1])));
    segs.dedup_by_key(|s| (s[0].min(s[1]), s[0].max(s[1])));
    let mut adjacent: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for s in &segs {
        adjacent.entry(s[0]).or_default().push(s[1]);
        adjacent.entry(s[1]).or_default().push(s[0]);
    }
    let not_a_chain = || "The edges do not make one chain: pick edges that join end to end.";
    if adjacent.values().any(|n| n.len() > 2) {
        return Err(not_a_chain().into());
    }
    let ends: Vec<usize> = adjacent
        .iter()
        .filter(|(_, n)| n.len() == 1)
        .map(|(k, _)| *k)
        .collect();
    let start = match ends.as_slice() {
        [] => adjacent.keys().next().copied(),
        [a, _] => Some(*a),
        _ => None,
    }
    .ok_or_else(not_a_chain)?;
    let mut order = vec![start];
    let mut prev = usize::MAX;
    let mut at = start;
    while order.len() <= segs.len() {
        let next = adjacent
            .get(&at)
            .and_then(|n| n.iter().copied().find(|&m| m != prev));
        let Some(next) = next else { break };
        order.push(next);
        prev = at;
        at = next;
        if at == start {
            break;
        }
    }
    if order.len() != segs.len() + 1 {
        return Err(not_a_chain().into());
    }
    order
        .iter()
        .map(|&i| {
            mesh.nodes
                .get(i)
                .copied()
                .ok_or_else(|| not_a_chain().to_string())
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod test_meshes {
    //! Meshes built in code for the results tests (no Gmsh).
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::ids::FaceId;
    use crate::run::tet_volume;
    use std::collections::{BTreeMap, HashMap};

    /// A small deterministic pseudo-random number in [-1, 1) (LCG).
    pub fn rnd(state: &mut u64) -> f64 {
        *state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((*state >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
    }

    /// A box [0,lx]x[0,ly]x[0,lz] of nx*ny*nz cells, 6 tetrahedra each (Kuhn split).
    /// Faces: 1 x=0, 2 x=L, 3 y=0, 4 y=W, 5 z=0, 6 z=H. `distort` moves interior nodes.
    pub fn box_mesh(size: [f64; 3], cells: [usize; 3], quadratic: bool, distort: f64) -> FeMesh {
        let [nx, ny, nz] = cells;
        let idx = |i: usize, j: usize, k: usize| (k * (ny + 1) + j) * (nx + 1) + i;
        let h: [f64; 3] = std::array::from_fn(|d| size[d] / cells[d] as f64);
        let mut nodes = Vec::new();
        let mut seed = 12345u64;
        for k in 0..=nz {
            for j in 0..=ny {
                for i in 0..=nx {
                    let mut p = [i as f64 * h[0], j as f64 * h[1], k as f64 * h[2]];
                    let interior = i > 0 && i < nx && j > 0 && j < ny && k > 0 && k < nz;
                    if interior && distort > 0.0 {
                        for d in 0..3 {
                            p[d] += distort * h[d] * rnd(&mut seed);
                        }
                    }
                    nodes.push(p);
                }
            }
        }
        let perms = [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ];
        let mut tets = Vec::new();
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    for perm in perms {
                        let mut c = [i, j, k];
                        let mut t = [idx(c[0], c[1], c[2]), 0, 0, 0];
                        for (s, &axis) in perm.iter().enumerate() {
                            c[axis] += 1;
                            t[s + 1] = idx(c[0], c[1], c[2]);
                        }
                        if tet_volume(&nodes, &t) < 0.0 {
                            t.swap(0, 1);
                        }
                        tets.push(t);
                    }
                }
            }
        }
        let mut count: HashMap<[usize; 3], (u32, [usize; 3])> = HashMap::new();
        let mut order = Vec::new();
        for t in &tets {
            for opp in 0..4 {
                let mut tri: Vec<usize> = (0..4).filter(|&v| v != opp).map(|v| t[v]).collect();
                let n = cross(
                    sub(nodes[tri[1]], nodes[tri[0]]),
                    sub(nodes[tri[2]], nodes[tri[0]]),
                );
                if dot(n, sub(nodes[tri[0]], nodes[t[opp]])) < 0.0 {
                    tri.swap(1, 2);
                }
                let tri = [tri[0], tri[1], tri[2]];
                let mut key = tri;
                key.sort_unstable();
                let e = count.entry(key).or_insert((0, tri));
                e.0 += 1;
                if e.0 == 1 {
                    order.push(key);
                }
            }
        }
        let mut face_tris: BTreeMap<FaceId, Vec<[usize; 3]>> = BTreeMap::new();
        for key in order {
            let (n, tri) = count[&key];
            if n != 1 {
                continue;
            }
            let tol = 1e-9 * size[0].max(size[1]).max(size[2]);
            let on = |a: usize, v: f64| tri.iter().all(|&i| (nodes[i][a] - v).abs() < tol);
            let id = [
                on(0, 0.0),
                on(0, size[0]),
                on(1, 0.0),
                on(1, size[1]),
                on(2, 0.0),
                on(2, size[2]),
            ]
            .iter()
            .position(|&b| b)
            .unwrap() as u32
                + 1;
            face_tris.entry(FaceId(id)).or_default().push(tri);
        }
        let mut mid = Vec::new();
        if quadratic {
            let mut map: HashMap<(usize, usize), usize> = HashMap::new();
            for t in &tets {
                let mut m = [0; 6];
                for (e, [a, b]) in TET_EDGES.iter().enumerate() {
                    let key = (t[*a].min(t[*b]), t[*a].max(t[*b]));
                    m[e] = *map.entry(key).or_insert_with(|| {
                        let p = lerp(nodes[key.0], nodes[key.1], 0.5);
                        nodes.push(p);
                        nodes.len() - 1
                    });
                }
                mid.push(m);
            }
        }
        let mesh = FeMesh {
            nodes,
            tets,
            mid,
            face_tris,
            ..Default::default()
        };
        mesh.validate().unwrap();
        mesh
    }

    /// A 2D rectangle [0,lx]x[0,ly] in the plane `frame` (local s along u, t along v), of
    /// nx*ny cells, 2 triangles each. Edges: 1 s=0, 2 s=L, 3 t=0, 4 t=H.
    pub fn rect_mesh(
        frame: PlaneFrame,
        size: [f64; 2],
        cells: [usize; 2],
        quadratic: bool,
        distort: f64,
    ) -> FeMesh {
        let [nx, ny] = cells;
        let idx = |i: usize, j: usize| j * (nx + 1) + i;
        let h = [size[0] / nx as f64, size[1] / ny as f64];
        let mut local = Vec::new();
        let mut seed = 777u64;
        for j in 0..=ny {
            for i in 0..=nx {
                let mut p = [i as f64 * h[0], j as f64 * h[1]];
                if i > 0 && i < nx && j > 0 && j < ny && distort > 0.0 {
                    p[0] += distort * h[0] * rnd(&mut seed);
                    p[1] += distort * h[1] * rnd(&mut seed);
                }
                local.push(p);
            }
        }
        let mut tris = Vec::new();
        for j in 0..ny {
            for i in 0..nx {
                let (a, b, c, d) = (idx(i, j), idx(i + 1, j), idx(i + 1, j + 1), idx(i, j + 1));
                tris.push([a, b, c]);
                tris.push([a, c, d]);
            }
        }
        let mut nodes: Vec<Point> = local.iter().map(|&p| frame.to_world(p)).collect();
        let mut edge_segs: BTreeMap<EdgeId, Vec<[usize; 2]>> = BTreeMap::new();
        for j in 0..ny {
            edge_segs
                .entry(EdgeId(1))
                .or_default()
                .push([idx(0, j + 1), idx(0, j)]);
            edge_segs
                .entry(EdgeId(2))
                .or_default()
                .push([idx(nx, j), idx(nx, j + 1)]);
        }
        for i in 0..nx {
            edge_segs
                .entry(EdgeId(3))
                .or_default()
                .push([idx(i, 0), idx(i + 1, 0)]);
            edge_segs
                .entry(EdgeId(4))
                .or_default()
                .push([idx(i + 1, ny), idx(i, ny)]);
        }
        let mut tri_mid = Vec::new();
        if quadratic {
            let mut map: HashMap<(usize, usize), usize> = HashMap::new();
            for t in &tris {
                let mut m = [0; 3];
                for (k, (a, b)) in [(0, 1), (1, 2), (2, 0)].into_iter().enumerate() {
                    let key = (t[a].min(t[b]), t[a].max(t[b]));
                    m[k] = *map.entry(key).or_insert_with(|| {
                        nodes.push(lerp(nodes[key.0], nodes[key.1], 0.5));
                        nodes.len() - 1
                    });
                }
                tri_mid.push(m);
            }
        }
        let mesh = FeMesh {
            nodes,
            tris,
            tri_mid,
            edge_segs,
            plane: Some(frame),
            ..Default::default()
        };
        mesh.validate().unwrap();
        mesh
    }

    /// A tilted plane frame (u, v orthonormal, not along world axes).
    pub fn tilted_frame() -> PlaneFrame {
        let u = unit([1.0, 0.3, 0.2]).unwrap();
        let w = unit(cross(u, [0.1, 0.2, 1.0])).unwrap();
        let v = cross(w, u);
        PlaneFrame {
            origin: [5.0, -3.0, 2.0],
            u,
            v: unit(v).unwrap(),
        }
    }

    /// Results with the given per-node stress (displacement zero) on `mesh`.
    pub fn results_with(mesh: FeMesh, dimension: Dimension, stress: Vec<[f64; 6]>) -> RunResults {
        use crate::run::{SolveChecks, von_mises};
        let n = mesh.nodes.len();
        RunResults {
            error_estimate: None,
            adaptive: None,
            assembly: None,
            thin: None,
            strain: Vec::new(),
            reactions: Vec::new(),
            study: crate::ids::StudyId(1),
            dimension,
            inputs_hash: String::new(),
            von_mises: stress.iter().map(von_mises).collect(),
            stress,
            mesh: std::sync::Arc::new(mesh),
            displacement: vec![[0.0; 3]; n],
            yield_strength: Some(250.0),
            ultimate_strength: None,
            compressive_strength: None,
            reaction_total: [0.0; 3],
            applied_total: [0.0; 3],
            checks: SolveChecks::default(),
            mesh_seconds: 0.0,
            solve_seconds: 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::test_meshes::*;
    use super::*;

    /// A linear field f(x) = c0 + g·x.
    fn linear(p: Point) -> f64 {
        3.0 + 1.5 * p[0] - 2.25 * p[1] + 0.75 * p[2]
    }

    /// Shape functions reproduce a linear field exactly (Tet4 by construction; Tet10
    /// because its mid-edge nodes sit at edge middles and the quadratic basis contains
    /// the linear one), so a linear nodal field read anywhere inside equals the field at
    /// that point to round-off. Points are random inside a distorted mesh.
    #[test]
    fn linear_field_is_exact_inside_tet4_and_tet10() {
        for quadratic in [false, true] {
            let mesh = box_mesh([10.0, 4.0, 3.0], [5, 3, 2], quadratic, 0.25);
            let field: Vec<f64> = mesh.nodes.iter().map(|&p| linear(p)).collect();
            let loc = Locator::new(&mesh, &Dimension::Solid3d);
            let mut seed = 99u64;
            let mut worst = 0.0_f64;
            for _ in 0..2000 {
                let p = [
                    5.0 + 5.0 * rnd(&mut seed),
                    2.0 + 2.0 * rnd(&mut seed),
                    1.5 + 1.5 * rnd(&mut seed),
                ];
                let l = loc.locate(p).expect("inside point found");
                assert!(l.inside);
                worst = worst.max((l.value(&field) - linear(p)).abs());
            }
            println!("{}: worst error {worst:e}", mesh.element_name());
            assert!(worst < 1e-11, "{} error {worst:e}", mesh.element_name());
        }
    }

    #[test]
    fn linear_field_is_exact_inside_tri3_and_tri6_in_a_tilted_plane() {
        let frame = tilted_frame();
        for quadratic in [false, true] {
            let mesh = rect_mesh(frame, [8.0, 5.0], [6, 4], quadratic, 0.2);
            let field: Vec<f64> = mesh.nodes.iter().map(|&p| linear(p)).collect();
            let loc = Locator::new(&mesh, &Dimension::PlaneStrain);
            let mut seed = 5u64;
            let mut worst = 0.0_f64;
            for _ in 0..1000 {
                let st = [4.0 + 4.0 * rnd(&mut seed), 2.5 + 2.5 * rnd(&mut seed)];
                let p = frame.to_world(st);
                let l = loc.locate(p).expect("inside");
                worst = worst.max((l.value(&field) - linear(p)).abs());
            }
            assert!(worst < 1e-11, "{} error {worst:e}", mesh.element_name());
        }
    }

    #[test]
    fn points_outside_are_none_and_near_faces_are_inside() {
        let mesh = box_mesh([10.0, 4.0, 3.0], [5, 2, 2], true, 0.0);
        let loc = Locator::new(&mesh, &Dimension::Solid3d);
        assert!(loc.locate([-1.0, 2.0, 1.0]).is_none());
        assert!(loc.locate([5.0, 2.0, 30.0]).is_none());
        assert!(loc.locate([f64::NAN, 2.0, 1.0]).is_none());
        // On the boundary: found, inside.
        let l = loc.locate([10.0, 2.0, 1.5]).unwrap();
        assert!(l.inside);
        // Slightly outside (1 % of a 2 mm cell): accepted, marked not inside.
        let l = loc.locate([10.02, 2.0, 1.5]).unwrap();
        assert!(!l.inside);
        // Further out than 5 % of the element height: outside.
        assert!(loc.locate([10.5, 2.0, 1.5]).is_none());
    }

    #[test]
    fn plane_stress_refuses_points_off_the_plate_and_axisymmetric_uses_the_radius() {
        let frame = PlaneFrame {
            origin: [0.0; 3],
            u: [1.0, 0.0, 0.0],
            v: [0.0, 0.0, 1.0],
        };
        let mesh = rect_mesh(frame, [10.0, 20.0], [4, 4], false, 0.0);
        let field: Vec<f64> = mesh.nodes.iter().map(|p| p[0]).collect();
        let ps = Locator::new(&mesh, &Dimension::PlaneStress { thickness: 2.0 });
        assert!(ps.locate([5.0, 0.9, 5.0]).is_some());
        assert!(ps.locate([5.0, 1.1, 5.0]).is_none());
        let ax = Locator::new(&mesh, &Dimension::Axisymmetric);
        // A point at radius 5 around the Z axis, on the Y side.
        let l = ax.locate([0.0, 5.0, 7.0]).unwrap();
        assert!((l.value(&field) - 5.0).abs() < 1e-12);
    }

    #[test]
    fn line_path_has_gaps_outside_the_part() {
        let mesh = box_mesh([10.0, 4.0, 3.0], [5, 2, 2], false, 0.0);
        let field = mesh.nodes.iter().map(|&p| linear(p)).collect::<Vec<_>>();
        let stress = field
            .iter()
            .map(|&f| [f, 0.0, 0.0, 0.0, 0.0, 0.0])
            .collect();
        let r = results_with(mesh, Dimension::Solid3d, stress);
        let path = PathSpec::Line {
            a: [-5.0, 2.0, 1.5],
            b: [15.0, 2.0, 1.5],
            count: 21,
        };
        let s = sample_path(&r, ResultField::StressXX, &path).unwrap();
        assert_eq!(s.len(), 21);
        for p in &s {
            assert!((p.distance - (p.point[0] + 5.0)).abs() < 1e-12);
            let inside = (0.0..=10.0).contains(&p.point[0]);
            match p.value {
                Some(v) => {
                    assert!(inside, "value outside at x = {}", p.point[0]);
                    assert!(v.inside);
                    assert!((v.value - linear(p.point)).abs() < 1e-10);
                }
                None => assert!(!inside, "gap inside at x = {}", p.point[0]),
            }
        }
    }

    #[test]
    fn polyline_points_are_evenly_spaced() {
        let path = PathSpec::Polyline {
            points: vec![[0.0; 3], [3.0, 0.0, 0.0], [3.0, 4.0, 0.0]],
            count: 8,
        };
        let pts = path.points().unwrap();
        assert_eq!(pts.len(), 8);
        for (k, (d, p)) in pts.iter().enumerate() {
            assert!((d - k as f64).abs() < 1e-12);
            let want = if k <= 3 {
                [k as f64, 0.0, 0.0]
            } else {
                [3.0, k as f64 - 3.0, 0.0]
            };
            assert!(norm(sub(*p, want)) < 1e-12, "{k}: {p:?}");
        }
        assert!(
            PathSpec::Line {
                a: [1.0; 3],
                b: [1.0; 3],
                count: 3
            }
            .points()
            .is_err()
        );
        assert!(
            PathSpec::Line {
                a: [0.0; 3],
                b: [1.0; 3],
                count: 1
            }
            .points()
            .is_err()
        );
    }

    #[test]
    fn edge_chain_orders_2d_edges() {
        let frame = PlaneFrame {
            origin: [0.0; 3],
            u: [1.0, 0.0, 0.0],
            v: [0.0, 1.0, 0.0],
        };
        let mesh = rect_mesh(frame, [4.0, 2.0], [4, 2], false, 0.0);
        // Bottom (3) then right side (2): from (0,0) to (4,0) to (4,2).
        let pts = edge_chain(&mesh, &[EdgeId(2), EdgeId(3)]).unwrap();
        assert_eq!(pts.len(), 7);
        assert_eq!(pts[0], [0.0, 0.0, 0.0]);
        assert_eq!(pts[4], [4.0, 0.0, 0.0]);
        assert_eq!(pts[6], [4.0, 2.0, 0.0]);
        // Left and right sides do not join.
        assert!(edge_chain(&mesh, &[EdgeId(1), EdgeId(2)]).is_err());
        assert!(edge_chain(&mesh, &[EdgeId(9)]).is_err());
        // All four: closed loop back to the start.
        let all = edge_chain(&mesh, &[EdgeId(1), EdgeId(2), EdgeId(3), EdgeId(4)]).unwrap();
        assert_eq!(all.len(), 13);
        assert_eq!(all.first(), all.last());
    }

    #[test]
    fn fields_have_keys_labels_and_plain_reasons() {
        for f in ResultField::ALL {
            assert_eq!(ResultField::from_key(f.key()), Some(f));
        }
        assert_eq!(ResultField::DisplacementX.label(), "Displacement in X (UX)");
        let mesh = box_mesh([2.0, 2.0, 2.0], [1, 1, 1], false, 0.0);
        let n = mesh.nodes.len();
        let mut r = results_with(
            mesh,
            Dimension::Solid3d,
            vec![[100.0, 0.0, 0.0, 0.0, 0.0, 0.0]; n],
        );
        assert!(
            ResultField::Hoop
                .values(&r)
                .unwrap_err()
                .contains("axisymmetric")
        );
        let fos = sample_points(&r, ResultField::FactorOfSafety, &[[1.0; 3]]).unwrap();
        assert!((fos[0].unwrap().value - 2.5).abs() < 1e-12);
        // Two parts with different yield strengths: the results have none for all, each has its own.
        let mut two = r.clone();
        let part = |id: u32, sy: f64, nodes| crate::assembly_results::PartResult {
            part: crate::ids::PartId(id.into()),
            name: String::new(),
            material: String::new(),
            strengths: crate::stress::Strengths {
                yield_strength: Some(sy),
                ..Default::default()
            },
            mass: 0.0,
            volume: 0.0,
            nodes,
            elements: 0..0,
            highest_stress: None,
            highest_stress_elsewhere: None,
            lowest_factor_of_safety: None,
            lowest_factor_of_safety_elsewhere: None,
            largest_displacement: None,
            error_percent: None,
        };
        two.yield_strength = None;
        two.assembly = Some(Box::new(crate::assembly_results::AssemblyResults {
            parts: vec![part(1, 400.0, 0..n), part(2, 300.0, n..n)],
            ..Default::default()
        }));
        let fos = sample_points(&two, ResultField::FactorOfSafety, &[[1.0; 3]]).unwrap();
        assert!((fos[0].unwrap().value - 4.0).abs() < 1e-12);
        // Just outside a face: the nearest element's value, marked not inside.
        let near = sample_points(
            &r,
            ResultField::StressXX,
            &[[2.01, 1.0, 1.0], [1.0; 3], [3.0, 1.0, 1.0]],
        )
        .unwrap();
        assert_eq!(near[0].map(|v| v.inside), Some(false));
        assert_eq!(near[1].map(|v| v.inside), Some(true));
        assert!(near[2].is_none());
        r.yield_strength = None;
        assert!(ResultField::FactorOfSafety.values(&r).is_err());
    }

    /// Two separate boxes of one part each, 100 MPa in both, yield strengths 400 and 300 MPa:
    /// the factor of safety is 4 in the first and 3 in the second, at points and on a path,
    /// and infinite without stress. The results have no yield strength for the whole model.
    #[test]
    fn factor_of_safety_uses_the_strength_of_each_part() {
        use crate::assembly_results::{AssemblyResults, PartResult};
        use crate::ids::PartId;
        use crate::stress::{FosCriterion, Strengths};
        for quadratic in [false, true] {
            let mut mesh = box_mesh([2.0, 2.0, 2.0], [1, 1, 1], quadratic, 0.0);
            let (n, e) = (mesh.nodes.len(), mesh.tets.len());
            let second: Vec<_> = mesh
                .nodes
                .iter()
                .map(|p| [p[0] + 5.0, p[1], p[2]])
                .collect();
            mesh.nodes.extend(second);
            let tets: Vec<_> = mesh.tets.iter().map(|t| t.map(|i| i + n)).collect();
            mesh.tets.extend(tets);
            let mid: Vec<_> = mesh.mid.iter().map(|t| t.map(|i| i + n)).collect();
            mesh.mid.extend(mid);
            let part = |id: u32, sy: Option<f64>, nodes, elements| PartResult {
                part: PartId(id.into()),
                name: String::new(),
                material: String::new(),
                strengths: Strengths {
                    yield_strength: sy,
                    ..Default::default()
                },
                mass: 0.0,
                volume: 0.0,
                nodes,
                elements,
                highest_stress: None,
                highest_stress_elsewhere: None,
                lowest_factor_of_safety: None,
                lowest_factor_of_safety_elsewhere: None,
                largest_displacement: None,
                error_percent: None,
            };
            let pulled = vec![[100.0, 0.0, 0.0, 0.0, 0.0, 0.0]; 2 * n];
            let mut r = results_with(mesh, Dimension::Solid3d, pulled);
            r.yield_strength = None;
            let parts = |second| {
                Some(Box::new(AssemblyResults {
                    parts: vec![
                        part(1, Some(400.0), 0..n, 0..e),
                        part(2, second, n..2 * n, e..2 * e),
                    ],
                    ..Default::default()
                }))
            };
            r.assembly = parts(Some(300.0));
            let fos = ResultField::FactorOfSafety;
            let at = [[1.1, 0.9, 1.2], [6.1, 0.9, 1.2]];
            let got = sample_points(&r, fos, &at).unwrap();
            for (v, want) in got.iter().zip([4.0, 3.0]) {
                assert!(
                    (v.unwrap().value - want).abs() < 1e-12,
                    "{v:?} is not {want}"
                );
            }
            let line = PathSpec::Line {
                a: [0.5, 0.9, 1.2],
                b: [6.5, 0.9, 1.2],
                count: 13,
            };
            let on_path = sample_path(&r, fos, &line).unwrap();
            for q in &on_path {
                let want = match q.point[0] {
                    x if x < 2.0 - 1e-9 => Some(4.0),
                    x if x > 5.0 + 1e-9 => Some(3.0),
                    _ => continue, // on a face, or in the gap between the parts
                };
                let got = q.value.map(|v| (v.value * 1e9).round() / 1e9);
                assert_eq!(got, want, "at {:?}", q.point);
            }
            let nodes = r.factor_of_safety().unwrap();
            assert!((nodes[0] - 4.0).abs() < 1e-12 && (nodes[n] - 3.0).abs() < 1e-12);
            r.check_strengths(FosCriterion::VonMises).unwrap();
            assert!(r.check_strengths(FosCriterion::MohrCoulomb).is_err());
            r.von_mises.fill(0.0);
            let free = sample_points(&r, fos, &at).unwrap();
            assert!(free.iter().all(|v| v.unwrap().value == f64::INFINITY));
            // One part without a yield strength: refused, as the plot at the nodes is.
            r.assembly = parts(None);
            assert!(r.check_strengths(FosCriterion::VonMises).is_err());
            assert!(sample_points(&r, fos, &at).is_err());
        }
    }
}
