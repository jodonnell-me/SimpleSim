//! Running a whole study: gather inputs from the project, mesh, solve.

use crate::solve::{SolveError, SolveInput, SolvedFields, solve};
use simplesim_core::run::{FeMesh, RunControl, RunResults, Stage, study_inputs_hash};
use simplesim_core::{MeshSettings, Part, Project, StudyId};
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
    /// The study has no material.
    #[error("Pick a material for the part.")]
    NoMaterial,
    /// No (unsuppressed) fixtures.
    #[error("There is no fixture. Add a fixture to hold the part in place.")]
    NoFixtures,
    /// No (unsuppressed) loads.
    #[error("There is no load. Add a force or pressure.")]
    NoLoads,
    /// The mesher failed.
    #[error("The part could not be meshed: {0}")]
    Mesh(String),
    /// The user pressed Cancel.
    #[error("The run was cancelled.")]
    Cancelled,
    /// The solver failed.
    #[error("{0}")]
    Solve(SolveError),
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

/// Runs a study: finds its part, material, fixtures and loads, makes the mesh with
/// `mesher` (progress 0 to 30 %), solves, and fills in [`RunResults`]. Progress and
/// Cancel go through `control`.
pub fn run_study(
    project: &Project,
    study: StudyId,
    mesher: impl FnOnce(&Part, &MeshSettings, &RunControl) -> Result<FeMesh, String>,
    control: &RunControl,
) -> Result<RunResults, RunError> {
    let s = project.study(study).ok_or(RunError::NoStudy)?;
    let part = s
        .part
        .and_then(|p| project.part(p))
        .ok_or(RunError::NoPart)?;
    let material = project
        .material_cell(s.material_cell)
        .ok_or(RunError::NoStudy)?
        .material
        .and_then(|m| project.material(m))
        .ok_or(RunError::NoMaterial)?;
    let mesh_cell = project.mesh_cell(s.mesh_cell).ok_or(RunError::NoStudy)?;
    let fixtures = &project
        .fixture_cell(s.fixture_cell)
        .ok_or(RunError::NoStudy)?
        .fixtures;
    let loads = &project
        .load_cell(s.load_cell)
        .ok_or(RunError::NoStudy)?
        .loads;
    if fixtures.iter().all(|f| f.suppressed) {
        return Err(RunError::NoFixtures);
    }
    if loads.iter().all(|l| l.suppressed) {
        return Err(RunError::NoLoads);
    }
    let inputs_hash = study_inputs_hash(project, study).ok_or(RunError::NoStudy)?;

    control.update(|p| {
        p.stage = Stage::Meshing;
        p.fraction = 0.0;
    });
    let t0 = Instant::now();
    let mesh = mesher(part, &mesh_cell.settings, control).map_err(|e| {
        if control.is_cancelled() {
            RunError::Cancelled
        } else {
            RunError::Mesh(e)
        }
    })?;
    let mesh_seconds = t0.elapsed().as_secs_f64();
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
    let SolvedFields {
        displacement,
        stress,
        von_mises,
        reaction_total,
        applied_total,
        checks,
        ..
    } = solve(
        &SolveInput {
            mesh: &mesh,
            material,
            fixtures,
            loads,
            face_groups: &project.face_groups,
        },
        control,
    )?;
    let solve_seconds = t1.elapsed().as_secs_f64();
    control.update(|p| {
        p.stage = Stage::Done;
        p.fraction = 1.0;
    });
    Ok(RunResults {
        study,
        // The solver makes 3D results only; 2D elements come with issue #106.
        dimension: simplesim_core::Dimension::Solid3d,
        inputs_hash,
        mesh: Arc::new(mesh),
        displacement,
        stress,
        von_mises,
        yield_strength: material.yield_strength,
        ultimate_strength: material.ultimate_strength,
        compressive_strength: material.compressive_strength,
        reaction_total,
        applied_total,
        checks,
        mesh_seconds,
        solve_seconds,
    })
}
