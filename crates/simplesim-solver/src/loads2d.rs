//! Consistent nodal loads on the boundary edges of a 2D section, and edge normals.
//!
//! An edge segment is one side of a boundary triangle: two corners and, for Tri6, the
//! mid-edge node; it curves when the mid node is off the chord. Segments here are
//! oriented with the section on their left (counter-clockwise triangles), so the outward
//! normal is the tangent turned clockwise: n ds = (dv, −du).
//!
//! The load of an edge traction q is f_i = ∫ N_i q · weight ds, with weight = thickness t
//! (plane stress), 1 mm (plane strain) or 2πr (axisymmetric, so forces are totals round
//! the full circle): Zienkiewicz, Taylor & Zhu, *The Finite Element Method: Its Basis and
//! Fundamentals*, 7th ed., ch. 6 (distributed boundary loads in 2D and axisymmetric
//! analysis) — to be checked. On a straight quadratic edge a uniform traction gives the
//! familiar 1/6, 4/6, 1/6 split of the edge total.
//!
//! Quadrature: 3-point Gauss–Legendre on the edge (degree 5; Abramowitz & Stegun,
//! *Handbook of Mathematical Functions*, table 25.4 — to be checked). A quadratic edge's
//! N_i (degree 2) · n ds (degree 1) · r (degree 2) is degree 5, so pressures are exact even
//! on curved axisymmetric edges.

use crate::element2d::{Kind2d, Pt2, TRI_EDGES};
use std::collections::{BTreeMap, HashMap};

/// One boundary edge segment, oriented with the section on its left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Seg {
    /// First corner node.
    pub a: usize,
    /// Second corner node.
    pub b: usize,
    /// Mid-edge node (Tri6 meshes).
    pub mid: Option<usize>,
}

impl Seg {
    /// The segment's nodes in the order of [`edge_shape`]: a, b, then mid.
    fn nodes(&self) -> ([usize; 3], usize) {
        match self.mid {
            Some(m) => ([self.a, self.b, m], 3),
            None => ([self.a, self.b, 0], 2),
        }
    }
}

/// Why edge segments could not be matched to the mesh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SegNotInMesh {
    /// The corner nodes of the segment that is no side of any triangle.
    pub corners: [usize; 2],
}

/// Orients boundary segments (corner pairs, as in `FeMesh::edge_segs`) so the section is
/// on their left, and finds their mid-edge nodes. `tris` must be counter-clockwise;
/// `tri_mid` holds the mid nodes of the edges (0,1), (1,2), (2,0), or is empty (Tri3).
pub(crate) fn orient_segments(
    tris: &[[usize; 3]],
    tri_mid: &[[usize; 3]],
    segs: &[[usize; 2]],
) -> Result<Vec<Seg>, SegNotInMesh> {
    // Directed triangle side (a → b, section on the left) → mid node.
    let mut sides: HashMap<(usize, usize), Option<usize>> = HashMap::new();
    for (e, tri) in tris.iter().enumerate() {
        for (k, [i, j]) in TRI_EDGES.iter().enumerate() {
            let mid = tri_mid.get(e).map(|m| m[k]);
            sides.insert((tri[*i], tri[*j]), mid);
        }
    }
    segs.iter()
        .map(|&[p, q]| {
            if let Some(mid) = sides.get(&(p, q)) {
                Ok(Seg {
                    a: p,
                    b: q,
                    mid: *mid,
                })
            } else if let Some(mid) = sides.get(&(q, p)) {
                Ok(Seg {
                    a: q,
                    b: p,
                    mid: *mid,
                })
            } else {
                Err(SegNotInMesh { corners: [p, q] })
            }
        })
        .collect()
}

/// Edge shape functions at s ∈ [−1, 1] and their derivatives d/ds. Linear: (1 − s)/2,
/// (1 + s)/2. Quadratic: s(s − 1)/2, s(s + 1)/2 at the corners and 1 − s² at the mid
/// node.
fn edge_shape(nn: usize, s: f64) -> ([f64; 3], [f64; 3]) {
    if nn == 2 {
        ([(1.0 - s) / 2.0, (1.0 + s) / 2.0, 0.0], [-0.5, 0.5, 0.0])
    } else {
        (
            [s * (s - 1.0) / 2.0, s * (s + 1.0) / 2.0, 1.0 - s * s],
            [s - 0.5, s + 0.5, -2.0 * s],
        )
    }
}

/// 3-point Gauss–Legendre rule on [−1, 1] (degree 5).
const GAUSS_3: [(f64, f64); 3] = [
    (-0.774_596_669_241_483_4, 5.0 / 9.0),
    (0.0, 8.0 / 9.0),
    (0.774_596_669_241_483_4, 5.0 / 9.0),
];

/// One edge quadrature point: rule weight, N_i, position, tangent dx/ds.
pub(crate) struct EdgePoint {
    /// Rule weight.
    pub w: f64,
    /// Shape functions (a, b, mid).
    pub n: [f64; 3],
    /// Position (section coordinates).
    pub x: Pt2,
    /// Tangent dx/ds.
    pub dx: Pt2,
}

pub(crate) fn edge_points(nodes: &[Pt2], seg: &Seg) -> ([usize; 3], usize, [EdgePoint; 3]) {
    edge_points_with(nodes, seg, GAUSS_3)
}

/// [`edge_points`] with any Gauss rule on [−1, 1].
pub(crate) fn edge_points_with<const N: usize>(
    nodes: &[Pt2],
    seg: &Seg,
    rule: [(f64, f64); N],
) -> ([usize; 3], usize, [EdgePoint; N]) {
    let (ids, nn) = seg.nodes();
    let pts = rule.map(|(s, w)| {
        let (n, dn) = edge_shape(nn, s);
        let mut x = [0.0; 2];
        let mut dx = [0.0; 2];
        for i in 0..nn {
            for k in 0..2 {
                x[k] += n[i] * nodes[ids[i]][k];
                dx[k] += dn[i] * nodes[ids[i]][k];
            }
        }
        EdgePoint { w, n, x, dx }
    });
    (ids, nn, pts)
}

/// What is applied to a set of edge segments.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum EdgeLoad {
    /// A force (N) in the section plane, (F_u, F_v), as a uniform traction over the
    /// segments: f_i = F ∫ N_i weight ds / ∫ weight ds. Plane stress: the total on the
    /// plate thickness; plane strain: per 1 mm; axisymmetric: the total round the circle.
    Vector(Pt2),
    /// A force (N) along the edge normal, positive pushing into the section, as a
    /// uniform traction: q = −F n / ∫ weight ds.
    Normal(f64),
    /// A pressure (MPa), positive pushing into the section: q = −p n.
    Pressure(f64),
}

/// Adds the consistent nodal forces of `load` over `segs` to `f` (2 entries per node,
/// (u, v)). `nodes` are the node positions in section coordinates. Returns ∫ weight ds
/// over the segments (mm² for plane stress and axisymmetric, mm for plane strain), the
/// area the load acts on.
pub(crate) fn add_edge_load(
    nodes: &[Pt2],
    segs: &[Seg],
    kind: Kind2d,
    load: EdgeLoad,
    f: &mut [f64],
) -> f64 {
    let area: f64 = segs
        .iter()
        .map(|seg| {
            let (_, _, pts) = edge_points(nodes, seg);
            pts.iter()
                .map(|p| p.w * p.dx[0].hypot(p.dx[1]) * kind.weight(p.x[0]))
                .sum::<f64>()
        })
        .sum();
    for seg in segs {
        let (ids, nn, pts) = edge_points(nodes, seg);
        for p in &pts {
            let wt = p.w * kind.weight(p.x[0]);
            // Outward normal times ds/dξ: the tangent turned clockwise.
            let nds = [p.dx[1], -p.dx[0]];
            let q: Pt2 = match load {
                EdgeLoad::Vector(force) => {
                    let ds = p.dx[0].hypot(p.dx[1]);
                    [force[0] * ds / area, force[1] * ds / area]
                }
                EdgeLoad::Normal(mag) => [-mag * nds[0] / area, -mag * nds[1] / area],
                EdgeLoad::Pressure(pr) => [-pr * nds[0], -pr * nds[1]],
            };
            for i in 0..nn {
                f[2 * ids[i]] += wt * p.n[i] * q[0];
                f[2 * ids[i] + 1] += wt * p.n[i] * q[1];
            }
        }
    }
    area
}

/// Adds the consistent nodal forces of a force per area that changes with position
/// (`value` at each world point) over `segs` to `f`, like [`add_edge_load`]:
/// q = value · `direction` (section axes, unit) when given, else
/// −value · n. 5-point Gauss–Legendre ([`crate::field_loads::gauss_5`], degree 9).
/// Refused in plain English when the equation has no value at a point.
pub(crate) fn add_edge_field_load(
    nodes: &[Pt2],
    segs: &[Seg],
    kind: Kind2d,
    value: &simplesim_core::CompiledMagnitude,
    direction: Option<Pt2>,
    frame: &simplesim_core::run::PlaneFrame,
    f: &mut [f64],
) -> Result<(), crate::SolveError> {
    for seg in segs {
        let (ids, nn, pts) = edge_points_with(nodes, seg, crate::field_loads::gauss_5());
        for p in &pts {
            let wt = p.w * kind.weight(p.x[0]);
            let qv = crate::field_loads::value_at(value, frame.to_world(p.x))?;
            let q: Pt2 = match direction {
                // pressure-like: −q n ds (outward normal times ds/dξ = (dv, −du))
                None => [-qv * p.dx[1], qv * p.dx[0]],
                Some(d) => {
                    let ds = p.dx[0].hypot(p.dx[1]);
                    [qv * d[0] * ds, qv * d[1] * ds]
                }
            };
            for i in 0..nn {
                f[2 * ids[i]] += wt * p.n[i] * q[0];
                f[2 * ids[i] + 1] += wt * p.n[i] * q[1];
            }
        }
    }
    Ok(())
}

/// Outward unit normal of the section boundary at every node of `segs`, averaged over
/// the segments that meet at the node (each segment's normal taken at the node itself,
/// so curved Tri6 edges give their local normal). For roller supports.
pub(crate) fn node_normals(nodes: &[Pt2], segs: &[Seg]) -> BTreeMap<usize, Pt2> {
    let mut sum: BTreeMap<usize, Pt2> = BTreeMap::new();
    for seg in segs {
        let (ids, nn) = seg.nodes();
        for (k, s) in [-1.0, 1.0, 0.0].into_iter().enumerate().take(nn) {
            let (_, dn) = edge_shape(nn, s);
            let mut dx = [0.0; 2];
            for i in 0..nn {
                dx[0] += dn[i] * nodes[ids[i]][0];
                dx[1] += dn[i] * nodes[ids[i]][1];
            }
            let len = dx[0].hypot(dx[1]);
            if len > 0.0 {
                let e = sum.entry(ids[k]).or_insert([0.0; 2]);
                e[0] += dx[1] / len;
                e[1] -= dx[0] / len;
            }
        }
    }
    sum.into_iter()
        .filter_map(|(i, n)| {
            let len = n[0].hypot(n[1]);
            (len > 1e-12).then(|| (i, [n[0] / len, n[1] / len]))
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// A uniform traction on a straight quadratic edge splits 1/6, 4/6, 1/6.
    #[test]
    fn quadratic_edge_split() {
        let nodes = [[0.0, 0.0], [2.0, 0.0], [1.0, 0.0]];
        let seg = Seg {
            a: 0,
            b: 1,
            mid: Some(2),
        };
        let mut f = vec![0.0; 6];
        let len = add_edge_load(
            &nodes,
            &[seg],
            Kind2d::PlaneStrain,
            EdgeLoad::Vector([0.0, 6.0]),
            &mut f,
        );
        assert!((len - 2.0).abs() < 1e-14);
        for (i, want) in [1.0, 1.0, 4.0].into_iter().enumerate() {
            assert!((f[2 * i + 1] - want).abs() < 1e-13, "{f:?}");
        }
    }

    /// Segments given either way round come out with the section on the left.
    #[test]
    fn orientation_follows_triangles() {
        let tris = [[0, 1, 2]];
        let mids = [[3, 4, 5]];
        let s = orient_segments(&tris, &mids, &[[1, 0], [1, 2]]).unwrap();
        assert_eq!(
            s[0],
            Seg {
                a: 0,
                b: 1,
                mid: Some(3)
            }
        );
        assert_eq!(
            s[1],
            Seg {
                a: 1,
                b: 2,
                mid: Some(4)
            }
        );
        assert!(orient_segments(&tris, &[], &[[0, 7]]).is_err());
    }
}
