//! Support constraints by nodal coordinate transformation.
//!
//! Every constraint on a node is a linear condition n · u = g on its displacement
//! (n a direction in global axes, g a value in mm). A fixed support gives three of them
//! (the global axes, g = 0), a prescribed displacement one per listed component, and a
//! roller one with n the face normal and g = 0. The conditions at a node are made
//! orthonormal by Gram-Schmidt; the node then gets a local frame T whose first columns
//! span the directions that stay free and whose last columns are the constrained
//! directions: u = T q, where the constrained entries of q are known (g) and the free
//! entries become unknowns. This is the "skewed support / nodal coordinate transformation"
//! method (R. D. Cook, D. S. Malkus, M. E. Plesha, R. J. Witt, *Concepts and Applications
//! of Finite Element Analysis*, 4th ed., sec. 9.4 on constraints by transformation, with
//! sec. 9.2 for prescribed values moved to the right-hand side; see also O. C. Zienkiewicz
//! and R. L. Taylor, *The Finite Element Method*, 7th ed., ch. 9). Because T is
//! orthogonal, K_q = Tᵀ K T keeps the matrix symmetric positive definite, so the sparse
//! Cholesky solve is unchanged, and rollers may face any direction.

use crate::SolveError;
use crate::loads::EdgeMap;
use simplesim_core::run::{FeMesh, Point};
use simplesim_core::{FaceId, PartEdgeId};

/// A node's local frame. `t[k]` is column k of the transformation T (a unit vector in
/// global axes). Columns `0..n_free` are free; the rest are constrained to `g[k]`.
#[derive(Debug, Clone)]
pub(crate) struct NodeFrame {
    /// The columns of T (orthonormal).
    pub t: [[f64; 3]; 3],
    /// How many leading columns are free (0, 1 or 2).
    pub n_free: usize,
    /// Prescribed value of each constrained column (mm); entries below `n_free` unused.
    pub g: [f64; 3],
    /// Which fixture introduced each constrained column (index into the fixture list).
    pub owner: [Option<usize>; 3],
}

/// The constraints collected at one node: orthonormal directions with their values.
#[derive(Debug, Clone, Default)]
struct NodeBuilder {
    dirs: Vec<([f64; 3], f64, Option<usize>)>,
}

/// Collects constraints for every node, then builds the frames.
pub(crate) struct Constraints {
    nodes: Vec<NodeBuilder>,
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: [f64; 3]) -> [f64; 3] {
    let l = norm(a);
    [a[0] / l, a[1] / l, a[2] / l]
}

/// Below this length a new direction counts as already covered by earlier ones.
const DEPENDENT: f64 = 1e-6;

impl Constraints {
    /// No constraints on `n_nodes` nodes.
    pub fn new(n_nodes: usize) -> Self {
        Self {
            nodes: vec![NodeBuilder::default(); n_nodes],
        }
    }

    /// Adds the condition `n · u = g` at `node`. `n` must be a unit vector. A condition
    /// already implied by earlier ones is dropped, unless it asks for a different value,
    /// which is an error.
    pub fn add(
        &mut self,
        node: usize,
        n: [f64; 3],
        g: f64,
        owner: Option<usize>,
    ) -> Result<(), SolveError> {
        let b = self
            .nodes
            .get_mut(node)
            .ok_or_else(|| SolveError::Numerical("bad constraint node".into()))?;
        // Gram-Schmidt: remove the parts along directions already constrained; those
        // parts have known values, so g shrinks accordingly.
        let (mut v, mut gv) = (n, g);
        for (e, ge, _) in &b.dirs {
            let c = dot(n, *e);
            for k in 0..3 {
                v[k] -= c * e[k];
            }
            gv -= c * ge;
        }
        let len = norm(v);
        if len < DEPENDENT {
            if gv.abs() > 1e-9 * (1.0 + g.abs()) {
                return Err(SolveError::NotSupported(
                    "Two supports ask the same point to move by different amounts.".into(),
                ));
            }
            return Ok(());
        }
        b.dirs.push((unit(v), gv / len, owner));
        Ok(())
    }

    /// Adds nodes without constraints behind the others, up to `n_nodes`.
    pub fn grow(&mut self, n_nodes: usize) {
        self.nodes
            .resize(n_nodes.max(self.nodes.len()), NodeBuilder::default());
    }

    /// Holds the directions of `node` that nothing holds yet at the movement `u` (mm), so
    /// that the node is held completely. The conditions already there stay as they are.
    /// Returns how far `u` is from them (mm: the length of the difference within the held
    /// directions), or `None` when the node had no condition.
    pub fn complete(
        &mut self,
        node: usize,
        u: [f64; 3],
        owner: Option<usize>,
    ) -> Result<Option<f64>, SolveError> {
        let b = self
            .nodes
            .get_mut(node)
            .ok_or_else(|| SolveError::Numerical("bad constraint node".into()))?;
        let difference = (!b.dirs.is_empty()).then(|| {
            let sum: f64 = b
                .dirs
                .iter()
                .map(|(e, g, _)| (dot(*e, u) - g).powi(2))
                .sum();
            sum.sqrt()
        });
        while b.dirs.len() < 3 {
            // Gram-Schmidt on the global axis that is furthest from the held directions: what
            // is left of it is at least 1/√3 long, so it is never a matter of round-off.
            let mut best = [0.0; 3];
            for axis in 0..3 {
                let mut v = [0.0; 3];
                v[axis] = 1.0;
                for (e, ..) in &b.dirs {
                    let c = e[axis];
                    for k in 0..3 {
                        v[k] -= c * e[k];
                    }
                }
                if norm(v) > norm(best) {
                    best = v;
                }
            }
            let e = unit(best);
            b.dirs.push((e, dot(e, u), owner));
        }
        Ok(difference)
    }

    /// The constraints when node `i` becomes node `to[i]` of `n_nodes`: nodes that become one
    /// have all their conditions together.
    pub fn merged(self, to: &[usize], n_nodes: usize) -> Result<Self, SolveError> {
        let mut out = Self::new(n_nodes);
        for (b, &node) in self.nodes.iter().zip(to) {
            for &(n, g, owner) in &b.dirs {
                out.add(node, n, g, owner)?;
            }
        }
        Ok(out)
    }

    /// Builds the frames: `None` for nodes without constraints.
    pub fn into_frames(self) -> Vec<Option<NodeFrame>> {
        self.nodes
            .into_iter()
            .map(|b| {
                let r = b.dirs.len();
                if r == 0 {
                    return None;
                }
                let mut t = [[0.0; 3]; 3];
                let n_free = 3 - r;
                match r {
                    1 => {
                        let e = b.dirs[0].0;
                        // Start from the global axis least aligned with e.
                        let axis = (0..3)
                            .min_by(|&i, &j| e[i].abs().total_cmp(&e[j].abs()))
                            .unwrap_or(0);
                        let mut a = [0.0; 3];
                        a[axis] = 1.0;
                        let v = unit(cross(e, a));
                        t[0] = v;
                        t[1] = cross(e, v);
                    }
                    2 => t[0] = cross(b.dirs[0].0, b.dirs[1].0),
                    _ => {}
                }
                let mut g = [0.0; 3];
                let mut owner = [None; 3];
                for (i, (e, ge, o)) in b.dirs.iter().enumerate() {
                    t[n_free + i] = *e;
                    g[n_free + i] = *ge;
                    owner[n_free + i] = *o;
                }
                Some(NodeFrame {
                    t,
                    n_free,
                    g,
                    owner,
                })
            })
            .collect()
    }
}

/// The mesh nodes on the CAD edges `ids` (`FeMesh::edge_lines`) of the support `name`:
/// the corners of every segment and, for Tet10 (`edges` given), the mid-edge node of each
/// segment, which Gmsh places on the curve. Sorted, without repeats. Every listed edge
/// must have segments: an edge the mesh has none for (a curve that is not part of the
/// meshed solid, or one the mesher could not follow) is refused in plain words, naming
/// it, so a used edge is never dropped silently. A segment that is no element edge is an
/// error. 3D only: a 2D mesh has no `edge_lines` (its edge supports use
/// `FeMesh::edge_segs`).
pub(crate) fn edge_nodes(
    mesh: &FeMesh,
    name: &str,
    ids: &[PartEdgeId],
    edges: Option<&EdgeMap>,
) -> Result<Vec<usize>, SolveError> {
    let mut out = Vec::new();
    for id in ids {
        let segments = mesh
            .edge_lines
            .get(id)
            .filter(|l| !l.is_empty())
            .ok_or_else(|| {
                SolveError::NotSupported(format!(
                    "'{name}' is on edge {}, which is not an edge of the meshed part (it may be \
                     a sketch or construction line in the CAD file). Pick its edges again.",
                    id.0
                ))
            })?;
        for &[a, b] in segments {
            out.extend([a, b]);
            if let Some(map) = edges {
                let mid = map.get(&(a.min(b), a.max(b))).ok_or_else(|| {
                    SolveError::Numerical("A segment of a CAD edge belongs to no element.".into())
                })?;
                out.push(*mid);
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

/// The unit outward normal of a flat CAD face, from the corner nodes of its triangles,
/// or `None` if the face is not flat (a triangle's normal differs from the face's mean
/// normal by more than about 0.008 degrees, or a corner lies off the mean plane by more
/// than 1e-6 of the face's size).
pub(crate) fn flat_face_normal(mesh: &FeMesh, face: FaceId) -> Option<Point> {
    let tris = mesh.face_tris.get(&face)?;
    let mut sum = [0.0; 3];
    let mut normals = Vec::with_capacity(tris.len());
    for t in tris {
        let [a, b, c] = [mesh.nodes[t[0]], mesh.nodes[t[1]], mesh.nodes[t[2]]];
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = cross(ab, ac); // length = 2 x area; outward by the right-hand rule
        for k in 0..3 {
            sum[k] += n[k];
        }
        normals.push(n);
    }
    if norm(sum) <= 0.0 || !norm(sum).is_finite() {
        return None;
    }
    let mean = unit(sum);
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for t in tris {
        for &i in t {
            for k in 0..3 {
                lo[k] = lo[k].min(mesh.nodes[i][k]);
                hi[k] = hi[k].max(mesh.nodes[i][k]);
            }
        }
    }
    let size = norm([hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]);
    for n in &normals {
        let l = norm(*n);
        if l <= 0.0 || dot(*n, mean) / l < 1.0 - 1e-8 {
            return None;
        }
    }
    let origin = mesh.nodes[tris[0][0]];
    for t in tris {
        for &i in t {
            let p = mesh.nodes[i];
            let d = dot([p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]], mean);
            if d.abs() > 1e-6 * size {
                return None;
            }
        }
    }
    Some(mean)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn two_rollers_leave_one_free_direction() {
        let mut c = Constraints::new(1);
        c.add(0, [1.0, 0.0, 0.0], 0.0, Some(0)).unwrap();
        c.add(0, [0.0, 1.0, 0.0], 0.0, Some(1)).unwrap();
        c.add(0, [1.0, 0.0, 0.0], 0.0, Some(2)).unwrap(); // repeated: dropped
        let fr = c.into_frames()[0].clone().unwrap();
        assert_eq!(fr.n_free, 1);
        assert!((fr.t[0][2].abs() - 1.0).abs() < 1e-12, "free along Z");
    }

    #[test]
    fn three_directions_fix_the_node_and_carry_values() {
        let mut c = Constraints::new(1);
        let s = 0.5_f64.sqrt();
        c.add(0, [s, s, 0.0], 0.0, None).unwrap();
        c.add(0, [1.0, 0.0, 0.0], 2.0, None).unwrap();
        c.add(0, [0.0, 0.0, 1.0], 3.0, None).unwrap();
        let fr = c.into_frames()[0].clone().unwrap();
        assert_eq!(fr.n_free, 0);
        // u = sum g_k t_k must satisfy all three conditions: ux = 2, uz = 3, ux + uy = 0.
        let u: [f64; 3] = std::array::from_fn(|i| (0..3).map(|k| fr.g[k] * fr.t[k][i]).sum());
        assert!((u[0] - 2.0).abs() < 1e-12 && (u[2] - 3.0).abs() < 1e-12);
        assert!((u[0] + u[1]).abs() < 1e-12);
    }

    /// A tilted roller (value 0.5) keeps its condition; the rest of the node follows `u`.
    #[test]
    fn completing_a_node_keeps_the_conditions_it_has() {
        let s = 0.5_f64.sqrt();
        let n = [s, 0.0, s];
        let u = [1.0, 2.0, 3.0];
        let mut c = Constraints::new(2);
        c.add(0, n, 0.5, Some(0)).unwrap();
        let diff = c.complete(0, u, Some(7)).unwrap().unwrap();
        assert!((diff - (dot(n, u) - 0.5)).abs() < 1e-14, "{diff}");
        assert_eq!(c.complete(1, u, Some(7)).unwrap(), None);
        let frames = c.into_frames();
        let moved = |fr: &NodeFrame| -> [f64; 3] {
            std::array::from_fn(|i| (0..3).map(|k| fr.g[k] * fr.t[k][i]).sum())
        };
        let fr = frames[0].as_ref().unwrap();
        assert_eq!(fr.n_free, 0);
        assert_eq!(fr.owner, [Some(0), Some(7), Some(7)]);
        let got = moved(fr);
        // u less its excess along n.
        for k in 0..3 {
            assert!((got[k] - (u[k] - diff * n[k])).abs() < 1e-14);
        }
        assert_eq!(moved(frames[1].as_ref().unwrap()), u);
    }

    #[test]
    fn contradictory_values_are_refused() {
        let mut c = Constraints::new(1);
        c.add(0, [1.0, 0.0, 0.0], 0.0, None).unwrap();
        assert!(c.add(0, [1.0, 0.0, 0.0], 1.0, None).is_err());
    }
}
