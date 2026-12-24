//! The one way to run a study, with or without adaptive meshing ([`run`]): the app, the
//! command line, MCP, the report and the design study all call it, so a study with
//! adaptive meshing on is never run without it by accident.
//!
//! Adaptive meshing (docs/UI.md, "0.9.3 — owner decisions 2026-12-21", part 1): solve,
//! estimate the error ([`crate::error_estimate`]), work out the element size each area
//! needs (`sizes`), mesh again, solve again. Every run starts from the study's own mesh
//! settings, so the same input gives the same answer. It stops at the target overall
//! error, at the pass limit, at the node limit (no mesh with more nodes is solved), or when
//! a finer mesh does not help; [`AdaptiveOutcome`] says which. Places where the stress does
//! not settle are found (`sharp`), reported, no longer refined and left out of the target.
//! So are, from the first pass on, the edges of joints and the areas at connectors
//! ([`outside_the_target`]); the other elements at a tied joint count and are refined.
//!
//! Shells work the same way, alone and beside solids ([`crate::thin::estimate`]; the places on them
//! are in `sheets`). The areas at their joints are left out too. Beams have no estimate and keep their
//! elements; [`AdaptiveOutcome::beams_left_out`] says so.
//!
//! The solve of each pass is exactly the solve of a normal run on that mesh.

pub(crate) mod sharp;
mod sheets;
mod sizes;

use std::sync::Arc;
use std::time::Instant;

use simplesim_core::adaptive::{
    AdaptiveOutcome, AdaptivePass, AdaptiveStop, NoGain, SizeField, StudyMesher,
};
use simplesim_core::assembly_results::{AreaCause, UnreliableArea};
use simplesim_core::error_estimate::{ErrorEstimate, raised_percent};
use simplesim_core::run::{FeMesh, Point, RunControl, RunResults, Stage, bounds_of};
use simplesim_core::{AdaptiveSettings, Project, StudyId};

use crate::RunError;
use crate::study::run_once;

/// An error that did not fall by at least this share did not improve.
const NO_BETTER: f64 = 0.97;
/// What the next pass aims at when the target is met but the mesh could hide an error, as a share of the
/// present error.
const LOOK_AGAIN: f64 = 0.6;
/// An estimate counts as too small when the next pass shows this many times its energy: 1.25 times the
/// error, the band of docs/BENCHMARKS.md, section 18.
const TRUSTED: f64 = 1.25 * 1.25;
/// How often a mesh that came out above the node limit is made again, coarser.
const TRIES: usize = 4;
/// A next mesh must have room for at least this many times the present nodes.
const ROOM: f64 = 1.1;

/// Runs a study (3D or 2D) the way its mesh settings say: once, or with adaptive meshing
/// when that is on. `mesher` is `simplesim_mesh::GmshMesher` everywhere in the program.
/// The results of an adaptive run are those of its last pass, with the table of passes in
/// [`RunResults::adaptive`]. Progress names the pass ([`simplesim_core::run::Progress`]);
/// Cancel works in every pass and gives [`RunError::Cancelled`].
pub fn run(
    project: &Project,
    study: StudyId,
    mesher: &dyn StudyMesher,
    control: &RunControl,
) -> Result<RunResults, RunError> {
    let settings = settings_of(project, study);
    match settings {
        None => run_once(project, study, mesher, None, &mut |_| Ok(()), control),
        Some(a) => run_adaptive(project, study, mesher, &a, control),
    }
}

/// How [`run_once`]'s mesh check refused a mesh.
fn too_many(nodes: usize, limit: u64) -> String {
    format!("{nodes} nodes, more than the limit of {limit}")
}

/// The adaptive meshing settings of a study, if it is on.
pub(crate) fn settings_of(project: &Project, study: StudyId) -> Option<AdaptiveSettings> {
    let s = project.study(study)?;
    project.mesh_cell(s.mesh_cell)?.settings.adaptive
}

/// The adaptive run: see the module's text.
fn run_adaptive(
    project: &Project,
    study: StudyId,
    mesher: &dyn StudyMesher,
    settings: &AdaptiveSettings,
    control: &RunControl,
) -> Result<RunResults, RunError> {
    let s = project.study(study).ok_or(RunError::NoStudy)?;
    let mesh_settings = &project
        .mesh_cell(s.mesh_cell)
        .ok_or(RunError::NoStudy)?
        .settings;
    if let Some(problem) = settings.problems().into_iter().next() {
        return Err(RunError::Adaptive(format!(
            "The mesh settings need a change: {problem}."
        )));
    }
    let held = sharp::Held::of(project, s);
    let limit = settings.max_nodes;
    let say_pass = |pass: u32| {
        control.update(|p| {
            *p = simplesim_core::run::Progress {
                stage: Stage::Meshing,
                pass: Some((pass, settings.max_passes)),
                ..Default::default()
            };
        });
    };

    // The first pass: the study's own mesh, never changed to fit the limit.
    say_pass(1);
    let mut started = Instant::now();
    let mut refused = None;
    let mut results = run_once(
        project,
        study,
        mesher,
        None,
        &mut |m| within(m, limit, &mut refused),
        control,
    )
    .map_err(|e| match refused {
        Some(nodes) => RunError::Adaptive(format!(
            "The first mesh has {}. Nothing was solved. Make the element size larger, raise \
             the node limit, or turn off \"Improve the mesh automatically\".",
            too_many(nodes, limit)
        )),
        None => e,
    })?;

    let mut passes: Vec<AdaptivePass> = Vec::new();
    let mut traces: Vec<sharp::Trace> = Vec::new();
    let mut zones: Vec<sharp::Zone> = Vec::new();
    let mut held_by_min_size = None;
    let mut fitted_to_limit = false;
    let mut left_out;
    let mut areas_left_out = false;
    let mut hidden = Hidden::default();
    let stop = loop {
        let pass = passes.len() as u32 + 1;
        hidden.look(&mut results);
        let mesh = Arc::clone(&results.mesh);
        // The estimate belongs to every successful solve; without it nothing can be said.
        let Some(est) = results.error_estimate.as_ref() else {
            left_out = Vec::new();
            break AdaptiveStop::NoImprovement {
                why: NoGain::NoEstimate,
            };
        };
        let diagonal = bounds_of(&mesh.nodes).map_or(0.0, |(a, b)| sizes::distance(a, b));
        let h = sizes::element_sizes(&mesh);
        let now = sharp::trace(&mesh, &held, &results.von_mises, est, &h);
        let highest = results.von_mises.iter().copied().fold(0.0, f64::max);
        sharp::find(
            &mesh,
            &now,
            &traces,
            &mut zones,
            settings.target_percent,
            highest,
            diagonal,
        );
        sharp::move_marks(&now, &mut zones);
        left_out = sharp::left_out(&mesh, &zones, diagonal);
        let corners_only = left_out.clone();
        for (_, elements) in outside_the_target(&results) {
            for e in elements {
                if let Some(out) = left_out.get_mut(e) {
                    *out = true;
                }
            }
        }
        areas_left_out = left_out.iter().any(|out| !out);
        if !areas_left_out {
            // The mesh is too coarse to tell these areas from the rest: all of it counts
            // (an error of 0 % would be false) and becomes finer.
            left_out = corners_only.clone();
        }
        traces.push(now);
        passes.push(numbers(
            pass,
            &results,
            est,
            &left_out,
            started.elapsed().as_secs_f64(),
        ));
        let error = passes.last().map_or(0.0, |p| p.error_percent);
        let reached = error <= settings.target_percent;
        let room = ROOM * mesh.nodes.len() as f64 <= limit as f64;
        // Large elements at the edge of a curved sheet can hide an error; the next pass shows it.
        if reached && !(pass == 1 && hidden.possible && settings.max_passes > 1 && room) {
            break AdaptiveStop::TargetReached;
        }
        let target_percent = if reached {
            LOOK_AGAIN * error
        } else {
            settings.target_percent
        };
        if pass >= settings.max_passes {
            break AdaptiveStop::PassLimit;
        }
        if fitted_to_limit || ROOM * mesh.nodes.len() as f64 > limit as f64 {
            break AdaptiveStop::NodeLimit;
        }
        if let [.., a, b, c] = passes.as_slice()
            && b.error_percent > NO_BETTER * a.error_percent
            && c.error_percent > NO_BETTER * b.error_percent
        {
            break AdaptiveStop::NoImprovement {
                why: NoGain::ErrorStays,
            };
        }
        // What is left out only because of a joint of a sheet may become finer.
        let mut follows = vec![false; left_out.len()];
        if areas_left_out {
            let mut keeps = corners_only.clone();
            for (area, elements) in outside_the_target(&results) {
                let to = if shrinks(area) {
                    &mut follows
                } else {
                    &mut keeps
                };
                elements.for_each(|e| to[e] = true);
            }
            (follows.iter_mut().zip(&keeps)).for_each(|(f, k)| *f &= !k);
        }
        let keeps: Vec<bool> = (left_out.iter().zip(&follows))
            .map(|(out, follows)| *out && !follows)
            .collect();
        let plan = sizes::plan(
            &mesh,
            est,
            &sizes::Limits {
                target_percent,
                max_nodes: limit as f64,
                min_size: mesh_settings.min_size,
                left_out: &keeps,
                follows: &follows,
            },
        );
        let Some(plan) = plan.filter(|p| !reached || p.error_ratio <= NO_BETTER) else {
            if reached {
                break AdaptiveStop::TargetReached;
            }
            break AdaptiveStop::NoImprovement {
                why: NoGain::NothingLeft,
            };
        };
        let too_small = mesh_settings.min_size.filter(|_| plan.held_by_min_size);
        if plan.error_ratio > NO_BETTER && plan.limited_by_nodes {
            break AdaptiveStop::NodeLimit;
        }
        if plan.error_ratio > NO_BETTER {
            break AdaptiveStop::NoImprovement {
                why: too_small.map_or(NoGain::NothingLeft, NoGain::SmallestSize),
            };
        }
        held_by_min_size = held_by_min_size.or(too_small);
        fitted_to_limit = plan.limited_by_nodes;

        // The next pass.
        say_pass(pass + 1);
        started = Instant::now();
        let mut field = SizeField {
            mesh: Arc::clone(&mesh),
            node_size: plan.node_size,
            coarsest: sizes::COARSEST,
        };
        let dimensions = if mesh.is_2d() { 2.0 } else { 3.0 };
        let mut next = Err(RunError::Cancelled);
        let mut refused = None;
        for _ in 0..TRIES {
            refused = None;
            next = run_once(
                project,
                study,
                mesher,
                Some(&field),
                &mut |m| within(m, limit, &mut refused),
                control,
            );
            let Some(nodes) = refused else { break };
            // Above the limit: the same sizes, all larger by what the count says.
            fitted_to_limit = true;
            let larger = (1.15 * nodes as f64 / limit as f64).powf(1.0 / dimensions);
            for v in &mut field.node_size {
                *v *= larger;
            }
        }
        match next {
            Ok(r) => results = r,
            Err(RunError::Cancelled) => return Err(RunError::Cancelled),
            // A second look at a mesh that met the target, which has no room.
            Err(_) if refused.is_some() && reached => break AdaptiveStop::TargetReached,
            Err(_) if refused.is_some() => break AdaptiveStop::NodeLimit,
            Err(e) => {
                break AdaptiveStop::PassFailed {
                    pass: pass + 1,
                    why: e.to_string(),
                };
            }
        }
        if control.is_cancelled() {
            return Err(RunError::Cancelled);
        }
    };

    let mut sharp_corners: Vec<_> = zones.iter().map(|z| z.corner.clone()).collect();
    if let (Some(last), Some((now, before))) = (passes.last(), traces.split_last())
        && last.peak_error_percent > settings.target_percent
    {
        sharp_corners.extend(sharp::by_shape(
            &results.mesh,
            now,
            before,
            &zones,
            last.max_von_mises_elsewhere_at,
        ));
    }
    let sharp_corners = sharp::merged(sharp_corners);
    let left_out_areas = outside_the_target(&results)
        .filter(|_| areas_left_out)
        .map(|(a, _)| a.text.clone())
        .collect();
    control.update(|p| {
        p.stage = Stage::Done;
        p.fraction = 1.0;
    });
    results.adaptive = Some(Box::new(AdaptiveOutcome {
        settings: *settings,
        passes,
        stop,
        sharp_corners,
        left_out: left_out
            .iter()
            .enumerate()
            .filter_map(|(e, &out)| out.then_some(e))
            .collect(),
        left_out_areas,
        held_by_min_size,
        beams_left_out: results.mesh.beams.elements.len(),
    }));
    Ok(results)
}

/// The areas of a study with several parts or connectors that the target error does not
/// count: the edges of joints and the areas at connectors (docs/UI.md, 0.9.4). Tied joints
/// themselves stay in: a finer mesh makes the stress there better. That is not so for joints with a
/// sheet or beams: those are along the edge of a sheet, and the stress near them is that of the
/// joint's model.
fn outside_the_target(
    results: &RunResults,
) -> impl Iterator<Item = (&UnreliableArea, impl Iterator<Item = usize>)> {
    let areas = results.assembly.iter().flat_map(|a| &a.unreliable);
    let counts = |a: &&UnreliableArea| matches!(a.cause, AreaCause::TiedJoint(_)) && !shrinks(a);
    areas.filter(move |a| !counts(a)).map(|a| {
        // Numbered as in the error estimate.
        let shells = a.shells.iter().map(|e| results.mesh.shell_number(*e));
        (a, a.elements.iter().copied().chain(shells))
    })
}

/// Whether an area is as large as the distance over which its joint disturbs the stress, or as the
/// elements there if those are larger: the area at a joint with a sheet. Finer elements then
/// make it smaller, so they are not held. With held ones a coarse first mesh would keep whole layers
/// round the joint, and what counts beside them, as coarse as they are.
fn shrinks(area: &UnreliableArea) -> bool {
    !area.shells.is_empty()
}

/// The error of curved sheets that the estimate of a coarse mesh does not see.
///
/// Where such a sheet is held, or pushed at its edge, it bends in a narrow band. Elements that are clearly larger than
/// the band have smooth stresses all the same, so the estimate finds little: 26 % where 56 % is true, on a thin tube. The
/// energy of the next, finer mesh shows it. For the same loads the energy of the exact solution is that of a
/// mesh and its error, U + ‖e‖² (the solution on a mesh is the best one in the energy norm). So for two
/// meshes ‖e₁‖² = U₂ − U₁ + ‖e₂‖², and if the first estimate was q times too small as an energy, the second one is raised as
/// much: it has seen no more of the band than its elements can show. That is on the safe side.
#[derive(Default)]
struct Hidden {
    /// The present mesh could hide such an error.
    possible: bool,
    /// Energy and squared error of the pass before, as estimated, if it could.
    before: Option<(f64, f64)>,
}

impl Hidden {
    /// Looks at the results of a pass, and raises their error if that of the pass before was too small.
    fn look(&mut self, r: &mut RunResults) {
        self.possible = r.thin.as_ref().is_some_and(|t| t.coarse_edges);
        let Some(est) = r.error_estimate.as_mut() else {
            return;
        };
        let energy: f64 = est.element_energy.iter().sum();
        let error: f64 = est.element_error_energy.iter().sum();
        let before = self.before.replace((energy, error));
        if let Some((u, e)) = before
            && e > 0.0
        {
            // With given movements in place of loads the energy falls instead.
            let more = ((energy - u).abs() + error) / e;
            if more > TRUSTED {
                est.raise(more);
                for p in r.assembly.iter_mut().flat_map(|a| &mut a.parts) {
                    p.error_percent = p.error_percent.map(|p| raised_percent(p, more));
                }
            }
        }
        if !self.possible {
            self.before = None;
        }
    }
}

/// The mesh check of a pass: refuses a mesh above the node limit and remembers its count.
fn within(mesh: &FeMesh, limit: u64, refused: &mut Option<usize>) -> Result<(), String> {
    let nodes = mesh.nodes.len();
    if nodes as u64 > limit {
        *refused = Some(nodes);
        return Err(too_many(nodes, limit));
    }
    Ok(())
}

/// The largest value over the nodes that `counts` accepts, and its node.
fn highest(values: &[f64], counts: impl Fn(usize) -> bool) -> Option<(f64, usize)> {
    let mut best: Option<(f64, usize)> = None;
    for (n, &v) in values.iter().enumerate() {
        if counts(n) && best.is_none_or(|(b, _)| v > b) {
            best = Some((v, n));
        }
    }
    best
}

/// One row of the table of passes.
fn numbers(
    pass: u32,
    r: &RunResults,
    est: &ErrorEstimate,
    left_out: &[bool],
    seconds: f64,
) -> AdaptivePass {
    let mesh = &r.mesh;
    let out = |e: usize| left_out.get(e).copied().unwrap_or(false);
    // Nodes of the left-out elements: "elsewhere" is every other node.
    let mut in_zone = vec![false; mesh.nodes.len()];
    let (mut error, mut total, mut volume_out) = (0.0, 0.0, 0.0);
    // Not the beams: they have no estimate.
    for e in 0..est.element_error_energy.len() {
        if out(e) {
            volume_out += est.element_volume[e];
            for n in all_nodes(mesh, e) {
                in_zone[n] = true;
            }
        } else {
            error += est.element_error_energy[e];
            total += est.element_error_energy[e] + est.element_energy[e];
        }
    }
    let volume: f64 = est.element_volume.iter().sum();
    let percent = |part: f64, whole: f64| {
        if whole > 0.0 {
            100.0 * (part / whole).sqrt()
        } else {
            0.0
        }
    };
    let any = volume_out > 0.0;
    let top = highest(&r.von_mises, |_| true).unwrap_or((0.0, 0));
    let elsewhere = if any {
        highest(&r.von_mises, |n| !in_zone[n]).unwrap_or(top)
    } else {
        top
    };
    // The error at the highest stress of what has an estimate: not a node of a beam.
    let on_beam = |n: usize| mesh.beams.frames.iter().any(|f| f.nodes.contains(&n));
    let peak = if on_beam(elsewhere.1) {
        highest(&r.von_mises, |n| !in_zone[n] && !on_beam(n)).unwrap_or(elsewhere)
    } else {
        elsewhere
    };
    let at = |n: usize| -> Point { mesh.nodes.get(n).copied().unwrap_or([0.0; 3]) };
    AdaptivePass {
        pass,
        nodes: mesh.nodes.len(),
        elements: mesh.element_count(),
        equations: mesh.equation_count(),
        error_percent: if any {
            percent(error, total)
        } else {
            est.overall_percent
        },
        error_percent_all: est.overall_percent,
        left_out_percent: if volume > 0.0 {
            100.0 * volume_out / volume
        } else {
            0.0
        },
        max_von_mises: top.0,
        max_von_mises_at: at(top.1),
        max_von_mises_elsewhere: elsewhere.0,
        max_von_mises_elsewhere_at: at(elsewhere.1),
        peak_error_percent: error_at_node(mesh, est, peak.1),
        max_displacement: r.displacement_magnitude().into_iter().fold(0.0, f64::max),
        seconds,
    }
}

/// The nodes of element `e`, mid-edge nodes too.
fn all_nodes(mesh: &FeMesh, e: usize) -> impl Iterator<Item = usize> + '_ {
    let mid: &[usize] = if mesh.is_2d() {
        mesh.tri_mid.get(e).map_or(&[], |m| m.as_slice())
    } else if let Some(shell) = e.checked_sub(mesh.tets.len()) {
        mesh.shells.tri_mid.get(shell).map_or(&[], |m| m.as_slice())
    } else {
        mesh.mid.get(e).map_or(&[], |m| m.as_slice())
    };
    sizes::corners(mesh, e).iter().chain(mid).copied()
}

/// The estimated error (%) at a node, relative to the stress there: ZZ's relative error
/// √(Σ‖e‖² / Σ(‖u‖² + ‖e‖²)) over the elements that use the node. (The plotted element
/// percentage is relative to the stress level of the whole part instead.)
fn error_at_node(mesh: &FeMesh, est: &ErrorEstimate, node: usize) -> f64 {
    let (mut error, mut total) = (0.0, 0.0);
    for e in 0..est.element_error_energy.len() {
        if all_nodes(mesh, e).any(|n| n == node) {
            error += est.element_error_energy[e];
            total += est.element_error_energy[e] + est.element_energy[e];
        }
    }
    if total > 0.0 {
        100.0 * (error / total).sqrt()
    } else {
        0.0
    }
}
