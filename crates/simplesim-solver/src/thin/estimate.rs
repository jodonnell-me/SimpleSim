//! The error estimate of shells (0.9.6, issue #369): the energies that
//! [`simplesim_core::error_estimate::ErrorEstimate`] is made of, for every shell element.
//!
//! **A guide only: nothing here changes a result.**
//!
//! # The error of a sheet
//! It is that of a solid, taken over the thickness (O. C. Zienkiewicz, J. Z. Zhu, Int. J. Numer.
//! Meth. Eng. 24 (1987) 337–357; for plates "Error estimates and adaptive refinement for plate
//! bending problems", same journal 28 (1989) 2839–2853 — both **to be checked**):
//!
//! ```text
//!   ‖e‖²_K = ∫_K (σ* − σ_h)ᵀ D⁻¹ (σ* − σ_h) dV
//! ```
//!
//! with σ_h the stresses of the element itself, σ* better ones that are recovered from the
//! elements around, and D the elasticity of the shell model (no stress across the sheet, κ G for the
//! transverse shear). Three Gauss points through the thickness and six over the area are used. So
//! pull, bending and shear all count, and **both sides of the sheet**: bending alone leaves the
//! middle without stress, but not the points at 77 % of the way to the top and to the bottom.
//!
//! # The better stresses
//! By patch recovery, as for solids and flat elements (`crate::error_estimate`): round each corner
//! node a polynomial is fitted to the stresses at three points inside the elements there; every node
//! of these elements takes its value, with the weighted mean of all patches that reach it.
//! Quadratic with six nodes, linear with three.
//!
//! What is different on a sheet:
//! * **Patches end where the sheet does.** A patch only has elements of one smooth sheet with one
//!   thickness: the groups of [`ShellResult::value_of`]. Over a fold, a step of the thickness or a
//!   T-joint nothing is averaged, as the real stress jumps there. Joints are between nodes of
//!   different sheets, so nothing is averaged over them either.
//! * **The sheet may be curved.** Stresses are compared in axes that follow it: from one point
//!   to another they are turned the shortest way from one normal to the other. The hoop stress
//!   of a tube then stays the same number all round, and gives no error. The place of a point in a
//!   patch is its direction from the middle in the tangent plane there, at its true distance.
//!
//! # Edges
//! A thin sheet has a layer at its edges that elements larger than the thickness cannot follow, and
//! that this recovery does not see. [`super::rims`] adds its energy.
//!
//! # What is left out
//! **Beams.** Their elements are exact for the loads between their nodes, but not for everything (a
//! curved line of straight pieces), so they have no estimate, and are not counted as exact:
//! [`simplesim_core::error_estimate::ErrorEstimate::beams_left_out`] says so.

use super::Thin;
use super::middles::Moved;
use super::rims::{self, AtRim, Rim};
use crate::coupling::cross;
use crate::error_estimate::{quadratic_basis, solve_small};
use crate::shell::Shell;
use crate::shell::estimate::{
    Compliance, HEIGHTS, Inside, Layer, SAMPLES, from_samples, node_place, turned,
};
use crate::solve::{CANCEL_STRIDE, SolveError, check_cancel};
use crate::surface::{add_scaled, dot, norm, sub};
use simplesim_core::run::{FeMesh, Point, RunControl, RunResults};
use simplesim_core::thin_results::ShellResult;
use simplesim_core::{Project, StudyId};
use std::collections::BTreeMap;

/// Values at a point: a [`Layer`] at each of the three heights.
const C: usize = 15;
type Values = [f64; C];

/// Points for the energies over the area of an element.
const AREA: usize = 6;

/// The stresses inside one element.
struct Own {
    /// At [`SAMPLES`].
    samples: [Inside; 3],
    /// At the points of [`Shell::estimate_rule`].
    area: [Inside; AREA],
    /// Its place in [`Stresses::materials`].
    material: usize,
}

/// The stresses inside all shell elements of a solved study.
#[derive(Default)]
pub(crate) struct Stresses {
    elements: Vec<Own>,
    /// The middles and normals of elements near folds (`middles`).
    moved: Moved,
    /// The thickness of the elements in wedges ([`super::wedges`]).
    thick: BTreeMap<usize, f64>,
    materials: Vec<Compliance>,
    /// The edges with a thin layer; see `super::rims`.
    pub rims: Vec<Rim>,
}

/// The energies of the shell elements, in order (N·mm and mm³).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Energies {
    pub error: Vec<f64>,
    pub energy: Vec<f64>,
    pub volume: Vec<f64>,
    /// See [`simplesim_core::error_estimate::ErrorEstimate::in_edge_layer`], by the number of the shell element.
    pub in_edge_layer: BTreeMap<usize, f64>,
}

impl Stresses {
    /// None yet, for the shells of a study.
    pub fn of(thin: &Thin) -> Self {
        Self {
            moved: thin.middles.moved.clone(),
            thick: (thin.wedges.thick.iter()).map(|(e, x)| (*e, x.0)).collect(),
            ..Self::default()
        }
    }

    /// Takes those of the next element, in the state `movements`. `part`: the place of its part
    /// among the shells.
    pub fn add(&mut self, shell: &Shell, movements: &[f64], part: usize) -> Result<(), SolveError> {
        let wrong = || SolveError::Numerical("the error of a shell cannot be estimated.".into());
        while self.materials.len() <= part {
            self.materials.push(shell.compliance().ok_or_else(wrong)?);
        }
        let mut at = SAMPLES.to_vec();
        at.extend(Shell::estimate_rule().map(|(p, _)| p));
        let inside = shell.inside(movements, &at).map_err(|_| wrong())?;
        let (samples, area) = inside.split_at(SAMPLES.len());
        self.elements.push(Own {
            samples: samples.try_into().map_err(|_| wrong())?,
            area: area.try_into().map_err(|_| wrong())?,
            material: part,
        });
        Ok(())
    }

    /// The estimate, with the smooth sheets that the results have (`shells`, for the parts in
    /// order of the mesh).
    pub fn estimate(
        &self,
        mesh: &FeMesh,
        shells: &[ShellResult],
        control: &RunControl,
    ) -> Result<Energies, SolveError> {
        let places = Places::of(mesh, shells, &self.moved)?;
        let better = self.recover(mesh, &places, control)?;
        let nodes = places.per_element;
        let mut out = self.energies(control, |e, l, p| {
            let own = &places.of[nodes * e..nodes * (e + 1)];
            let mut out = [0.0; C];
            for (i, h) in shape(nodes, l).into_iter().enumerate().take(nodes) {
                let place = &places.all[own[i]];
                let there = seen_from(&better[own[i]], &place.axes, &p.axes);
                (0..C).for_each(|k| out[k] += h * there[k]);
            }
            out
        })?;
        let of = |e: usize| {
            let own = &self.elements[e];
            let face = || mesh.shells.face_of(e).map_or(0.0, |f| f.thickness);
            let thickness = self.thick.get(&e).copied().unwrap_or_else(face);
            AtRim {
                samples: &own.samples,
                compliance: &self.materials[own.material],
                thickness,
                area: out.volume[e] / thickness,
            }
        };
        out.in_edge_layer = rims::add(&self.rims, nodes == 6, of, &mut out.error);
        Ok(out)
    }

    /// The energies of the difference to `better`, which gives the stresses at a point of an element
    /// in the point's axes.
    fn energies(
        &self,
        control: &RunControl,
        better: impl Fn(usize, [f64; 2], &Inside) -> Values,
    ) -> Result<Energies, SolveError> {
        let rule: Vec<([f64; 2], f64)> = Shell::estimate_rule().collect();
        let mut out = Energies::default();
        for (e, own) in self.elements.iter().enumerate() {
            if e % CANCEL_STRIDE == 0 {
                check_cancel(control)?;
            }
            let c = &self.materials[own.material];
            let (mut error, mut energy, mut volume) = (0.0, 0.0, 0.0);
            for ((l, w), p) in rule.iter().zip(&own.area) {
                let want = better(e, *l, p);
                for (h, have) in p.layers.iter().enumerate() {
                    let off: Layer = std::array::from_fn(|k| want[5 * h + k] - have[k]);
                    let v = w * p.volumes[h];
                    error += v * c.energy(&off);
                    energy += v * c.energy(have);
                    volume += v;
                }
            }
            out.error.push(error);
            out.energy.push(energy);
            out.volume.push(volume);
        }
        Ok(out)
    }

    /// The recovered stresses at every place, in its own axes; see the text of this file.
    fn recover(
        &self,
        mesh: &FeMesh,
        places: &Places,
        control: &RunControl,
    ) -> Result<Vec<Values>, SolveError> {
        let nodes = places.per_element;
        let terms = if nodes == 6 { 6 } else { 3 };
        // The elements that have a place as a corner.
        let mut round: Vec<Vec<usize>> = vec![Vec::new(); places.all.len()];
        for e in 0..mesh.shells.tris.len() {
            for p in &places.of[nodes * e..nodes * e + 3] {
                round[*p].push(e);
            }
        }
        let identity: [[f64; 10]; 10] =
            std::array::from_fn(|i| std::array::from_fn(|j| if i == j { 1.0 } else { 0.0 }));
        let mut sum = vec![[0.0; C]; places.all.len()];
        let mut weight = vec![0.0_f64; places.all.len()];
        for (v, elements) in round.iter().enumerate() {
            if v % CANCEL_STRIDE == 0 {
                check_cancel(control)?;
            }
            let count = SAMPLES.len() * elements.len();
            // Twice as many points as terms, as for solids. With three nodes the stresses of one
            // element are nearly the same everywhere, so there it goes by the elements.
            let enough = if nodes == 6 {
                count >= 2 * terms
            } else {
                elements.len() > terms
            };
            if !enough {
                continue;
            }
            let centre = &places.all[v];
            let own = || (elements.iter()).flat_map(|e| &self.elements[*e].samples);
            let size = own()
                .map(|s| norm(sub(s.at, centre.at)))
                .fold(0.0, f64::max);
            if !(size > 0.0 && size.is_finite()) {
                continue;
            }
            let basis = |at: Point| {
                let (all, _) = quadratic_basis(2, centre.flat(at, size));
                all
            };
            let mut a = [[0.0; 10]; 10];
            let mut b = [[0.0; C]; 10];
            for s in own() {
                let p = basis(s.at);
                let values = seen_from(
                    &s.layers.concat().try_into().unwrap_or([0.0; C]),
                    &s.axes,
                    &centre.axes,
                );
                for i in 0..terms {
                    (0..terms).for_each(|j| a[i][j] += p[i] * p[j]);
                    (0..C).for_each(|k| b[i][k] += p[i] * values[k]);
                }
            }
            let (Some(factors), Some(inverse)) =
                (solve_small(terms, a, b), solve_small(terms, a, identity))
            else {
                continue;
            };
            let mut touched: Vec<usize> = (elements.iter())
                .flat_map(|e| places.of[nodes * e..nodes * (e + 1)].iter().copied())
                .collect();
            touched.sort_unstable();
            touched.dedup();
            for i in touched {
                let place = &places.all[i];
                let p = basis(place.at);
                // The variance of the fitted value: see `crate::error_estimate`.
                let spread: f64 = (0..terms)
                    .map(|i| p[i] * (0..terms).map(|j| inverse[i][j] * p[j]).sum::<f64>())
                    .sum();
                let w = 1.0 / spread.max(1.0 / count as f64);
                let fitted: Values =
                    std::array::from_fn(|k| (0..terms).map(|i| p[i] * factors[i][k]).sum());
                let there = seen_from(&fitted, &centre.axes, &place.axes);
                (0..C).for_each(|k| sum[i][k] += w * there[k]);
                weight[i] += w;
            }
        }
        // A place that no patch reaches: the mean of its own elements.
        let missing: Vec<bool> = weight.iter().map(|w| *w <= 0.0).collect();
        for (e, own) in self.elements.iter().enumerate() {
            for (i, at) in places.of[nodes * e..nodes * (e + 1)].iter().enumerate() {
                if !missing[*at] {
                    continue;
                }
                for (share, s) in from_samples(node_place(i)).into_iter().zip(&own.samples) {
                    let values = s.layers.concat().try_into().unwrap_or([0.0; C]);
                    let there = seen_from(&values, &s.axes, &places.all[*at].axes);
                    (0..C).for_each(|k| sum[*at][k] += share * there[k]);
                }
                weight[*at] += 1.0;
            }
        }
        for (v, w) in sum.iter_mut().zip(&weight) {
            if *w > 0.0 {
                v.iter_mut().for_each(|x| *x /= w);
            }
        }
        Ok(sum)
    }
}

/// A node as part of one smooth sheet.
struct Place {
    /// In the middle of the sheet.
    at: Point,
    axes: [Point; 3],
}

impl Place {
    /// Where a point is in the tangent plane, over `size`: see the text of this file.
    fn flat(&self, x: Point, size: f64) -> [f64; 3] {
        let d = sub(x, self.at);
        let (a, b) = (dot(d, self.axes[0]), dot(d, self.axes[1]));
        let along = a.hypot(b);
        if along <= 0.0 {
            return [0.0; 3];
        }
        let by = norm(d) / along / size;
        [a * by, b * by, 0.0]
    }
}

struct Places {
    /// 3 or 6.
    per_element: usize,
    /// For every node of every element its place in `all`.
    of: Vec<usize>,
    all: Vec<Place>,
}

impl Places {
    fn of(mesh: &FeMesh, shells: &[ShellResult], moved: &Moved) -> Result<Self, SolveError> {
        let per_element = if mesh.shells.tri_mid.is_empty() { 3 } else { 6 };
        let wrong = || SolveError::Numerical("the results do not belong to this mesh.".into());
        let mut of = vec![usize::MAX; per_element * mesh.shells.tris.len()];
        let mut all: Vec<Option<Place>> = Vec::new();
        for s in shells {
            let first = all.len();
            all.extend(s.values.iter().map(|_| None));
            let own = per_element * s.elements.start..per_element * s.elements.end;
            let own = of.get_mut(own).ok_or_else(wrong)?;
            for ((to, v), i) in own.iter_mut().zip(&s.value_of).zip(0..) {
                *to = first + *v as usize;
                let place = all.get_mut(*to).ok_or_else(wrong)?;
                if place.is_none() {
                    let e = s.elements.start + i / per_element;
                    let k = i % per_element;
                    let (at, normal) = match moved.get(&e) {
                        Some((places, normals)) => (places[k], normals[k]),
                        None => {
                            let middle = mesh.shells.middle_of(e, &mesh.nodes);
                            (middle.ok_or_else(wrong)?[k], mesh.shells.normals_of(e)[k])
                        }
                    };
                    let axes = axes_on(normal);
                    *place = Some(Place { at, axes });
                }
            }
        }
        let all = all.into_iter().collect::<Option<Vec<_>>>();
        let all = all.filter(|a| of.iter().all(|p| *p < a.len()));
        Ok(Self {
            per_element,
            of,
            all: all.ok_or_else(wrong)?,
        })
    }
}

/// Two axes square to a unit normal, and the normal.
fn axes_on(normal: Point) -> [Point; 3] {
    // Away from the axis that the normal is nearest to.
    let k = (0..3).fold(0, |k, i| {
        if normal[i].abs() < normal[k].abs() {
            i
        } else {
            k
        }
    });
    let mut x = [0.0; 3];
    x[k] = 1.0;
    let across = add_scaled(x, -dot(x, normal), normal);
    let first = across.map(|c| c / norm(across));
    [first, cross(normal, first), normal]
}

/// Values in the axes `from` as seen in the axes `to`, once `from` is turned the shortest way so that
/// both normals agree.
fn seen_from(values: &Values, from: &[Point; 3], to: &[Point; 3]) -> Values {
    let axis = cross(from[2], to[2]);
    // Rodrigues' formula with (1 − cos)/sin² = 1/(1 + cos). Sheets do not turn right over
    // within an element or a patch.
    let along = dot(axis, from[0]) / (1.0 + dot(from[2], to[2])).max(1e-6);
    let w = cross(axis, from[0]);
    let cosine = dot(from[2], to[2]);
    let first: Point = std::array::from_fn(|c| cosine * from[0][c] + w[c] + along * axis[c]);
    let (cos, sin) = (dot(first, to[0]), dot(first, to[1]));
    let mut out = [0.0; C];
    let (sets, _) = values.as_chunks::<5>();
    for (to, s) in out.as_chunks_mut::<5>().0.iter_mut().zip(sets) {
        *to = turned(s, cos, sin);
    }
    out
}

/// The shape functions of a triangle with 3 or 6 nodes at (r, s).
fn shape(nodes: usize, [r, s]: [f64; 2]) -> [f64; 6] {
    crate::element2d::shape_2d(nodes, &[1.0 - r - s, r, s]).0
}

/// For checking the estimate of shells against a problem with a known answer: the squared energy
/// norm of the true error of every shell element (N·mm). `exact` gives the exact stress of the
/// shell model (world axes, xx, yy, zz, xy, yz, zx; MPa) for a point in the middle of the sheet and
/// a height above it (mm, towards the top). Its transverse shear stress is that of the
/// model, the mean Q/t. The sum over the elements belongs to the sum of
/// [`simplesim_core::error_estimate::ErrorEstimate::element_error_energy`].
pub fn shell_error_against(
    project: &Project,
    study: StudyId,
    results: &RunResults,
    exact: &dyn Fn(Point, f64) -> [f64; 6],
) -> Result<Vec<f64>, SolveError> {
    let missing = || SolveError::Numerical("the results have no shells.".into());
    let study = project.study(study).ok_or_else(missing)?;
    let rotation = &results.thin.as_ref().ok_or_else(missing)?.rotation;
    let mesh = &results.mesh;
    let thin = Thin::new(project, study, mesh)?;
    let mut u: Vec<f64> = results.displacement.concat();
    u.extend(thin.turning.iter().flat_map(|n| rotation[*n]));
    let control = RunControl::new();
    let mut own = Stresses::of(&thin);
    let mut unused = vec![0.0; u.len()];
    let mut problem = Ok(());
    thin.forces(
        &u,
        &[],
        &mut unused,
        &control,
        |_, shell, state, part, _| {
            if problem.is_ok() {
                problem = own.add(shell, state, part);
            }
        },
    )?;
    problem?;
    let thickness = |e: usize| mesh.shells.face_of(e).map_or(0.0, |f| f.thickness);
    let true_errors = own.energies(&control, |e, _, p| {
        let mut out = [0.0; C];
        for (h, (zeta, _)) in HEIGHTS.into_iter().enumerate() {
            let s = exact(p.at, 0.5 * zeta * thickness(e));
            let tensor = [[s[0], s[3], s[5]], [s[3], s[1], s[4]], [s[5], s[4], s[2]]];
            let along = |i: usize, j: usize| dot(p.axes[i], tensor.map(|row| dot(row, p.axes[j])));
            let own = [
                along(0, 0),
                along(1, 1),
                along(0, 1),
                along(1, 2),
                along(0, 2),
            ];
            out[5 * h..5 * h + 5].copy_from_slice(&own);
        }
        out
    })?;
    Ok(true_errors.error)
}
