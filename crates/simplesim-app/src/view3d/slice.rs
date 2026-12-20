//! Section view geometry: the cutting plane and the slicing of the finite element mesh
//! that fills the cut face with result colours.
//!
//! Pure functions, no graphics. The plane is normal to the X, Y or Z axis (Z is up); all
//! lengths are mm. Slicing a tetrahedron with a plane is the standard "marching
//! tetrahedra" case analysis (for example Bourke, "Polygonising a scalar field", 1994):
//! the plane meets a tetrahedron in nothing, a triangle (one corner alone on its side) or
//! a quadrilateral (two corners on each side). Values are interpolated linearly along the
//! cut edges, which is exact for a field that is linear inside the element.
//!
//! A quadratic tetrahedron (Tet10) is cut as the eight linear tetrahedra that its six
//! mid-edge nodes make (four at the corners and four in the middle), so the values at the
//! mid-edge nodes are used too.

use glam::Vec3;
use simplesim_core::run::TET_EDGES;

/// A coordinate axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Axis {
    /// The X axis.
    X,
    /// The Y axis.
    Y,
    /// The Z axis (up).
    Z,
}

impl Axis {
    /// All three axes in order.
    pub const ALL: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];

    /// 0, 1 or 2.
    pub fn index(self) -> usize {
        match self {
            Axis::X => 0,
            Axis::Y => 1,
            Axis::Z => 2,
        }
    }

    /// "X", "Y" or "Z".
    pub fn name(self) -> &'static str {
        match self {
            Axis::X => "X",
            Axis::Y => "Y",
            Axis::Z => "Z",
        }
    }

    /// The unit vector along the axis.
    pub fn unit(self) -> Vec3 {
        match self {
            Axis::X => Vec3::X,
            Axis::Y => Vec3::Y,
            Axis::Z => Vec3::Z,
        }
    }
}

/// A cutting plane normal to an axis. One side is cut away and the other is kept.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SectionPlane {
    /// The axis the plane is normal to.
    pub axis: Axis,
    /// Where the plane crosses the axis (mm).
    pub offset: f32,
    /// False cuts away the side with larger coordinates; true cuts away the other side.
    pub flip: bool,
}

impl SectionPlane {
    /// The plane's unit normal pointing into the cut-away side, and its offset along that
    /// normal: a point `p` is cut away when `normal.dot(p) - d > 0`.
    pub fn normal_and_offset(&self) -> (Vec3, f32) {
        let sign = if self.flip { -1.0 } else { 1.0 };
        (self.axis.unit() * sign, sign * self.offset)
    }

    /// Signed distance of `p` from the plane (mm): positive on the cut-away side.
    pub fn distance(&self, p: Vec3) -> f32 {
        let (n, d) = self.normal_and_offset();
        n.dot(p) - d
    }

    /// True if `p` is on the kept side, or within `tolerance` mm of the plane.
    pub fn keeps(&self, p: Vec3, tolerance: f32) -> bool {
        self.distance(p) <= tolerance
    }
}

/// One triangle of the cut face, with the plotted value at its three corners.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CapTri {
    /// Corner positions (mm), on the plane.
    pub pos: [Vec3; 3],
    /// The plotted value at each corner.
    pub value: [f32; 3],
    /// The two mesh nodes whose edge each corner lies on (used to find the nearest node
    /// for the probe).
    pub nodes: [[usize; 2]; 3],
}

/// The eight linear tetrahedra that fill a quadratic tetrahedron: its four corner nodes
/// `c` and six mid-edge nodes `m` (in [`TET_EDGES`] order).
pub fn tet10_sub_tets(c: [usize; 4], m: [usize; 6]) -> [[usize; 4]; 8] {
    let edge = |a: usize, b: usize| -> usize {
        TET_EDGES
            .iter()
            .position(|e| (e[0] == a && e[1] == b) || (e[0] == b && e[1] == a))
            .map_or(m[0], |i| m[i])
    };
    let (m01, m02, m03) = (edge(0, 1), edge(0, 2), edge(0, 3));
    let (m12, m13, m23) = (edge(1, 2), edge(1, 3), edge(2, 3));
    [
        // One at each corner.
        [c[0], m01, m02, m03],
        [c[1], m01, m12, m13],
        [c[2], m02, m12, m23],
        [c[3], m03, m13, m23],
        // The octahedron in the middle, split along the diagonal m01-m23.
        [m01, m23, m02, m03],
        [m01, m23, m03, m13],
        [m01, m23, m13, m12],
        [m01, m23, m12, m02],
    ]
}

/// Cuts one tetrahedron (corner node indices into `pos` and `values`) with the plane and
/// appends the cut face (none, one or two triangles) to `out`.
pub fn slice_tet(
    tet: [usize; 4],
    pos: &[Vec3],
    values: &[f64],
    plane: &SectionPlane,
    out: &mut Vec<CapTri>,
) {
    let Some(p) = tet
        .map(|n| pos.get(n).copied())
        .into_iter()
        .collect::<Option<Vec<_>>>()
    else {
        return;
    };
    let s: Vec<f32> = p.iter().map(|&q| plane.distance(q)).collect();
    // "Out" is the cut-away side; a corner exactly on the plane counts as out, so a face
    // lying in the plane is drawn once, by the tetrahedron on the kept side.
    let out_side: Vec<usize> = (0..4).filter(|&i| s[i] >= 0.0).collect();
    let in_side: Vec<usize> = (0..4).filter(|&i| s[i] < 0.0).collect();
    if out_side.is_empty() || in_side.is_empty() {
        return;
    }
    let value = |n: usize| values.get(n).copied().unwrap_or(0.0) as f32;
    // The point where the plane crosses the edge between corners i (out) and j (in).
    let cut = |i: usize, j: usize| -> (Vec3, f32, [usize; 2]) {
        let t = s[i] / (s[i] - s[j]);
        (
            p[i] + (p[j] - p[i]) * t,
            value(tet[i]) + (value(tet[j]) - value(tet[i])) * t,
            [tet[i], tet[j]],
        )
    };
    let mut tri =
        |a: (Vec3, f32, [usize; 2]), b: (Vec3, f32, [usize; 2]), c: (Vec3, f32, [usize; 2])| {
            out.push(CapTri {
                pos: [a.0, b.0, c.0],
                value: [a.1, b.1, c.1],
                nodes: [a.2, b.2, c.2],
            });
        };
    match (out_side.len(), in_side.len()) {
        (1, 3) => {
            let i = out_side[0];
            tri(cut(i, in_side[0]), cut(i, in_side[1]), cut(i, in_side[2]));
        }
        (3, 1) => {
            let j = in_side[0];
            tri(
                cut(out_side[0], j),
                cut(out_side[1], j),
                cut(out_side[2], j),
            );
        }
        (2, 2) => {
            let (a, b) = (out_side[0], out_side[1]);
            let (c, d) = (in_side[0], in_side[1]);
            // Around the quadrilateral: a-c, a-d, b-d, b-c.
            let q = [cut(a, c), cut(a, d), cut(b, d), cut(b, c)];
            tri(q[0], q[1], q[2]);
            tri(q[0], q[2], q[3]);
        }
        _ => {}
    }
}

/// Cuts element `e` and appends its cut face to `out`. The quick reject looks at all the
/// element's nodes (for Tet10 the mid-edge nodes too).
fn slice_element(
    e: usize,
    tets: &[[usize; 4]],
    mid: &[[usize; 6]],
    pos: &[Vec3],
    values: &[f64],
    plane: &SectionPlane,
    out: &mut Vec<CapTri>,
) {
    let Some(&tet) = tets.get(e) else {
        return;
    };
    let (n, d) = plane.normal_and_offset();
    let mut lo = f32::INFINITY;
    let mut hi = f32::NEG_INFINITY;
    let mut see = |node: usize| {
        if let Some(p) = pos.get(node) {
            let v = n.dot(*p) - d;
            lo = lo.min(v);
            hi = hi.max(v);
        }
    };
    tet.iter().for_each(|&node| see(node));
    if let Some(m) = mid.get(e) {
        m.iter().for_each(|&node| see(node));
    }
    // All on one side (a corner exactly on the plane counts as cut away, as in `slice_tet`).
    if lo >= 0.0 || hi < 0.0 {
        return;
    }
    match mid.get(e) {
        Some(m) => {
            for sub in tet10_sub_tets(tet, *m) {
                slice_tet(sub, pos, values, plane, out);
            }
        }
        None => slice_tet(tet, pos, values, plane, out),
    }
}

/// Cuts a whole mesh: `tets` are the corner nodes of each element and `mid` the mid-edge
/// nodes (empty for linear elements). `pos` are the node positions as drawn and `values`
/// the plotted value at each node. Returns the cut face as triangles. Looks at every
/// element; for a plane that moves, [`slice_mesh_indexed`] looks only at the elements near
/// the plane.
pub fn slice_mesh(
    tets: &[[usize; 4]],
    mid: &[[usize; 6]],
    pos: &[Vec3],
    values: &[f64],
    plane: &SectionPlane,
) -> Vec<CapTri> {
    let mut out = Vec::new();
    for e in 0..tets.len() {
        slice_element(e, tets, mid, pos, values, plane, &mut out);
    }
    out
}

/// For one axis, which elements lie across each slab of the model, so that a plane
/// normal to the axis only has to look at the elements in its own slab. Built once per
/// drawn shape (O(elements)); a query costs about the number of elements the plane
/// really crosses instead of all of them.
#[derive(Debug, Clone)]
pub struct SliceIndex {
    axis: Axis,
    lo: f32,
    inv_width: f32,
    /// `start[b]..start[b + 1]` is the slice of `items` for slab `b`.
    start: Vec<u32>,
    /// Element numbers, ascending within a slab.
    items: Vec<u32>,
}

impl SliceIndex {
    /// Indexes the elements along `axis`. An element is listed in every slab its nodes
    /// (mid-edge nodes included) reach into.
    pub fn build(tets: &[[usize; 4]], mid: &[[usize; 6]], pos: &[Vec3], axis: Axis) -> Self {
        let k = axis.index();
        let coord = |n: usize| pos.get(n).map(|p| p[k]);
        let extent = |e: usize| -> Option<(f32, f32)> {
            let mut lo = f32::INFINITY;
            let mut hi = f32::NEG_INFINITY;
            for &n in tets.get(e)?.iter().chain(mid.get(e).into_iter().flatten()) {
                let c = coord(n)?;
                lo = lo.min(c);
                hi = hi.max(c);
            }
            Some((lo, hi))
        };
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for p in pos {
            lo = lo.min(p[k]);
            hi = hi.max(p[k]);
        }
        if !(lo.is_finite() && hi.is_finite()) || tets.is_empty() {
            return Self {
                axis,
                lo: 0.0,
                inv_width: 0.0,
                start: vec![0, 0],
                items: Vec::new(),
            };
        }
        // About four slabs per element across the model, so an element spans one or two.
        let slabs = ((tets.len() as f32).cbrt() * 4.0).clamp(1.0, 4096.0) as usize;
        let width = ((hi - lo) / slabs as f32).max(f32::MIN_POSITIVE);
        let inv_width = 1.0 / width;
        let slab = |c: f32| (((c - lo) * inv_width).max(0.0) as usize).min(slabs - 1);
        // Count, then fill (two passes, so no per-slab vectors).
        let mut start = vec![0u32; slabs + 1];
        for e in 0..tets.len() {
            if let Some((a, b)) = extent(e) {
                for s in slab(a)..=slab(b) {
                    start[s + 1] += 1;
                }
            }
        }
        for s in 0..slabs {
            start[s + 1] += start[s];
        }
        let mut next = start.clone();
        let mut items = vec![0u32; start[slabs] as usize];
        for e in 0..tets.len() {
            if let Some((a, b)) = extent(e) {
                for s in slab(a)..=slab(b) {
                    items[next[s] as usize] = e as u32;
                    next[s] += 1;
                }
            }
        }
        Self {
            axis,
            lo,
            inv_width,
            start,
            items,
        }
    }

    /// The axis this index is for.
    pub fn axis(&self) -> Axis {
        self.axis
    }

    /// The elements that may be cut by the plane at `coord` along the axis (a few more
    /// than are really cut; the exact test is made on each), in ascending order.
    fn candidates(&self, coord: f32) -> &[u32] {
        let slabs = self.start.len().saturating_sub(1);
        if slabs == 0 {
            return &[];
        }
        let s = (((coord - self.lo) * self.inv_width).max(0.0) as usize).min(slabs - 1);
        &self.items[self.start[s] as usize..self.start[s + 1] as usize]
    }
}

/// Like [`slice_mesh`], but only looks at the elements `index` lists near the plane. The
/// index must be built for the plane's axis and the same `pos`; the cut face is the same
/// triangles, in the same order, as [`slice_mesh`] gives.
pub fn slice_mesh_indexed(
    tets: &[[usize; 4]],
    mid: &[[usize; 6]],
    pos: &[Vec3],
    values: &[f64],
    plane: &SectionPlane,
    index: &SliceIndex,
) -> Vec<CapTri> {
    if index.axis() != plane.axis {
        return slice_mesh(tets, mid, pos, values, plane);
    }
    let mut out = Vec::new();
    // An element reaches every slab between its lowest and highest node, so the plane's
    // own slab lists every element it can cut (an element that only touches the plane
    // within rounding would give no area anyway).
    for &e in index.candidates(plane.offset) {
        slice_element(e as usize, tets, mid, pos, values, plane, &mut out);
    }
    out
}

/// One segment where the plane cuts a face of an element: both ends lie exactly on the
/// plane (the coordinate along the plane's axis is set to the offset).
pub type CutLine = [Vec3; 2];

/// A cut segment by the two mesh edges it joins (each as its sorted pair of node numbers).
type SegmentKey = ((usize, usize), (usize, usize));

/// Cuts one element's corner tetrahedron and appends the segments where the plane meets
/// its four faces (three for a triangular cut, four for a quadrilateral one). `seen` holds
/// the pairs of crossed mesh edges already drawn, so a face shared by two elements gives
/// its segment once.
fn cut_lines_of(
    tet: [usize; 4],
    pos: &[Vec3],
    plane: &SectionPlane,
    seen: &mut std::collections::HashSet<SegmentKey>,
    out: &mut Vec<CutLine>,
) {
    let Some(p) = tet
        .map(|n| pos.get(n).copied())
        .into_iter()
        .collect::<Option<Vec<_>>>()
    else {
        return;
    };
    let s: Vec<f32> = p.iter().map(|&q| plane.distance(q)).collect();
    // The same rule as `slice_tet`: a corner exactly on the plane is on the cut-away side.
    let out_side: Vec<usize> = (0..4).filter(|&i| s[i] >= 0.0).collect();
    let in_side: Vec<usize> = (0..4).filter(|&i| s[i] < 0.0).collect();
    if out_side.is_empty() || in_side.is_empty() {
        return;
    }
    let k = plane.axis.index();
    // The crossing of the edge between corners i (out) and j (in), with the edge's key.
    let cut = |i: usize, j: usize| -> (Vec3, (usize, usize)) {
        let t = s[i] / (s[i] - s[j]);
        let mut q = p[i] + (p[j] - p[i]) * t;
        q[k] = plane.offset;
        (q, (tet[i].min(tet[j]), tet[i].max(tet[j])))
    };
    // The crossings in order around the cut polygon: neighbours share an element face.
    let ring: Vec<(Vec3, (usize, usize))> = match (out_side.len(), in_side.len()) {
        (1, 3) => in_side.iter().map(|&j| cut(out_side[0], j)).collect(),
        (3, 1) => out_side.iter().map(|&i| cut(i, in_side[0])).collect(),
        (2, 2) => {
            let (a, b) = (out_side[0], out_side[1]);
            let (c, d) = (in_side[0], in_side[1]);
            vec![cut(a, c), cut(a, d), cut(b, d), cut(b, c)]
        }
        _ => return,
    };
    for n in 0..ring.len() {
        let (a, b) = (ring[n], ring[(n + 1) % ring.len()]);
        let key = (a.1.min(b.1), a.1.max(b.1));
        if seen.insert(key) {
            out.push([a.0, b.0]);
        }
    }
}

/// The mesh lines on the cut face: where the plane cuts the faces of the elements (the
/// corner tetrahedra; a quadratic element's faces are cut as straight, like the mesh
/// edges drawn on the surface). `index` must be built for the plane's axis and the same
/// `pos`, or the elements are all looked at. Every point lies exactly on the plane.
pub fn slice_mesh_lines(
    tets: &[[usize; 4]],
    pos: &[Vec3],
    plane: &SectionPlane,
    index: &SliceIndex,
) -> Vec<CutLine> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    if index.axis() == plane.axis {
        for &e in index.candidates(plane.offset) {
            if let Some(&tet) = tets.get(e as usize) {
                cut_lines_of(tet, pos, plane, &mut seen, &mut out);
            }
        }
    } else {
        for &tet in tets {
            cut_lines_of(tet, pos, plane, &mut seen, &mut out);
        }
    }
    out
}

/// The cut face for a plot with one value per element: like [`slice_mesh_indexed`], but
/// every triangle takes the value of the element it cuts (flat, not interpolated).
/// `element_values` has one value per tetrahedron.
pub fn slice_mesh_flat(
    tets: &[[usize; 4]],
    mid: &[[usize; 6]],
    pos: &[Vec3],
    element_values: &[f64],
    plane: &SectionPlane,
    index: &SliceIndex,
) -> Vec<CapTri> {
    let mut out = Vec::new();
    let cut_element = |e: usize, out: &mut Vec<CapTri>| {
        let before = out.len();
        slice_element(e, tets, mid, pos, &[], plane, out);
        let value = element_values.get(e).copied().unwrap_or(0.0) as f32;
        for t in &mut out[before..] {
            t.value = [value; 3];
        }
    };
    if index.axis() == plane.axis {
        for &e in index.candidates(plane.offset) {
            cut_element(e as usize, &mut out);
        }
    } else {
        for e in 0..tets.len() {
            cut_element(e, &mut out);
        }
    }
    out
}

/// Area of a triangle (mm squared).
pub fn tri_area(t: &CapTri) -> f32 {
    0.5 * (t.pos[1] - t.pos[0]).cross(t.pos[2] - t.pos[0]).length()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn plane(axis: Axis, offset: f32) -> SectionPlane {
        SectionPlane {
            axis,
            offset,
            flip: false,
        }
    }

    /// A linear field a + b.x, for the exactness tests.
    fn field(p: Vec3) -> f64 {
        3.0 + 2.0 * f64::from(p.x) - 1.5 * f64::from(p.y) + 0.5 * f64::from(p.z)
    }

    #[test]
    fn a_tet_cut_with_one_corner_alone_gives_one_triangle_with_exact_values() {
        let pos = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(10.0, 0.0, 0.0),
            Vec3::new(0.0, 10.0, 0.0),
            Vec3::new(0.0, 0.0, 10.0),
        ];
        let values: Vec<f64> = pos.iter().map(|p| field(*p)).collect();
        let mut out = Vec::new();
        // z = 4 leaves only the top corner above.
        slice_tet([0, 1, 2, 3], &pos, &values, &plane(Axis::Z, 4.0), &mut out);
        assert_eq!(out.len(), 1);
        let t = out[0];
        for k in 0..3 {
            assert!((t.pos[k].z - 4.0).abs() < 1e-5);
            assert!((f64::from(t.value[k]) - field(t.pos[k])).abs() < 1e-4);
        }
        // The cut triangle is the base scaled by (1 - 4/10): legs of 6 mm.
        assert!(
            (tri_area(&t) - 0.5 * 6.0 * 6.0).abs() < 1e-3,
            "{}",
            tri_area(&t)
        );
    }

    #[test]
    fn a_tet_cut_with_two_corners_each_side_gives_a_quadrilateral() {
        let pos = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 10.0, 0.0),
            Vec3::new(10.0, 0.0, 0.0),
            Vec3::new(10.0, 10.0, 10.0),
        ];
        let values: Vec<f64> = pos.iter().map(|p| field(*p)).collect();
        let mut out = Vec::new();
        // x = 5 has corners 0 and 1 (x = 0) on one side and 2 and 3 (x = 10) on the other.
        slice_tet([0, 1, 2, 3], &pos, &values, &plane(Axis::X, 5.0), &mut out);
        assert_eq!(out.len(), 2, "a quadrilateral is two triangles");
        for t in &out {
            for k in 0..3 {
                assert!((t.pos[k].x - 5.0).abs() < 1e-5);
                assert!((f64::from(t.value[k]) - field(t.pos[k])).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn a_tet_wholly_on_one_side_is_not_cut() {
        let pos = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
        ];
        let mut out = Vec::new();
        slice_tet(
            [0, 1, 2, 3],
            &pos,
            &[0.0; 4],
            &plane(Axis::Z, 5.0),
            &mut out,
        );
        slice_tet(
            [0, 1, 2, 3],
            &pos,
            &[0.0; 4],
            &plane(Axis::Z, -5.0),
            &mut out,
        );
        assert!(out.is_empty());
    }

    /// A box of `n` cubes along each side of size `h`, every cube split into six tets
    /// (Kuhn split), as a linear mesh.
    fn box_mesh(nx: usize, ny: usize, nz: usize, h: f32) -> (Vec<[usize; 4]>, Vec<Vec3>) {
        let id = |i: usize, j: usize, k: usize| i + (nx + 1) * (j + (ny + 1) * k);
        let mut pos = vec![Vec3::ZERO; (nx + 1) * (ny + 1) * (nz + 1)];
        for k in 0..=nz {
            for j in 0..=ny {
                for i in 0..=nx {
                    pos[id(i, j, k)] = Vec3::new(i as f32, j as f32, k as f32) * h;
                }
            }
        }
        let mut tets = Vec::new();
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    // The six paths from corner 000 to corner 111.
                    for order in [
                        [0, 1, 2],
                        [0, 2, 1],
                        [1, 0, 2],
                        [1, 2, 0],
                        [2, 0, 1],
                        [2, 1, 0],
                    ] {
                        let mut c = [i, j, k];
                        let mut t = [id(c[0], c[1], c[2]), 0, 0, 0];
                        for (s, &axis) in order.iter().enumerate() {
                            c[axis] += 1;
                            t[s + 1] = id(c[0], c[1], c[2]);
                        }
                        tets.push(t);
                    }
                }
            }
        }
        (tets, pos)
    }

    #[test]
    fn a_box_mesh_cut_in_the_middle_gives_the_full_section_area() {
        // 10 x 20 x 30 mm in 5 mm cubes.
        let (tets, pos) = box_mesh(2, 4, 6, 5.0);
        let values: Vec<f64> = pos.iter().map(|p| field(*p)).collect();
        for (axis, offset, area) in [
            (Axis::Z, 12.5, 10.0 * 20.0),
            (Axis::Z, 15.0, 10.0 * 20.0), // through a layer of nodes
            (Axis::X, 5.0, 20.0 * 30.0),
            (Axis::Y, 7.3, 10.0 * 30.0),
        ] {
            for flip in [false, true] {
                let p = SectionPlane { axis, offset, flip };
                let cap = slice_mesh(&tets, &[], &pos, &values, &p);
                let total: f32 = cap.iter().map(tri_area).sum();
                assert!(
                    (total - area).abs() < 1e-2,
                    "{axis:?} {offset} flip={flip}: {total} vs {area}"
                );
                for t in &cap {
                    for k in 0..3 {
                        assert!(p.distance(t.pos[k]).abs() < 1e-3);
                        assert!((f64::from(t.value[k]) - field(t.pos[k])).abs() < 1e-3);
                    }
                }
            }
        }
    }

    #[test]
    fn a_quadratic_tet_is_cut_through_its_mid_edge_nodes() {
        let c = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(10.0, 0.0, 0.0),
            Vec3::new(0.0, 10.0, 0.0),
            Vec3::new(0.0, 0.0, 10.0),
        ];
        let mut pos = c.to_vec();
        let mut mid = [0usize; 6];
        for (i, e) in TET_EDGES.iter().enumerate() {
            mid[i] = pos.len();
            pos.push((c[e[0]] + c[e[1]]) * 0.5);
        }
        let values: Vec<f64> = pos.iter().map(|p| field(*p)).collect();
        let p = plane(Axis::Z, 4.0);
        let cap = slice_mesh(&[[0, 1, 2, 3]], &[mid], &pos, &values, &p);
        let total: f32 = cap.iter().map(tri_area).sum();
        assert!((total - 18.0).abs() < 1e-3, "{total}");
        for t in &cap {
            for k in 0..3 {
                assert!((f64::from(t.value[k]) - field(t.pos[k])).abs() < 1e-3);
            }
        }
        // Cutting through the middle of the sub-tets too (z = 6 passes the octahedron).
        let cap = slice_mesh(&[[0, 1, 2, 3]], &[mid], &pos, &values, &plane(Axis::Z, 6.0));
        let total: f32 = cap.iter().map(tri_area).sum();
        assert!((total - 0.5 * 4.0 * 4.0).abs() < 1e-3, "{total}");
    }

    #[test]
    fn the_indexed_slice_gives_the_same_cut_face_as_the_full_slice() {
        let (tets, pos) = box_mesh(5, 6, 7, 5.0);
        let values: Vec<f64> = pos.iter().map(|p| field(*p)).collect();
        for axis in Axis::ALL {
            let index = SliceIndex::build(&tets, &[], &pos, axis);
            for offset in [-3.0, 0.0, 2.5, 5.0, 7.7, 12.5, 17.0, 29.9, 35.0, 99.0] {
                for flip in [false, true] {
                    let p = SectionPlane { axis, offset, flip };
                    let full = slice_mesh(&tets, &[], &pos, &values, &p);
                    let fast = slice_mesh_indexed(&tets, &[], &pos, &values, &p, &index);
                    assert_eq!(full, fast, "{axis:?} {offset} flip={flip}");
                }
            }
        }
    }

    #[test]
    fn the_index_lists_far_fewer_elements_than_the_mesh_has() {
        let (tets, pos) = box_mesh(20, 20, 20, 1.0);
        let index = SliceIndex::build(&tets, &[], &pos, Axis::X);
        let near = index.candidates(10.5).len();
        assert!(near * 5 < tets.len(), "{near} of {}", tets.len());
    }

    #[test]
    fn a_quadratic_mesh_is_indexed_with_its_mid_edge_nodes() {
        let c = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(10.0, 0.0, 0.0),
            Vec3::new(0.0, 10.0, 0.0),
            Vec3::new(0.0, 0.0, 10.0),
        ];
        let mut pos = c.to_vec();
        let mut mid = [0usize; 6];
        for (i, e) in TET_EDGES.iter().enumerate() {
            mid[i] = pos.len();
            pos.push((c[e[0]] + c[e[1]]) * 0.5);
        }
        let values: Vec<f64> = pos.iter().map(|p| field(*p)).collect();
        let tets = [[0, 1, 2, 3]];
        for axis in Axis::ALL {
            let index = SliceIndex::build(&tets, &[mid], &pos, axis);
            let p = SectionPlane {
                axis,
                offset: 3.0,
                flip: false,
            };
            assert_eq!(
                slice_mesh(&tets, &[mid], &pos, &values, &p),
                slice_mesh_indexed(&tets, &[mid], &pos, &values, &p, &index)
            );
        }
    }

    #[test]
    fn the_plane_keeps_one_side_and_flip_swaps_it() {
        let mut p = plane(Axis::X, 5.0);
        assert!(p.keeps(Vec3::new(4.0, 0.0, 0.0), 0.0));
        assert!(!p.keeps(Vec3::new(6.0, 0.0, 0.0), 0.0));
        p.flip = true;
        assert!(!p.keeps(Vec3::new(4.0, 0.0, 0.0), 0.0));
        assert!(p.keeps(Vec3::new(6.0, 0.0, 0.0), 0.0));
    }
}
