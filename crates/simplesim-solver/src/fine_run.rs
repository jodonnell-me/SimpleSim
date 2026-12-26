//! Running a fine model on a finished run of the full study (issue #355): the loads and
//! fixtures in its area (`fine_loads`), the solve with the cut faces moved as the full run
//! moved them (`submodel`), the cut check and the numbers of the table (`cut_check`).
//!
//! Meshing the area and running the full study first are done by `fine_study`, which front ends
//! call.

use crate::cut_check::{FullRun, area_numbers, cut_check};
use crate::fine_loads::loads_in_area;
use crate::fine_notes::mesh_notes;
use crate::solve::{SolveError, SolveInput, check_cancel};
use crate::study::{RunError, resolve_spin_axes};
use crate::submodel::{CoarseRun, SubmodelFields, cut_face_nodes, solve_submodel};
use simplesim_core::error_estimate::ErrorEstimate;
use simplesim_core::fine_piece::FinePiece;
use simplesim_core::fine_results::{AtPlace, FineOutcome};
use simplesim_core::run::{RunControl, RunResults, study_inputs_hash};
use simplesim_core::stress::Strengths;
use simplesim_core::{Fixture, Load, Project, StudyId, fine_model};

/// What a run of a fine model gives.
#[derive(Debug, Clone, PartialEq)]
pub struct FineRun {
    /// The fields on the fine mesh and what was read at the cut.
    pub solved: SubmodelFields,
    /// The fixtures that acted: `solved.fields.support_reactions` and the other lists per
    /// fixture are in this order.
    pub fixtures: Vec<Fixture>,
    /// The loads that acted.
    pub loads: Vec<Load>,
    /// What became of the loads and fixtures, the cut check and the table.
    pub outcome: FineOutcome,
    /// The error estimate of the fine mesh, as every run has it; a guide only.
    pub error_estimate: Option<ErrorEstimate>,
}

/// Solves a fine model. `study` is the input of the **full run**: its mesh, all the study's
/// fixtures and loads, the CAD faces of the whole part (see [`loads_in_area`]); `full` is what
/// it gave.
///
/// For meshes made by hand, as tests make them. **Front ends must not call this**: they call
/// `run_fine_study`, which keeps the rules of when a full run may drive a fine model.
pub fn solve_fine_model(
    study: &SolveInput,
    full: &FullRun,
    piece: &FinePiece,
    control: &RunControl,
) -> Result<FineRun, SolveError> {
    let study = SolveInput {
        mesh: full.mesh,
        ..*study
    };
    let setup = loads_in_area(&study, full.free_parts.as_ref(), piece)?;
    let ids: Vec<_> = piece.cut_faces.iter().map(|c| c.id).collect();
    let cut = cut_face_nodes(piece.mesh, &ids)?;
    let input = SolveInput {
        mesh: piece.mesh,
        fixtures: &setup.fixtures,
        loads: &setup.loads,
        ..study
    };
    let coarse = CoarseRun {
        mesh: full.mesh,
        displacement: full.displacement,
    };
    let solved = solve_submodel(&input, &coarse, &cut, control)?;
    check_cancel(control)?;
    let held = (study.fixtures, study.face_groups);
    let cut_check = cut_check(full, piece, held, &solved.fields.stress)?;
    check_cancel(control)?;
    let strengths = Strengths::of(study.material);
    let numbers = area_numbers(full, piece, &solved.fields, &strengths)?;
    let mut notes = setup.notes;
    notes.extend(mesh_notes(full.mesh, piece.mesh, &solved.fields.von_mises));
    notes.extend(numbers.near_cut_note());
    notes.extend(cut_check.reference_note());
    // As in a run of a study: without it the results are still good.
    let error_estimate = crate::error_estimate::error_estimate(&input, &solved.fields).ok();
    let outcome = FineOutcome {
        items: setup.items,
        cut_check,
        numbers,
        cut_force: solved.cut_force,
        cut_moment: solved.cut_moment,
        fixture_difference: solved.fixture_difference.map(|d| AtPlace {
            value: d.amount,
            position: piece.mesh.nodes[d.node],
            node: Some(d.node),
        }),
        notes,
    };
    Ok(FineRun {
        solved,
        fixtures: setup.fixtures,
        loads: setup.loads,
        outcome,
        error_estimate,
    })
}

/// [`solve_fine_model`] for a study of a project. `full` must be the results of the study as
/// it is now: out-of-date results are refused, and so are those of a draft (Tet4) run, which
/// may not drive a fine model (owner decision 2026-12-23). `run_fine_study` is the one entry
/// point of the front ends; it makes the high-quality run that such a study needs.
pub fn run_fine_model(
    project: &Project,
    study: StudyId,
    full: &RunResults,
    piece: &FinePiece,
    control: &RunControl,
) -> Result<FineRun, RunError> {
    let s = project.study(study).ok_or(RunError::NoStudy)?;
    let refuse = |why: String| RunError::Solve(SolveError::NotSupported(why));
    if let Some(why) = fine_model::refusal(project, s) {
        return Err(refuse(why));
    }
    if full.study != study || study_inputs_hash(project, study).as_ref() != Some(&full.inputs_hash)
    {
        return Err(refuse(format!(
            "The results of study '{}' are out of date. Run it again before its fine model.",
            s.name
        )));
    }
    if !full.mesh.is_quadratic() {
        return Err(refuse(format!(
            "The results of study '{}' are of draft quality, which is not exact enough to drive \
             a fine model. Run the study at high quality first.",
            s.name
        )));
    }
    let part = (s.part.and_then(|p| project.part(p))).ok_or(RunError::NoPart)?;
    let (material, stored) = (project.part_material(s, part.id)).ok_or(RunError::NoMaterial)?;
    // As the material's directions point now, from the whole part.
    let orientation = stored.on(part);
    let fixtures = project.fixture_cell(s.fixture_cell);
    let loads = project.load_cell(s.load_cell);
    let (Some(fixtures), Some(loads)) = (fixtures, loads) else {
        return Err(RunError::NoStudy);
    };
    // Spin axes picked on faces or edges, from the whole part.
    let loads = resolve_spin_axes(project, &loads.loads)?;
    let input = SolveInput {
        mesh: &full.mesh,
        material,
        material_orientation: Some(&orientation),
        fixtures: &fixtures.fixtures,
        loads: &loads,
        face_groups: &project.face_groups,
        dimension: s.dimension,
        edge_groups: &project.edge_groups,
        part_faces: &part.faces,
        coordinate_systems: &project.coordinate_systems,
    };
    Ok(solve_fine_model(
        &input,
        &FullRun::of(full),
        piece,
        control,
    )?)
}
