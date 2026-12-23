//! Submodelling (3D, one part): a fine model of one area of a part, driven by the movement
//! that a coarse run of the whole part found at the cut.
//!
//! # Method
//! The displacement of the coarse run is read at every node of the fine mesh that lies on
//! the cut, and the fine mesh is solved with those nodes held at these values (R. D. Cook,
//! D. S. Malkus, M. E. Plesha, R. J. Witt, *Concepts and Applications of Finite Element
//! Analysis*, 4th ed., "Submodeling", also called the cut-boundary displacement method;
//! Abaqus Analysis User's Manual, "Node-based submodeling" — both written from memory, to be
//! checked). By Saint-Venant's principle the fine stress is right some distance away from
//! the cut, if the coarse run is right about the movement of the cut. The stress next to the
//! cut is no better than the coarse run.
//!
//! The caller says which nodes are on the cut; nothing here picks them.
//!
//! # Reading the coarse displacement
//! `results_sampling::Locator` finds the element. It searches a Tet10 element with curved
//! sides as the straight tetrahedron of its corners, and reads the value at the coordinates
//! that the point has in that straight shape: with curved sides that is the value of a
//! slightly different place. Here the element's own map is inverted instead: the volume
//! coordinates L with x(L) = Σ N_i(L) x_i = p, by Newton's method from the straight ones
//! (isoparametric map: Zienkiewicz & Taylor, see `element`; its inversion by Newton's method
//! is standard, source to be checked). When p then turns out to lie beyond a side, the
//! elements around are tried too. A point so far out on a round face that `Locator` finds no element
//! (about 24 elements round an outside face, or fewer) is looked for in the curved elements
//! themselves. The displacement u(L) = Σ N_i(L) u_i then holds every
//! rigid-body motion and every constant strain exactly, also in curved elements.
//!
//! A cut node may lie slightly outside the coarse mesh, for example on a round face that
//! flat element sides cut off. Its value is **extrapolated** with the nearest element's own
//! shape functions, not taken from the nearest point of that element: a turn θ of the part
//! over a gap g would otherwise become a false movement θ g, so a false strain. How far
//! nodes were outside is reported. Beyond
//! [`BOUNDARY_TOLERANCE`](simplesim_core::results_sampling::BOUNDARY_TOLERANCE) of an
//! element's height the node counts as outside the part: an error, never a zero.
//!
//! # Tet4 coarse runs
//! The displacement of a Tet4 run is linear within each element, so it has kinks at the
//! element sides. The fine model follows these kinks, so its stress next to the cut is off,
//! however fine it is. Measured in pure bending with the exact displacement at the coarse
//! nodes (`tests/submodel.rs`, `stress_next_to_the_cut`): 9 to 11 % of the bending stress on
//! the cut with 2 elements through the depth, 4 to 5 % with 4, and under 0.5 % from half a
//! depth on; a Tet10 run gives none. That a real Tet4 run bends too little comes on top,
//! and no distance from the cut cures it.

use crate::constraints::Constraints;
use crate::coupling::RigidCoupling;
use crate::element::{self, MAX_NN, Mat6};
use crate::loads;
use crate::solve::{SolveError, SolveInput, SolvedFields, connectivity, dot3, solve_with_cut};
use simplesim_core::results_sampling::{BOUNDARY_TOLERANCE, Locator};
use simplesim_core::run::{FeMesh, Point, RunControl, TET_EDGES};
use simplesim_core::{Dimension, FaceId, FreeParts};

/// A finished run of the whole part.
#[derive(Debug, Clone, Copy)]
pub struct CoarseRun<'a> {
    /// Its mesh (Tet4 or Tet10, one part).
    pub mesh: &'a FeMesh,
    /// Its displacement at every node of `mesh` (mm).
    pub displacement: &'a [Point],
}

/// The movement of a coarse run at the cut nodes of a fine mesh ([`cut_displacements`]).
#[derive(Debug, Clone, PartialEq)]
pub struct CutDisplacements {
    /// The cut nodes (indices into the fine mesh's nodes), sorted, each once.
    pub nodes: Vec<usize>,
    /// The coarse displacement at each of `nodes` (mm).
    pub displacement: Vec<Point>,
    /// How many nodes lie outside the straight-sided shape of every coarse element
    /// (`Location::inside == false`). With a Tet10 coarse mesh this includes nodes on a
    /// round face that are well inside the curved elements.
    pub nodes_not_inside: usize,
    /// How many nodes lie outside the coarse mesh with its curved sides counted: their
    /// values are extrapolated. The same as `nodes_not_inside` for a Tet4 coarse mesh.
    pub nodes_extrapolated: usize,
    /// The largest distance (mm) from an extrapolated node to the element its value came
    /// from (0 when there is none), as the way to a point close by on that element.
    pub largest_gap: f64,
}

/// Where a fixture and the cut hold the same node, the fixture wins in the directions it
/// holds. This is how far the coarse run was from the fixture there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FixtureDifference {
    /// The fine mesh's node with the largest difference.
    pub node: usize,
    /// The difference in the directions the fixture holds (mm).
    pub amount: f64,
}

/// What a submodel solve gives.
#[derive(Debug, Clone, PartialEq)]
pub struct SubmodelFields {
    /// The results of the fine mesh. The reactions (`reaction_total`, `reaction_moment`,
    /// `support_reactions`, ...) are those of the fixtures alone, without the cut:
    /// applied + reactions + [`Self::cut_force`] = 0. `checks` counts the cut in.
    pub fields: SolvedFields,
    /// What was read from the coarse run.
    pub cut: CutDisplacements,
    /// The force that the rest of the part puts on the fine model through the cut (N). At a
    /// node that a fixture holds too, the directions of the fixture count for the fixture.
    pub cut_force: Point,
    /// Its moment about the world origin (N·mm).
    pub cut_moment: Point,
    /// The largest difference between a fixture and the coarse run at the nodes that both
    /// hold; `None` when they share no node. Elastic supports hold no node.
    pub fixture_difference: Option<FixtureDifference>,
}

/// What the cut did in a solve (see `solve::solve_with_cut`).
pub(crate) struct CutReaction {
    /// Force of the cut on the model (N).
    pub force: Point,
    /// Its moment about the world origin (N·mm).
    pub moment: Point,
    pub difference: Option<FixtureDifference>,
}

/// The refusal of a 2D study.
pub(crate) fn only_3d() -> SolveError {
    SolveError::NotSupported(
        "A fine model of one area works for 3D studies only, not for 2D ones yet.".into(),
    )
}

fn supported(mesh: &FeMesh) -> Result<(), SolveError> {
    if mesh.is_2d() {
        return Err(only_3d());
    }
    if !mesh.parts.is_empty() {
        return Err(SolveError::NotSupported(
            "A fine model of one area works for studies with one part only, not for several \
             parts yet."
                .into(),
        ));
    }
    mesh.validate().map_err(SolveError::Numerical)
}

/// The nodes of a 3D mesh on `faces` (mid-edge nodes too), sorted, each once: the cut nodes
/// when the cut is given as faces of the fine mesh.
pub fn cut_face_nodes(mesh: &FeMesh, faces: &[FaceId]) -> Result<Vec<usize>, SolveError> {
    supported(mesh)?;
    let (_, edges) = connectivity(mesh);
    let mut nodes = Vec::new();
    for face in faces {
        let tris = mesh.face_tris.get(face).filter(|t| !t.is_empty());
        let tris = tris.ok_or_else(|| {
            SolveError::NotSupported(format!(
                "Face {} of the cut is not a face of the fine model.",
                face.0
            ))
        })?;
        for tri in tris {
            nodes.extend(loads::tri_nodes(tri, edges.as_ref())?);
        }
    }
    nodes.sort_unstable();
    nodes.dedup();
    Ok(nodes)
}

/// Reads the displacement of `coarse` at the nodes `cut` of `fine` (see the module notes).
/// Give the mid-edge nodes of a Tet10 mesh too ([`cut_face_nodes`] does): one that is left
/// out stays free. A node that the coarse mesh does not contain is an error.
pub fn cut_displacements(
    coarse: &CoarseRun,
    fine: &FeMesh,
    cut: &[usize],
) -> Result<CutDisplacements, SolveError> {
    supported(coarse.mesh)?;
    supported(fine)?;
    if coarse.displacement.len() != coarse.mesh.nodes.len()
        || !coarse.displacement.iter().flatten().all(|v| v.is_finite())
    {
        return Err(SolveError::Numerical(
            "the displacements of the coarse run do not fit its mesh.".into(),
        ));
    }
    let mut nodes = cut.to_vec();
    nodes.sort_unstable();
    nodes.dedup();
    if nodes.is_empty() {
        return Err(SolveError::NotSupported(
            "The cut has no points, so the coarse run cannot drive the fine model.".into(),
        ));
    }
    if nodes.last().is_some_and(|&n| n >= fine.nodes.len()) {
        return Err(SolveError::Numerical("bad cut node".into()));
    }
    let reader = Reader::new(coarse.mesh);
    let mut out = CutDisplacements {
        displacement: Vec::with_capacity(nodes.len()),
        nodes_not_inside: 0,
        nodes_extrapolated: 0,
        largest_gap: 0.0,
        nodes: Vec::new(),
    };
    let mut lost: Option<(usize, Point)> = None;
    for &n in &nodes {
        let p = fine.nodes[n];
        let Some(r) = reader.read(p) else {
            lost = Some((lost.map_or(1, |(count, _)| count + 1), p));
            continue;
        };
        out.displacement.push(reader.value(&r, coarse.displacement));
        out.nodes_not_inside += usize::from(!r.inside_straight);
        if let Some(gap) = r.gap {
            out.nodes_extrapolated += 1;
            out.largest_gap = out.largest_gap.max(gap);
        }
    }
    if let Some((count, p)) = lost {
        return Err(SolveError::NotSupported(format!(
            "{count} of the {} points on the cut lie outside the coarse model, for example \
             the one at ({:.4}, {:.4}, {:.4}) mm. Both models must have the same shape at the \
             cut. On a round face, a finer or high-quality mesh of the whole part can help.",
            nodes.len(),
            p[0],
            p[1],
            p[2]
        )));
    }
    out.nodes = nodes;
    Ok(out)
}

/// Solves the fine mesh of `input` with the nodes `cut` (indices into its nodes) moved as
/// `coarse` moved there. `input` holds only the fixtures and loads that act on the fine mesh;
/// it needs no fixture. Where a fixture holds a cut node too, the fixture wins in the
/// directions it holds. 3D studies with one part, Tet4 or Tet10 on either side.
pub fn solve_submodel(
    input: &SolveInput,
    coarse: &CoarseRun,
    cut: &[usize],
    control: &RunControl,
) -> Result<SubmodelFields, SolveError> {
    if input.dimension != Dimension::Solid3d {
        return Err(only_3d());
    }
    let cut = cut_displacements(coarse, input.mesh, cut)?;
    solve_with_cut_displacements(input, cut, control)
}

/// The second half of [`solve_submodel`], for a cut that was read already.
pub fn solve_with_cut_displacements(
    input: &SolveInput,
    cut: CutDisplacements,
    control: &RunControl,
) -> Result<SubmodelFields, SolveError> {
    if input.dimension != Dimension::Solid3d {
        return Err(only_3d());
    }
    supported(input.mesh)?;
    if cut.nodes.is_empty()
        || cut.nodes.len() != cut.displacement.len()
        || !cut.displacement.iter().flatten().all(|v| v.is_finite())
    {
        return Err(SolveError::Numerical("bad cut displacements".into()));
    }
    let held: Vec<(usize, Point)> = cut
        .nodes
        .iter()
        .copied()
        .zip(cut.displacement.iter().copied())
        .collect();
    let (fields, reaction) = solve_with_cut(input, &[], FreeParts::Stop, Some(&held), control)?;
    let reaction = reaction
        .ok_or_else(|| SolveError::Numerical("internal error: the cut was left out".into()))?;
    Ok(SubmodelFields {
        fields,
        cut,
        cut_force: reaction.force,
        cut_moment: reaction.moment,
        fixture_difference: reaction.difference,
    })
}

/// Holds the cut nodes at their movements in every direction that `cons` leaves free, for
/// the support slot `slot`. Returns the largest difference from what `cons` already holds.
pub(crate) fn hold_cut(
    cons: &mut Constraints,
    cut: &[(usize, Point)],
    slot: usize,
) -> Result<Option<FixtureDifference>, SolveError> {
    let mut largest: Option<FixtureDifference> = None;
    for &(node, u) in cut {
        if let Some(amount) = cons.complete(node, u, Some(slot))?
            && largest.is_none_or(|l| amount > l.amount)
        {
            largest = Some(FixtureDifference { node, amount });
        }
    }
    Ok(largest)
}

/// Refuses a rigid remote load on faces that the cut meets: its nodes follow the load.
pub(crate) fn refuse_rigid_loads(
    couplings: &[RigidCoupling],
    names: &[String],
    cut: &[(usize, Point)],
) -> Result<(), SolveError> {
    for (c, rc) in couplings.iter().enumerate() {
        if cut.iter().any(|(n, _)| rc.nodes.binary_search(n).is_ok()) {
            let name = names.get(c).map_or("A remote load", String::as_str);
            return Err(SolveError::NotSupported(format!(
                "'{name}' is a rigid remote load on faces that the cut goes through. Make the \
                 remote load flexible, or move the cut away from its faces."
            )));
        }
    }
    Ok(())
}

/// The least force (N) that the force and moment checks of a submodel are judged against.
///
/// A cut can move the model a long way without straining it. Every nodal force is then the
/// round-off of terms of the size D |u| h that cancel, and round-off judged against round-off
/// would fail a right answer. 1e-9 of D |u|_max L (L the model's longest side) is far above
/// the round-off of f64 (1e-16) and stands for a strain of about 1e-9 |u| / L: nothing
/// next to any strain of interest.
pub(crate) fn least_force(d: &Mat6, u: &[Point], part_size: f64) -> f64 {
    let stiffest = (0..6).map(|i| d[i][i]).fold(0.0, f64::max);
    let largest = u.iter().map(|v| dot3(*v, *v)).fold(0.0, f64::max).sqrt();
    1e-9 * stiffest * largest * part_size
}

// ---------------------------------------------------------------------------------------
// Reading the coarse run

/// Volume coordinates down to this count as inside (round-off on faces).
const INSIDE: f64 = 1e-9;

/// A place in a finished run ([`Reader::read`]).
pub(crate) struct Reading {
    /// The element.
    pub element: usize,
    /// The volume coordinates in it, its curved sides counted; some are negative at an
    /// extrapolated place.
    l: [f64; 4],
    /// `Location::inside`.
    inside_straight: bool,
    /// For an extrapolated value: the distance to the element (mm).
    gap: Option<f64>,
}

/// Finds places in the mesh of a finished run and reads its nodal values there (see
/// "Reading the coarse displacement" in the module notes). 3D, one part.
pub(crate) struct Reader<'a> {
    mesh: &'a FeMesh,
    locator: Locator<'a>,
    /// Nodes per element.
    nn: usize,
    conn: Vec<usize>,
    /// The elements around corner node `n` are `around[starts[n]..starts[n + 1]]`.
    starts: Vec<usize>,
    around: Vec<usize>,
    /// The elements with curved sides, each with a box that holds it.
    curved: Vec<(usize, Point, Point)>,
}

impl<'a> Reader<'a> {
    pub fn new(mesh: &'a FeMesh) -> Self {
        let (conn, _) = connectivity(mesh);
        let mut starts = vec![0; mesh.nodes.len() + 1];
        for &n in mesh.tets.iter().flatten() {
            starts[n + 1] += 1;
        }
        for n in 0..mesh.nodes.len() {
            starts[n + 1] += starts[n];
        }
        let mut next = starts.clone();
        let mut around = vec![0; 4 * mesh.tets.len()];
        for (e, t) in mesh.tets.iter().enumerate() {
            for &n in t {
                around[next[n]] = e;
                next[n] += 1;
            }
        }
        let nodes_of = |e: usize| {
            let mid = mesh.mid.get(e).into_iter().flatten();
            mesh.tets[e].iter().chain(mid).map(|&n| mesh.nodes[n])
        };
        let curved = (0..mesh.mid.len())
            .filter(|&e| is_curved(mesh, e))
            .map(|e| {
                let at = |k: usize, pick: fn(f64, f64) -> f64, start: f64| {
                    nodes_of(e).map(|p| p[k]).fold(start, pick)
                };
                let lo: Point = std::array::from_fn(|k| at(k, f64::min, f64::INFINITY));
                let hi: Point = std::array::from_fn(|k| at(k, f64::max, f64::NEG_INFINITY));
                // A curved side can go a little past its nodes.
                let pad = 0.25 * (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max);
                (e, lo.map(|v| v - pad), hi.map(|v| v + pad))
            })
            .collect();
        Self {
            curved,
            mesh,
            locator: Locator::new(mesh, &Dimension::Solid3d),
            nn: if mesh.is_quadratic() { 10 } else { 4 },
            conn,
            starts,
            around,
        }
    }

    /// The nodes of element `e`: corners, then mid-edge nodes.
    pub fn nodes(&self, e: usize) -> &[usize] {
        &self.conn[self.nn * e..self.nn * (e + 1)]
    }

    fn corners(&self, e: usize) -> [Point; MAX_NN] {
        let mut x = [[0.0; 3]; MAX_NN];
        for (xi, &n) in x.iter_mut().zip(self.nodes(e)) {
            *xi = self.mesh.nodes[n];
        }
        x
    }

    /// The value of a nodal field (one entry per node of the mesh) at a place found by
    /// [`Self::read`]: Σ N_i(L) v_i.
    pub fn value<const C: usize>(&self, at: &Reading, field: &[[f64; C]]) -> [f64; C] {
        let n = element::shape_values(self.nn, &at.l);
        let nodes = self.nodes(at.element);
        std::array::from_fn(|c| nodes.iter().zip(&n).map(|(&i, n)| n * field[i][c]).sum())
    }

    /// Where `p` is, or `None` when the mesh does not contain `p`.
    pub fn read(&self, p: Point) -> Option<Reading> {
        let found = self.locator.locate(p);
        // The least volume coordinate says how far inside (or, negative, outside) p is.
        let least = |l: &[f64; 4]| l.iter().copied().fold(f64::INFINITY, f64::min);
        let mut best: Option<(f64, usize, [f64; 4])> = None;
        let mut consider = |e: usize| {
            if let Some(l) = coordinates(self.nn, &self.corners(e), p)
                && best.is_none_or(|(w, ..)| least(&l) > w)
            {
                best = Some((least(&l), e, l));
            }
            best.is_some_and(|(w, ..)| w >= -INSIDE)
        };
        if let Some(found) = &found {
            if !consider(found.element) && self.nn == 10 {
                // Beyond a curved side: another element around holds the point, or is nearer.
                let corners = self.mesh.tets[found.element];
                let mut near: Vec<usize> = corners
                    .iter()
                    .flat_map(|&n| &self.around[self.starts[n]..self.starts[n + 1]])
                    .copied()
                    .collect();
                near.sort_unstable();
                near.dedup();
                for e in near {
                    consider(e);
                }
            }
        } else {
            // Outside every straight shape, but perhaps within a curved side.
            for (e, lo, hi) in &self.curved {
                if (0..3).all(|k| (lo[k]..=hi[k]).contains(&p[k])) {
                    consider(*e);
                }
            }
        }
        let (worst, e, l) = best.filter(|(w, ..)| *w >= -BOUNDARY_TOLERANCE)?;
        let gap = (worst < -INSIDE).then(|| {
            // The point of the element with the negative coordinates at zero.
            let sum: f64 = l.iter().map(|v| v.max(0.0)).sum();
            let near = position(self.nn, &self.corners(e), &l.map(|v| v.max(0.0) / sum));
            let d: Point = std::array::from_fn(|k| p[k] - near[k]);
            dot3(d, d).sqrt()
        });
        Some(Reading {
            element: e,
            l,
            inside_straight: found.is_some_and(|f| f.inside),
            gap,
        })
    }
}

/// Whether a mid-edge node of the Tet10 element `e` is off the middle of its straight edge.
fn is_curved(mesh: &FeMesh, e: usize) -> bool {
    let t = mesh.tets[e];
    TET_EDGES.iter().zip(&mesh.mid[e]).any(|([a, b], &m)| {
        let (a, b, m) = (mesh.nodes[t[*a]], mesh.nodes[t[*b]], mesh.nodes[m]);
        let off: Point = std::array::from_fn(|k| m[k] - 0.5 * (a[k] + b[k]));
        let edge: Point = std::array::from_fn(|k| b[k] - a[k]);
        dot3(off, off) > 1e-18 * dot3(edge, edge)
    })
}

/// Σ N_i(L) v_i.
fn position(nn: usize, v: &[Point; MAX_NN], l: &[f64; 4]) -> Point {
    let n = element::shape_values(nn, l);
    std::array::from_fn(|k| (0..nn).map(|i| n[i] * v[i][k]).sum())
}

/// The volume coordinates of `p` in the element with node positions `x`, its curved sides
/// counted; also outside it (some are negative there). `None` when Newton's method finds
/// none, which happens for points far outside a curved element.
fn coordinates(nn: usize, x: &[Point; MAX_NN], p: Point) -> Option<[f64; 4]> {
    // One step in the straight shape of the corners is exact there.
    let step = |nn: usize, l: &[f64; 4]| -> Option<([f64; 4], f64)> {
        let g = element::volume_gradients(nn, x, l)?;
        let at = position(nn, x, l);
        let d: Point = std::array::from_fn(|k| p[k] - at[k]);
        let dl = g.map(|gi| dot3(gi, d));
        let size = dl.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
        Some((std::array::from_fn(|i| l[i] + dl[i]), size))
    };
    let (mut l, _) = step(4, &[0.25; 4])?;
    if nn == 4 {
        return Some(l);
    }
    // The start is within a few per cent and the convergence quadratic: 3 or 4 steps do.
    for _ in 0..20 {
        let (next, size) = step(nn, &l)?;
        l = next;
        if size < 1e-13 {
            return Some(l);
        }
        if !size.is_finite() || size > 1.0 {
            return None;
        }
    }
    // Round-off of a far-away origin can keep the steps above the limit.
    let (_, size) = step(nn, &l)?;
    (size < 1e-9).then_some(l)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Points of a strongly curved tetrahedron, inside and just outside, are found back from
    /// their positions.
    #[test]
    fn the_curved_map_is_inverted() {
        let mut x = [[0.0; 3]; MAX_NN];
        x[1] = [1.0, 0.0, 0.0];
        x[2] = [0.0, 1.0, 0.0];
        x[3] = [0.0, 0.0, 1.0];
        for (k, [a, b]) in TET_EDGES.iter().enumerate() {
            x[4 + k] = std::array::from_fn(|i| 0.5 * (x[*a][i] + x[*b][i]));
            x[4 + k][k % 3] += 0.06;
        }
        for want in [
            [0.25, 0.25, 0.25, 0.25],
            [0.0, 0.4, 0.3, 0.3],
            [0.7, -0.03, 0.2, 0.13],
            [1.0, 0.0, 0.0, 0.0],
        ] {
            let got = coordinates(10, &x, position(10, &x, &want)).unwrap();
            for (g, w) in got.iter().zip(want) {
                assert!((g - w).abs() < 1e-12, "{got:?} {want:?}");
            }
        }
    }
}
