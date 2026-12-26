//! Running a whole study: gather inputs from the project, mesh, solve.

use crate::adaptive::settings_of;
use crate::assembly_report;
use crate::solve::{SolveError, SolveInput, SolvedFields};
use simplesim_core::adaptive::{AssemblyToMesh, SizeField, StudyMesher, StudyToMesh};
use simplesim_core::assembly::{self, Connector, ConnectorKind};
use simplesim_core::run::{
    FeMesh, FixtureReaction, MeshPart, OwnReaction, PartKeys, PlaneFrame, Point, RunControl,
    RunResults, Stage, study_inputs_hash,
};
use simplesim_core::{
    FixtureKind, LoadKind, Material, MeshSettings, Part, PartId, Project, Section, SpinAxis,
    StudyId,
};
use std::sync::Arc;
use std::time::Instant;
use thiserror::Error;

/// Why a run did not produce results. The texts are shown to the user.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum RunError {
    /// The study does not exist (or one of its cells is gone).
    #[error("That study no longer exists.")]
    NoStudy,
    /// The study has no part.
    #[error("Pick a part to analyse.")]
    NoPart,
    /// A 2D study has no 2D shape (section).
    #[error("Pick the 2D shape for this study.")]
    NoSection,
    /// The study was started with the wrong kind of mesher (a 3D mesher for a 2D study
    /// or the other way round); a program error, not a user one.
    #[error("{0}")]
    WrongMesher(String),
    /// The study has no material.
    #[error("Pick a material for the part.")]
    NoMaterial,
    /// A frame of beams has no material.
    #[error("Pick a material for the beams.")]
    NoFrameMaterial,
    /// No (unsuppressed) fixtures.
    #[error("There is no fixture. Add a fixture to hold the part in place.")]
    NoFixtures,
    /// No (unsuppressed) loads.
    #[error("There is no load. Add a force or pressure.")]
    NoLoads,
    /// A fixture, load or mesh control is on faces of a part the study does not analyse.
    #[error("{0}")]
    WrongPart(String),
    /// A part is not held, two parts overlap, the joints are out of date, or a connector
    /// cannot be used ([`simplesim_core::assembly::run_problems`]). Holds the full message.
    #[error("{0}")]
    Assembly(String),
    /// The mesher failed.
    #[error("The part could not be meshed: {0}")]
    Mesh(String),
    /// The user pressed Cancel.
    #[error("The run was cancelled.")]
    Cancelled,
    /// The solver failed.
    #[error("{0}")]
    Solve(SolveError),
    /// Adaptive meshing cannot start (its limits do not allow the first mesh, or its
    /// settings are not usable). Holds the full message.
    #[error("{0}")]
    Adaptive(String),
    /// The fine model does not exist (any more).
    #[error("That fine model no longer exists.")]
    NoFineModel,
    /// The area of a fine model could not be cut out or meshed.
    #[error("The area of the fine model could not be meshed: {0}")]
    FineArea(String),
    /// A fine model needs its draft study run at high quality first, and that run did not
    /// finish. The draft results are not used instead. Holds the full message.
    #[error("{0}")]
    HighQualityRun(String),
}

impl From<SolveError> for RunError {
    fn from(e: SolveError) -> Self {
        match e {
            SolveError::Cancelled => RunError::Cancelled,
            SolveError::NoFixtures => RunError::NoFixtures,
            other => RunError::Solve(other),
        }
    }
}

/// Runs a 3D study: finds its part, material, fixtures and loads, makes the mesh with
/// `mesher` (progress 0 to 30 %), solves, and fills in [`RunResults`]. Progress and
/// Cancel go through `control`. A 2D study is refused ([`RunError::WrongMesher`]): use
/// [`run_study_2d`].
pub fn run_study(
    project: &Project,
    study: StudyId,
    mesher: impl FnOnce(&Part, &MeshSettings, &RunControl) -> Result<FeMesh, String>,
    control: &RunControl,
) -> Result<RunResults, RunError> {
    let s = project.study(study).ok_or(RunError::NoStudy)?;
    if s.dimension.is_2d() {
        return Err(RunError::WrongMesher(
            "This is a 2D study, so it needs the 2D mesher.".into(),
        ));
    }
    if s.is_assembly() {
        assembly_ready(project, study)?;
        return Err(RunError::WrongMesher(
            "This study has several parts, so it needs a mesher that joins them.".into(),
        ));
    }
    if assembly::has_shells_or_beams(project, s) {
        assembly_ready(project, study)?;
        return Err(RunError::WrongMesher(
            "This study has shells or beams, so it needs a mesher for them.".into(),
        ));
    }
    refuse_adaptive(project, study)?;
    run_with(project, study, control, |settings| {
        mesher(one_part(project, study)?, settings, control)
    })
}

/// The part of a study with one part.
fn one_part(project: &Project, study: StudyId) -> Result<&Part, String> {
    let part = project.study(study).and_then(|s| s.part);
    (part.and_then(|p| project.part(p))).ok_or_else(|| "the study has no part.".into())
}

/// Runs a 2D study (plane stress, plane strain or axisymmetric) like [`run_study`], with
/// `mesh_section(part, section, settings, control)` making the Tri3 / Tri6 mesh of the
/// study's section (nodes in world coordinates on the section plane, triangles
/// counter-clockwise in its (u, v) axes, `edge_segs` keyed by the section's edge ids).
/// The mesh's `plane` is set here from [`PlaneFrame::for_section`] (the mesher may leave
/// it `None`), so (u, v) and, for axisymmetric studies, the axis are the project's.
/// A 3D study is refused ([`RunError::WrongMesher`]).
pub fn run_study_2d(
    project: &Project,
    study: StudyId,
    mesh_section: impl FnOnce(&Part, &Section, &MeshSettings, &RunControl) -> Result<FeMesh, String>,
    control: &RunControl,
) -> Result<RunResults, RunError> {
    let s = project.study(study).ok_or(RunError::NoStudy)?;
    if !s.dimension.is_2d() {
        return Err(RunError::WrongMesher(
            "This is a 3D study, so it needs the 3D mesher.".into(),
        ));
    }
    refuse_adaptive(project, study)?;
    solve_2d(project, study, mesh_section, control)
}

/// A study with adaptive meshing on is never run once and shown as if nothing was asked.
fn refuse_adaptive(project: &Project, study: StudyId) -> Result<(), RunError> {
    match settings_of(project, study) {
        None => Ok(()),
        Some(_) => Err(RunError::WrongMesher(
            "This study improves its mesh automatically, so it needs the adaptive run.".into(),
        )),
    }
}

/// [`run_study_2d`] without its checks of the study's kind.
fn solve_2d(
    project: &Project,
    study: StudyId,
    mesh_section: impl FnOnce(&Part, &Section, &MeshSettings, &RunControl) -> Result<FeMesh, String>,
    control: &RunControl,
) -> Result<RunResults, RunError> {
    let s = project.study(study).ok_or(RunError::NoStudy)?;
    let section = s
        .section
        .and_then(|id| project.section(id))
        .ok_or(RunError::NoSection)?;
    let frame = PlaneFrame::for_section(project, section).ok_or_else(|| {
        RunError::Mesh("the plane of the 2D shape is not known. Pick the 2D shape again.".into())
    })?;
    run_with(project, study, control, |settings| {
        let part = one_part(project, study)?;
        let mut mesh = mesh_section(part, section, settings, control)?;
        mesh.plane = Some(frame);
        Ok(mesh)
    })
}

/// One run on one mesh, 3D or 2D: the study's own mesh, or with `sizes` the mesh of an
/// adaptive pass. `check` sees the mesh before anything is solved and may refuse it. The
/// adaptive settings are not looked at here: [`crate::adaptive::run`] does that.
pub(crate) fn run_once(
    project: &Project,
    study: StudyId,
    mesher: &dyn StudyMesher,
    sizes: Option<&SizeField>,
    check: &mut dyn FnMut(&FeMesh) -> Result<(), String>,
    control: &RunControl,
) -> Result<RunResults, RunError> {
    let s = project.study(study).ok_or(RunError::NoStudy)?;
    if s.dimension.is_2d() {
        solve_2d(
            project,
            study,
            |part, section, settings, ctl| {
                let mesh = mesher.mesh_section(part, section, settings, sizes, ctl)?;
                check(&mesh)?;
                Ok(mesh)
            },
            control,
        )
    } else {
        let thin = assembly::has_shells_or_beams(project, s);
        if s.parts().is_empty() && settings_of(project, study).is_some() {
            return Err(RunError::Adaptive(
                "This study has beams only, and \"Improve the mesh automatically\" does not work on \
                 beams: their error cannot be estimated. Turn it off for this study."
                    .into(),
            ));
        }
        run_with(project, study, control, |settings| {
            let mesh = if thin {
                let mut job = StudyToMesh::of(project, study)
                    .ok_or_else(|| "A part or the beams of the study do not exist.".to_string())?;
                job.beam_elements = crate::thin::beam_elements(project, s);
                job.held = crate::thin::held_sheets(project, s);
                mesher.mesh_study(&job, settings, sizes, control)?
            } else if s.is_assembly() {
                let job = AssemblyToMesh::of(project, study)
                    .ok_or_else(|| "A part of the study does not exist.".to_string())?;
                mesher.mesh_assembly(&job, settings, sizes, control)?
            } else {
                mesher.mesh_part(one_part(project, study)?, settings, sizes, control)?
            };
            check(&mesh)?;
            Ok(mesh)
        })
    }
}

/// The study's loads with every unsuppressed centrifugal load's axis as a
/// [`SpinAxis::Line`] (a round face's or edge's axis, a global axis or a coordinate
/// system's Z axis, from [`simplesim_core::coords::spin_axis`]). Borrowed unchanged when
/// no load spins. Refused in plain English when an axis cannot be found.
pub(crate) fn resolve_spin_axes<'a>(
    project: &Project,
    loads: &'a [simplesim_core::Load],
) -> Result<std::borrow::Cow<'a, [simplesim_core::Load]>, RunError> {
    let spins = |l: &simplesim_core::Load| {
        !l.suppressed
            && matches!(
                l.kind,
                LoadKind::Centrifugal {
                    axis: SpinAxis::Face { .. } | SpinAxis::Edge { .. } | SpinAxis::System { .. },
                    ..
                }
            )
    };
    if !loads.iter().any(spins) {
        return Ok(std::borrow::Cow::Borrowed(loads));
    }
    let mut out = loads.to_vec();
    for l in out.iter_mut().filter(|l| spins(l)) {
        if let LoadKind::Centrifugal { axis, .. } = &mut l.kind {
            let line = simplesim_core::coords::spin_axis(project, axis).map_err(|why| {
                RunError::Solve(SolveError::NotSupported(format!(
                    "'{}': the spin axis cannot be found. {why}",
                    l.name
                )))
            })?;
            *axis = SpinAxis::Line { axis: line };
        }
    }
    Ok(std::borrow::Cow::Owned(out))
}

/// What stops a study because of its parts, joints or connectors.
fn assembly_ready(project: &Project, study: StudyId) -> Result<(), RunError> {
    let problems = simplesim_core::assembly::run_problems(project, study);
    if problems.is_empty() {
        Ok(())
    } else {
        Err(RunError::Assembly(problems.join(" ")))
    }
}

/// The shared body of [`run_study`] and [`run_study_2d`].
fn run_with(
    project: &Project,
    study: StudyId,
    control: &RunControl,
    mesher: impl FnOnce(&MeshSettings) -> Result<FeMesh, String>,
) -> Result<RunResults, RunError> {
    let s = project.study(study).ok_or(RunError::NoStudy)?;
    // `None`: a study of frames only.
    let part = s.part.and_then(|p| project.part(p));
    if part.is_none() && s.frames().is_empty() {
        return Err(RunError::NoPart);
    }
    let own = part.map(|part| project.part_material(s, part.id).map(|m| (part, m)));
    if own.is_some_and(|m| m.is_none()) {
        return Err(RunError::NoMaterial);
    }
    let thin = assembly::has_shells_or_beams(project, s);
    if (s.frames().iter()).any(|f| project.frame_material(s, *f).is_none()) {
        return Err(RunError::NoFrameMaterial);
    }
    let mesh_cell = project.mesh_cell(s.mesh_cell).ok_or(RunError::NoStudy)?;
    let fixtures = &project
        .fixture_cell(s.fixture_cell)
        .ok_or(RunError::NoStudy)?
        .fixtures;
    let loads = &project
        .load_cell(s.load_cell)
        .ok_or(RunError::NoStudy)?
        .loads;
    // Spin axes picked on round faces or edges, read from the part here (the solver
    // only sees the mesh and the part's faces).
    let resolved = resolve_spin_axes(project, loads)?;
    let loads: &[simplesim_core::Load] = &resolved;
    // Several parts or connectors: solved by `assembly`. Everything else goes the one-part
    // way, unchanged.
    let connectors = || s.assembly.connectors.iter().filter(|c| !c.suppressed);
    let joined = s.active_joints().any(|j| j.holds());
    let several = s.is_assembly() || connectors().next().is_some() || thin && joined;
    let assembled = several || thin;
    if s.parts()
        .iter()
        .any(|p| project.part_material(s, *p).is_none())
    {
        return Err(RunError::NoMaterial);
    }
    // With soft springs or inertia relief a part may have no fixture at all. A spring to the
    // ground holds its part too.
    if fixtures.iter().all(|f| f.suppressed)
        && s.solver_settings.free_parts.is_stop()
        && !connectors().any(|c| c.kind.is_grounded())
    {
        return Err(RunError::NoFixtures);
    }
    // A tightened bolt or a spring with a starting force loads the parts by itself.
    let own_force = |c: &Connector| match &c.kind {
        ConnectorKind::Bolt(b) => b.preload() != 0.0,
        ConnectorKind::Spring(s) => s.start_force != 0.0,
        _ => false,
    };
    if loads.iter().all(|l| l.suppressed) && !connectors().any(own_force) {
        return Err(RunError::NoLoads);
    }
    if let Some(problem) = simplesim_core::cells::foreign_part_problems(project, study)
        .into_iter()
        .next()
    {
        return Err(RunError::WrongPart(problem));
    }
    assembly_ready(project, study)?;
    let inputs_hash = simplesim_core::timing::time("run: fingerprint of the inputs", || {
        study_inputs_hash(project, study)
    })
    .ok_or(RunError::NoStudy)?;

    control.update(|p| {
        p.stage = Stage::Meshing;
        p.fraction = 0.0;
    });
    if let Some(problem) =
        simplesim_core::mesh_control_problems(&mesh_cell.settings, &format!("'{}'", mesh_cell.name))
            .into_iter()
            .next()
    {
        return Err(RunError::Mesh(problem));
    }
    // The mesher gets plain face and edge lists, not groups.
    let mesh_settings = project.resolve_mesh_settings(&mesh_cell.settings);
    let t0 = Instant::now();
    let mut mesh = mesher(&mesh_settings).map_err(|e| {
        if control.is_cancelled() {
            RunError::Cancelled
        } else {
            RunError::Mesh(e)
        }
    })?;
    if assembled && mesh.parts.is_empty() {
        // One part with connectors, or one shell: its own mesh, told as the only one.
        mesh.parts = PartKeys::of(part)
            .into_iter()
            .map(|keys| MeshPart {
                keys,
                nodes: 0..mesh.nodes.len(),
                elements: 0..mesh.tets.len(),
            })
            .collect();
    }
    let mesh_seconds = t0.elapsed().as_secs_f64();
    simplesim_core::timing::add("total: meshing", mesh_seconds);
    if control.is_cancelled() {
        return Err(RunError::Cancelled);
    }
    control.update(|p| {
        p.fraction = 0.30;
        p.nodes = Some(mesh.nodes.len());
        p.elements = Some(mesh.element_count());
        p.equations = Some(mesh.equation_count());
    });

    let t1 = Instant::now();
    let (fields, error_estimate, assembly, thin, solve_seconds) = if assembled {
        let mut solved = crate::assembly::solve(project, s, &mesh, fixtures, loads, control)?;
        let solve_seconds = t1.elapsed().as_secs_f64();
        // As below: a guide only. Beams have none, so a study of nothing else has none.
        let estimated = !(mesh.tets.is_empty() && mesh.shells.tris.is_empty());
        let estimate = simplesim_core::timing::time("recover: error estimate", || {
            estimated.then(|| assembly_report::error_estimate(project, s, &mesh, &solved, control))
        });
        let estimate = match estimate {
            Some(Err(SolveError::Cancelled)) => return Err(RunError::Cancelled),
            Some(estimate) => estimate.ok(),
            None => None,
        };
        let report =
            several.then(|| assembly_report::report(project, s, &mesh, &solved, estimate.as_ref()));
        let mut thin = solved.thin.take();
        if let (Some(t), Some(e)) = (&mut thin, &estimate) {
            let ties: Vec<_> = solved.sheet_joints.iter().map(|j| &j.tie).collect();
            let frames = &solved.frame_work;
            let linked = crate::thin::Linked::of(project, s);
            let energies = linked.energies(&mesh, frames, e, t);
            let linked = (&linked, &energies[..]);
            crate::thin::add_coarse_tees(project, &mesh, &ties, linked, e, t);
            let mut sunk = std::collections::BTreeMap::new();
            for j in &solved.sheet_joints {
                j.tie.add_strips(&mesh, &j.loads, &solved.region, &mut sunk);
            }
            crate::thin::add_sunk_sheets(project, &mesh, &sunk, linked, e.draft_shells, t);
            crate::thin::tell_together(linked.0, t);
        }
        if let (Some(t), Some(r)) = (&mut thin, &report) {
            crate::thin::away_from_joints(t, &mesh, &solved.fields.von_mises, &r.unreliable_nodes);
        }
        (
            solved.fields,
            estimate,
            report.map(Box::new),
            thin.map(Box::new),
            solve_seconds,
        )
    } else {
        let (part, (material, stored)) = own.flatten().ok_or(RunError::NoPart)?;
        // As the material's directions point now: they turn with the part.
        let orientation = stored.on(part);
        let input = SolveInput {
            mesh: &mesh,
            material,
            material_orientation: Some(&orientation),
            fixtures,
            loads,
            face_groups: &project.face_groups,
            dimension: s.dimension,
            edge_groups: &project.edge_groups,
            part_faces: &part.faces,
            coordinate_systems: &project.coordinate_systems,
        };
        let fields = crate::free_parts::solve_with_settings(&input, &s.solver_settings, control)?;
        // The solve time ends here: the estimate below is timed on its own.
        let solve_seconds = t1.elapsed().as_secs_f64();
        // A guide only, worked out from the solved fields; it changes none of them. It cannot
        // fail once the solve has succeeded (same mesh, same material), but if it ever did,
        // the results are still good, so they are kept without it.
        let error_estimate = simplesim_core::timing::time("recover: error estimate", || {
            crate::error_estimate::error_estimate(&input, &fields).ok()
        });
        (fields, error_estimate, None, None, solve_seconds)
    };
    let SolvedFields {
        displacement,
        stress,
        von_mises,
        strain,
        reaction_total,
        applied_total,
        support_reactions,
        support_moments,
        support_own,
        checks,
        ..
    } = fields;
    simplesim_core::timing::add("total: solve and stresses", solve_seconds);
    add_orthotropic_notes(project, s, &mut mesh.notes);
    for warning in simplesim_core::axis_support::unheld_axis_warnings(project, s) {
        if !mesh.notes.contains(&warning) {
            mesh.notes.push(warning);
        }
    }
    let more = thin.iter().flat_map(|t| &t.notes);
    for note in assembly.iter().flat_map(|a| &a.notes).chain(more) {
        if !mesh.notes.contains(note) {
            mesh.notes.push(note.clone());
        }
    }
    // Strengths of the whole study only when every part and frame has the same.
    let shared = |of: fn(&Material) -> Option<f64>| {
        let parts = s.parts().into_iter().map(|p| {
            let own = project.part_material(s, p);
            own.and_then(|(m, _)| of(m))
        });
        let frames = (s.frames().iter()).map(|f| project.frame_material(s, *f).and_then(of));
        let mut all = parts.chain(frames);
        let first = all.next().flatten();
        first.filter(|_| all.all(|v| v == first))
    };
    let reactions = fixtures
        .iter()
        .zip(support_reactions.iter().zip(&support_moments))
        .zip(support_own.iter().copied().chain(std::iter::repeat(None)))
        .filter(|((fx, _), _)| !fx.suppressed)
        .map(|((fx, (force, moment)), own)| FixtureReaction {
            fixture: fx.id,
            name: fx.name.clone(),
            force: *force,
            moment: *moment,
            own: own_reaction(&fx.kind, own),
        })
        .collect();
    control.update(|p| {
        p.stage = Stage::Done;
        p.fraction = 1.0;
    });
    Ok(RunResults {
        study,
        dimension: s.dimension,
        inputs_hash,
        mesh: Arc::new(mesh),
        displacement,
        stress,
        von_mises,
        strain,
        reactions,
        yield_strength: shared(|m| m.yield_strength),
        ultimate_strength: shared(|m| m.ultimate_strength),
        compressive_strength: shared(|m| m.compressive_strength),
        reaction_total,
        applied_total,
        checks,
        mesh_seconds,
        solve_seconds,
        error_estimate,
        adaptive: None,
        assembly,
        thin,
    })
}

/// What to know about the results of orthotropic parts.
pub(crate) fn add_orthotropic_notes(
    project: &Project,
    s: &simplesim_core::Study,
    notes: &mut Vec<String>,
) {
    let note = crate::orthotropic::ORTHOTROPIC_CRITERIA_NOTE;
    let orthotropic = |p: &PartId| {
        let own = project.part_material(s, *p);
        own.is_some_and(|(m, _)| m.orthotropic.is_some())
    };
    if s.parts().iter().any(orthotropic) && !notes.iter().any(|n| n == note) {
        // Shown with the solve checks (and their hover) next to the mesh notes; once,
        // even if the mesher hands back a mesh that already has it.
        notes.push(note.to_string());
    }
    for id in s.parts() {
        // Where the directions of a turned part point now.
        let (Some(turned), Some((_, stored))) = (project.part(id), project.part_material(s, id))
        else {
            continue;
        };
        if orthotropic(&id) && turned.placement.is_some_and(|x| x.axis_angle().is_some()) {
            notes.push(format!(
                "Part '{}': {}.",
                turned.name,
                simplesim_core::orthotropic::describe_orientation_on(stored, Some(turned))
            ));
        }
    }
}

/// The fixture's reaction in its own directions from the solver's `support_own` entry
/// (see `SolvedFields::support_own`).
pub(crate) fn own_reaction(kind: &FixtureKind, own: Option<Point>) -> Option<OwnReaction> {
    let own = own?;
    match kind {
        FixtureKind::Displacement {
            system: Some(system),
            ..
        } => Some(OwnReaction::Axes {
            system: *system,
            force: own,
        }),
        FixtureKind::Cylindrical { .. } => Some(OwnReaction::Cylindrical {
            radial: own[0],
            torque: own[1],
            axial: own[2],
        }),
        _ => None,
    }
}

#[cfg(test)]
mod own_reaction_tests {
    use super::*;
    use simplesim_core::{CsId, Movement};

    #[test]
    fn own_directions_follow_the_fixture_kind() {
        let v = Some([1.0, 2.0, 3.0]);
        let set = FixtureKind::Displacement {
            x: Some(0.0),
            y: None,
            z: None,
            system: Some(CsId(4)),
        };
        assert_eq!(
            own_reaction(&set, v),
            Some(OwnReaction::Axes {
                system: CsId(4),
                force: [1.0, 2.0, 3.0]
            })
        );
        let cyl = FixtureKind::Cylindrical {
            radial: Movement::Fixed,
            tangential: Movement::Free,
            axial: Movement::Free,
        };
        assert_eq!(
            own_reaction(&cyl, v),
            Some(OwnReaction::Cylindrical {
                radial: 1.0,
                torque: 2.0,
                axial: 3.0
            })
        );
        assert_eq!(own_reaction(&FixtureKind::Fixed, v), None);
        assert_eq!(own_reaction(&cyl, None), None);
    }
}
