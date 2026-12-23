//! The cut check of a fine model and the numbers of its comparison table (issue #355; owner
//! decisions 2026-12-23, `docs/UI.md`, 0.9.5, sections 3 and 4).
//!
//! # The measured difference
//! At a point of a cut face, Δσ is the stress tensor of the fine run less that of the full run
//! at the same place, and the difference there is von Mises(Δσ) / (reference stress). The
//! reference is the highest von Mises stress of the fine run **away from places where the exact
//! stress has no limit** (`fine_sharp` says which, how far, and what it changes); without such
//! places it is the plain highest stress. It is the von Mises stress of the difference, not the difference of the von
//! Mises stresses, so errors that cancel in the latter still count. Both stresses are the
//! averages at the nodes that the results show, read between the nodes with the element's own
//! shape functions, curved sides counted (`submodel`).
//!
//! The number of a cut face is the difference that [`COVERED_AREA`] = 95 % of its area stays
//! within (the 95th percentile by area). The number of the fine model is that of its worst cut
//! face, and is compared with the limit. The largest difference at a single node, with its
//! place, is given next to it.
//!
//! # Why 95 % of the area
//! Measured in 452 runs with a known answer (`tests/cut_check.rs`, `cut_check_table`): a
//! plate with a small hole pulled in several ways (Kirsch's solution) with the cut 1.1 to 5
//! hole radii from the centre, and a cantilever (beam stress), cut away from and at its held
//! end; Tet4 and Tet10 full runs of 1 to 10 elements through the depth and 8 to 40 round the
//! hole; regular and distorted meshes. A fine model is called *bad* when its highest stress
//! away from the cut is more than 5 % wrong (128 of them), else *good* (324). With the limit
//! of 5 %:
//!
//! | Number of a cut face | bad ones missed | worst error missed | good ones flagged |
//! |---|---|---|---|
//! | largest at a node | 0 | | 129 (40 %) |
//! | within 98 % of the area | 1 | 9.0 % | 106 (33 %) |
//! | **within 95 % of the area** | **3** | **9.8 %** | **93 (29 %)** |
//! | within 90 % of the area | 7 | 15.8 % | 88 (27 %) |
//! | root mean square over the area | 22 | 15.8 % | 55 (17 %) |
//!
//! Comparing the stresses a quarter, half or one element of the full run inside the cut was no
//! better in a first trial (more good ones flagged, or bad ones missed), so it is not in the
//! table. The largest value at a node misses nothing here, but it grows without end as the
//! fine mesh gets finer where the cut meets a sharp inner corner or the edge of a fixture:
//! 8 to 26 % for fine models with an error under 1 %. An area that is larger but still cuts
//! that edge does not cure it. The 95 % were chosen from these same measurements, so expect
//! somewhat worse on other shapes. These meshes are made without CAD angles, so all of the
//! numbers are shares of the plain highest stress; for the cantilevers cut at their held end the
//! reference of a real run is lower and the check stricter.
//!
//! # What it cannot tell
//! * **A pass is no proof.** A full run that is wrong in the same way everywhere (too stiff:
//!   Tet4 in bending) drives the fine model wrong, and the two agree at the cut. All three
//!   missed ones are Tet4 full runs with 8 or 10 elements through the depth, 9 to 10 % wrong,
//!   measured 3.7 to 4.3 %.
//! * **A fail may be a false alarm**, mostly for cuts closer to the detail than its own size
//!   and for Tet4 full runs (55 of their 109 good ones, against 38 of 215 for Tet10), whose
//!   stress at the cut is off by itself (`submodel`).

use crate::fine_loads::area_element;
use crate::fine_sharp::Unlimited;
use crate::loads::{tri_nodes, tri_rule, tri_shape};
use crate::solve::{SolveError, SolvedFields, connectivity, dot3};
use crate::submodel::{Reader, cut_face_nodes};
use simplesim_core::fine_piece::{CutFace, FinePiece};
use simplesim_core::fine_results::{
    AreaNumbers, AtPlace, Compared, CutCheck, CutFaceCheck, NearCut, SafetyRow,
};
use simplesim_core::run::{
    FeMesh, FreePartsUsed, Point, RunResults, TET_EDGES, bounds_of, von_mises,
};
use simplesim_core::stress::{FosCriterion, Strengths, principal_stresses};
use simplesim_core::{FaceGroup, Fixture};
use std::collections::HashMap;

/// The share of a cut face's area whose difference its number covers (see the module notes).
pub const COVERED_AREA: f64 = 0.95;

/// Stresses below this share of the highest stress of the full run count as no stress.
const NO_STRESS: f64 = 1e-9;

/// The finished run of the full study, as far as a fine model needs it.
#[derive(Debug, Clone, Copy)]
pub struct FullRun<'a> {
    /// Its mesh (Tet4 or Tet10, one part).
    pub mesh: &'a FeMesh,
    /// Its displacement at every node of `mesh` (mm).
    pub displacement: &'a [Point],
    /// Its stress at every node of `mesh` (MPa; xx, yy, zz, xy, yz, zx).
    pub stress: &'a [[f64; 6]],
    /// How a part without enough fixtures was held (`SolveChecks::free_parts`).
    pub free_parts: Option<FreePartsUsed>,
}

impl<'a> FullRun<'a> {
    /// From the results of a run.
    pub fn of(results: &'a RunResults) -> Self {
        Self {
            mesh: &results.mesh,
            displacement: &results.displacement,
            stress: &results.stress,
            free_parts: results.checks.free_parts,
        }
    }

    fn check(&self) -> Result<(), SolveError> {
        let n = self.mesh.nodes.len();
        let sound = self.displacement.len() == n
            && self.stress.len() == n
            && self.stress.iter().flatten().all(|v| v.is_finite())
            && self.displacement.iter().flatten().all(|v| v.is_finite());
        if sound {
            Ok(())
        } else {
            Err(SolveError::Numerical(
                "the results of the full study do not fit its mesh.".into(),
            ))
        }
    }
}

/// Compares the stress on the cut faces (see the module notes). `fine_stress` has one entry per
/// node of the fine mesh. `fixtures` and `groups` are those of the full study: they and
/// `cad_angles` of the mesh tell where the stress has no limit (without angles, only at edges
/// that a fixture holds).
pub fn cut_check(
    full: &FullRun,
    piece: &FinePiece,
    (fixtures, groups): (&[Fixture], &[FaceGroup]),
    fine_stress: &[[f64; 6]],
) -> Result<CutCheck, SolveError> {
    full.check()?;
    check_stress(piece.mesh, fine_stress)?;
    let reader = Reader::new(full.mesh);
    let (_, edges) = connectivity(piece.mesh);
    let highest = |s: &[[f64; 6]]| s.iter().map(von_mises).fold(0.0, f64::max);
    let highest_stress = highest(fine_stress);
    let unlimited = Unlimited::of(full.mesh, piece, fixtures, groups);
    let reference = unlimited.reference(piece.mesh, fine_stress);
    // Without any stress there is no difference to tell.
    let least = reference.stress.max(NO_STRESS * highest(full.stress));
    let share = |d: &[f64; 6]| {
        if least > 0.0 {
            von_mises(d) / least
        } else {
            0.0
        }
    };

    let mut faces = Vec::with_capacity(piece.cut_faces.len());
    for CutFace { id, side } in piece.cut_faces {
        // Δσ at the nodes of the face.
        let mut delta: HashMap<usize, [f64; 6]> = HashMap::new();
        let mut largest: Option<AtPlace> = None;
        for n in cut_face_nodes(piece.mesh, &[*id])? {
            let position = piece.mesh.nodes[n];
            let at = reader.read(position).ok_or_else(|| {
                SolveError::Numerical("a point of the cut is outside the full study's mesh.".into())
            })?;
            let s = reader.value(&at, full.stress);
            let d: [f64; 6] = std::array::from_fn(|c| fine_stress[n][c] - s[c]);
            let value = share(&d);
            if largest.is_none_or(|l| value > l.value) {
                largest = Some(AtPlace {
                    value,
                    position,
                    node: Some(n),
                });
            }
            delta.insert(n, d);
        }
        // (difference, area) at the quadrature points of the face loads, whose weights are
        // all above zero; Δσ between the nodes with the triangle's shape functions.
        let mut parts: Vec<(f64, f64)> = Vec::new();
        for tri in piece.mesh.face_tris.get(id).into_iter().flatten() {
            let nodes = tri_nodes(tri, edges.as_ref())?;
            for (l, w) in tri_rule() {
                let (n, _) = tri_shape(nodes.len(), &l);
                let mut d = [0.0; 6];
                for (own, n) in nodes.iter().filter_map(|i| delta.get(i)).zip(&n) {
                    for c in 0..6 {
                        d[c] += n * own[c];
                    }
                }
                parts.push((share(&d), w * area_element(&piece.mesh.nodes, &nodes, &l).0));
            }
        }
        let area: f64 = parts.iter().map(|(_, a)| a).sum();
        let largest = largest
            .filter(|l| l.value.is_finite() && area > 0.0)
            .ok_or_else(|| SolveError::Numerical("a cut face has no area or stress.".into()))?;
        faces.push(CutFaceCheck {
            face: *id,
            side: *side,
            area,
            difference: within(parts, COVERED_AREA * area),
            largest,
        });
    }
    Ok(CutCheck {
        difference: faces.iter().map(|f| f.difference).fold(0.0, f64::max),
        faces,
        highest_stress,
        reference_stress: reference.stress,
        sharp: reference.sharp,
        all_near_sharp: reference.all_near_sharp,
    })
}

/// The smallest value that parts with at least `area` in all do not pass. `parts` are
/// (value, area).
fn within(mut parts: Vec<(f64, f64)>, area: f64) -> f64 {
    parts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut covered = 0.0;
    for (value, a) in &parts {
        covered += a;
        if covered >= area {
            return *value;
        }
    }
    parts.last().map_or(0.0, |p| p.0)
}

fn check_stress(mesh: &FeMesh, stress: &[[f64; 6]]) -> Result<(), SolveError> {
    if stress.len() == mesh.nodes.len() && stress.iter().flatten().all(|v| v.is_finite()) {
        Ok(())
    } else {
        Err(SolveError::Numerical(
            "the stresses of the fine model do not fit its mesh.".into(),
        ))
    }
}

/// The highest and lowest numbers of both runs in the area.
///
/// The full run is read at its own nodes in the piece and at every node of the fine mesh, with
/// its own shape functions. Quadratic shape functions can go past the values at an element's
/// nodes, which no plot shows, so a reading counts at most as much as the worst node of its
/// element (highest stress and displacement, lowest factor of safety). Nodes of the fine mesh that lie beyond the flat sides of the full run's mesh
/// have no value there and are left to its own nodes.
///
/// The lowest factor of safety is searched over the same places for every criterion on its own
/// ([`FosCriterion::factor_of_safety_from`] with `strengths`, as the plots).
///
/// A place counts as next to the cut when the nearest node of a cut face is closer than the
/// mean edge length of the full run's element there: the error that the full run's elements
/// bring to the cut fades over about that distance (measured, see `submodel`).
pub fn area_numbers(
    full: &FullRun,
    piece: &FinePiece,
    fine: &SolvedFields,
    strengths: &Strengths,
) -> Result<AreaNumbers, SolveError> {
    full.check()?;
    check_stress(piece.mesh, &fine.stress)?;
    let nodes = &piece.mesh.nodes;
    if fine.displacement.len() != nodes.len() {
        return Err(SolveError::Numerical(
            "the displacements of the fine model do not fit its mesh.".into(),
        ));
    }
    let length = |u: &Point| dot3(*u, *u).sqrt();
    let reader = Reader::new(full.mesh);
    let mut stress = Compared {
        full: None,
        fine: None,
    };
    let mut moved = stress;
    let raise = |best: &mut Option<AtPlace>, value: f64, position: Point, node: Option<usize>| {
        if best.is_none_or(|b| value > b.value) {
            *best = Some(AtPlace {
                value,
                position,
                node,
            });
        }
    };
    let mut safety_full = Lowest::default();
    let mut safety_fine = Lowest::default();
    // The full run's element size at each fine node.
    let mut element_size: Vec<Option<f64>> = Vec::with_capacity(nodes.len());
    for (n, p) in nodes.iter().enumerate() {
        raise(&mut stress.fine, von_mises(&fine.stress[n]), *p, Some(n));
        safety_fine.read(&fine.stress[n], fine.von_mises[n], strengths, *p, Some(n));
        raise(&mut moved.fine, length(&fine.displacement[n]), *p, Some(n));
        let found = reader.read(*p);
        if let Some(at) = &found {
            let tensor = reader.value(at, full.stress);
            let s = von_mises(&tensor);
            let own = reader.nodes(at.element);
            let highest = |f: &dyn Fn(usize) -> f64| own.iter().map(|&i| f(i)).fold(0.0, f64::max);
            let most = highest(&|i| von_mises(&full.stress[i]));
            raise(&mut stress.full, s.min(most), *p, Some(n));
            safety_full.read_in_element(&tensor, own, full.stress, strengths, *p, n);
            let u = length(&reader.value(at, full.displacement));
            let most = highest(&|i| length(&full.displacement[i]));
            raise(&mut moved.full, u.min(most), *p, Some(n));
        }
        element_size.push(found.map(|at| mean_edge(full.mesh, at.element)));
    }
    let own = Reader::new(piece.mesh);
    let size = bounds_of(&full.mesh.nodes).map_or(1.0, |(lo, hi)| {
        (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max)
    });
    let within = |p: &Point, by: f64| {
        (0..3).all(|k| (piece.low[k] + by..=piece.high[k] - by).contains(&p[k]))
    };
    for (n, p) in full.mesh.nodes.iter().enumerate() {
        // On a side of the box a node can belong to material that only touches the box.
        let edge = 1e-6 * size;
        if within(p, edge) || (within(p, -edge) && own.read(*p).is_some()) {
            let s = von_mises(&full.stress[n]);
            raise(&mut stress.full, s, *p, None);
            safety_full.read(&full.stress[n], s, strengths, *p, None);
            raise(&mut moved.full, length(&full.displacement[n]), *p, None);
        }
    }

    // For places beyond the flat sides of the full run's mesh: on the safe side.
    let largest_size = element_size
        .iter()
        .flatten()
        .fold(0.0, |m: f64, v| m.max(*v));
    let ids: Vec<_> = piece.cut_faces.iter().map(|c| c.id).collect();
    let cut = cut_face_nodes(piece.mesh, &ids)?;
    let near = |n: usize| -> NearCut {
        if cut.binary_search(&n).is_ok() {
            return NearCut::OnCut;
        }
        let limit = element_size[n].unwrap_or(largest_size);
        let close = cut.iter().any(|&c| {
            let d: Point = std::array::from_fn(|k| nodes[c][k] - nodes[n][k]);
            dot3(d, d) < limit * limit
        });
        if close {
            NearCut::NextToCut
        } else {
            NearCut::Away
        }
    };
    let highest = stress.fine.and_then(|h| h.node);
    let mut order: Vec<usize> = (0..nodes.len()).collect();
    let vm: Vec<f64> = fine.stress.iter().map(von_mises).collect();
    order.sort_by(|a, b| vm[*b].total_cmp(&vm[*a]));
    let away = order.into_iter().find(|&n| near(n) == NearCut::Away);

    let lowest_factor_of_safety = (FosCriterion::ALL.into_iter().enumerate())
        .map(|(k, criterion)| {
            let values = criterion.check(strengths).map(|()| Compared {
                full: safety_full.0[k],
                fine: safety_fine.0[k],
            });
            // A value without a limit has no place.
            let place = (values.as_ref().ok())
                .and_then(|c| c.fine)
                .filter(|a| a.value.is_finite())
                .and_then(|a| a.node);
            SafetyRow {
                criterion,
                values,
                lowest_is: place.map_or(NearCut::Away, near),
            }
        })
        .collect();
    Ok(AreaNumbers {
        lowest_factor_of_safety,
        highest_stress: stress,
        largest_displacement: moved,
        highest_stress_is: highest.map_or(NearCut::Away, near),
        highest_stress_away_from_cut: away.map(|n| AtPlace {
            value: vm[n],
            position: nodes[n],
            node: Some(n),
        }),
    })
}

/// The lowest factor of safety by each criterion of [`FosCriterion::ALL`] and its place; `None`
/// for one that the material does not allow.
#[derive(Default)]
struct Lowest([Option<AtPlace>; FosCriterion::ALL.len()]);

impl Lowest {
    fn read(
        &mut self,
        stress: &[f64; 6],
        von_mises: f64,
        strengths: &Strengths,
        position: Point,
        node: Option<usize>,
    ) {
        let principal = principal_stresses(stress);
        for (criterion, best) in FosCriterion::ALL.into_iter().zip(&mut self.0) {
            let Ok(value) = criterion.factor_of_safety_from(principal, von_mises, strengths) else {
                continue;
            };
            if best.is_none_or(|b| value < b.value) {
                *best = Some(AtPlace {
                    value,
                    position,
                    node,
                });
            }
        }
    }

    /// Reads a value interpolated in an element with the nodes `own`: never lower than the
    /// lowest value at those nodes (`field`: the stress at every node of the mesh).
    fn read_in_element(
        &mut self,
        stress: &[f64; 6],
        own: &[usize],
        field: &[[f64; 6]],
        strengths: &Strengths,
        position: Point,
        node: usize,
    ) {
        let factor = |criterion: FosCriterion, s: &[f64; 6]| {
            criterion.factor_of_safety_from(principal_stresses(s), von_mises(s), strengths)
        };
        for (criterion, best) in FosCriterion::ALL.into_iter().zip(&mut self.0) {
            let lower = |v: f64| best.is_none_or(|b| v < b.value);
            let Ok(read) = factor(criterion, stress) else {
                continue;
            };
            if !lower(read) {
                continue;
            }
            let least = (own.iter())
                .filter_map(|&i| factor(criterion, &field[i]).ok())
                .fold(f64::INFINITY, f64::min);
            let value = read.max(least);
            if lower(value) {
                *best = Some(AtPlace {
                    value,
                    position,
                    node: Some(node),
                });
            }
        }
    }
}

pub(crate) fn mean_edge(mesh: &FeMesh, element: usize) -> f64 {
    let t = mesh.tets[element];
    let length = |[a, b]: &[usize; 2]| {
        let (a, b) = (mesh.nodes[t[*a]], mesh.nodes[t[*b]]);
        let d: Point = std::array::from_fn(|k| a[k] - b[k]);
        dot3(d, d).sqrt()
    };
    TET_EDGES.iter().map(length).sum::<f64>() / TET_EDGES.len() as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_covered_area_decides() {
        let parts = vec![(0.5, 4.0), (0.1, 90.0), (0.3, 6.0)];
        assert_eq!(within(parts.clone(), 90.0), 0.1);
        assert_eq!(within(parts.clone(), 95.0), 0.3);
        assert_eq!(within(parts.clone(), 97.0), 0.5);
        // Round-off in the sum of the areas.
        assert_eq!(within(parts, 100.0 + 1e-12), 0.5);
        assert_eq!(within(Vec::new(), 0.0), 0.0);
    }
}
